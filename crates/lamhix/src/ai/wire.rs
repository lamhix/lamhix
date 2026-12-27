//! Sends a question and hands on the answer as it comes, on a thread of its own.

use std::io::{BufRead, BufReader, Read, Write as _};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_channel::{Receiver, Sender};
use lamhix_core::ai::{self, Ask, Event, Model, Provider, Request};

/// An answer on its way; dropping it ends it.
pub struct Answer {
    pub events: Receiver<Event>,
    stop: Arc<Stop>,
}

#[derive(Default)]
struct Stop {
    stopped: AtomicBool,
    program: Mutex<Option<Child>>,
}

impl Drop for Answer {
    fn drop(&mut self) {
        self.stop.stopped.store(true, Ordering::Relaxed);
        if let Some(mut program) = self.stop.program.lock().unwrap().take() {
            let _ = program.kill();
            // On Unix it stays in the list of processes until someone asks.
            std::thread::spawn(move || program.wait());
        }
    }
}

/// `secret` is a key or an access token; empty where none is needed.
pub fn send(ask: Ask, secret: String) -> Answer {
    let (sender, events) = async_channel::unbounded();
    let stop = Arc::new(Stop::default());
    let ours = stop.clone();
    std::thread::spawn(move || {
        let ended = match ai::request(&ask, &secret) {
            Some(request) => over_http(ask.provider, &request, &sender, &ours),
            None => run_program(&ask, &sender, &ours),
        };
        if let Err(problem) = ended {
            let _ = sender.send_blocking(Event::Problem(problem));
        }
    });
    Answer { events, stop }
}

fn call(provider: Provider, request: &Request) -> Result<(u16, ureq::Body), String> {
    let agent = crate::net::thinker();
    let answer = match &request.body {
        Some(body) => {
            let mut call = agent.post(&request.url);
            for (name, value) in &request.headers {
                call = call.header(*name, value);
            }
            call.send(body)
        }
        None => {
            let mut call = agent.get(&request.url);
            for (name, value) in &request.headers {
                call = call.header(*name, value);
            }
            call.call()
        }
    };
    let answer = answer.map_err(|err| {
        log::warn!("{} was not reached: {err}", provider.id());
        match provider {
            Provider::Ollama => "Ollama isn't running. Start it and ask again.".into(),
            _ => format!("{} can't be reached. Are you online?", provider.title()),
        }
    })?;
    Ok((answer.status().as_u16(), answer.into_body()))
}

/// What it says when it turns a request down, but not a whole site.
fn text(body: ureq::Body) -> String {
    let mut text = String::new();
    let _ = body.into_reader().take(1 << 20).read_to_string(&mut text);
    text
}

fn over_http(
    provider: Provider,
    request: &Request,
    sender: &Sender<Event>,
    stop: &Stop,
) -> Result<(), String> {
    let (status, body) = call(provider, request)?;
    if !(200..300).contains(&status) {
        let said = text(body);
        log::warn!("{} answered with {status}", provider.id());
        return Err(ai::explain(provider, status, &said));
    }
    hand_on(provider, body.into_reader(), sender, stop)
}

/// Read the reply line by line until it ends.
fn hand_on(
    provider: Provider,
    reply: impl Read,
    sender: &Sender<Event>,
    stop: &Stop,
) -> Result<(), String> {
    let cut_off = || format!("{} stopped answering.", provider.title());
    for line in BufReader::new(reply).lines() {
        if stop.stopped.load(Ordering::Relaxed) {
            return Ok(());
        }
        let line = line.map_err(|_| cut_off())?;
        let Some(event) = ai::read(provider, &line) else {
            continue;
        };
        let more = matches!(event, Event::Text(_));
        if sender.send_blocking(event).is_err() || !more {
            return Ok(());
        }
        if let Some(end) = ai::ends(provider, &line) {
            let _ = sender.send_blocking(end);
            return Ok(());
        }
    }
    Err(cut_off())
}

/// Claude Code, where it is installed. An app started from the desktop doesn't get the PATH
/// of a terminal, so its usual places are looked at too.
pub fn claude_code() -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        places.extend(
            [
                ".local/bin",
                ".claude/local",
                ".npm-global/bin",
                ".bun/bin",
                "AppData/Roaming/npm",
            ]
            .map(|place| home.join(place)),
        );
    }
    if cfg!(unix) {
        places.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    places
        .iter()
        .flat_map(|place| names.iter().map(move |name| place.join(name)))
        .find(|file| file.is_file())
}

fn run_program(ask: &Ask, sender: &Sender<Event>, stop: &Stop) -> Result<(), String> {
    let program = claude_code().ok_or("Claude Code isn't installed on this computer.")?;
    let (mut args, input) = ai::program(ask);
    // A batch file takes no line breaks in what it is given.
    if program.extension().is_some_and(|kind| kind == "cmd") {
        for arg in &mut args {
            *arg = arg.replace(['\r', '\n'], " ");
        }
    }
    let mut command = Command::new(&program);
    command
        .args(&args)
        // Not in a project of the user's, whose notes it would read.
        .current_dir(std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn().map_err(|err| {
        log::warn!("{}: {err}", program.display());
        "Claude Code could not be started.".to_string()
    })?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    *stop.program.lock().unwrap() = Some(child);
    // It may start to answer before it has read everything.
    let writing = std::thread::spawn(move || {
        if let Some(mut stdin) = stdin {
            let _ = stdin.write_all(input.as_bytes());
        }
    });
    let read = match stdout {
        Some(stdout) => hand_on(ask.provider, stdout, sender, stop),
        None => Ok(()),
    };
    let _ = writing.join();
    if let Some(mut child) = stop.program.lock().unwrap().take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    read
}

/// The models to choose from.
pub fn models(provider: Provider, secret: &str) -> Result<Vec<Model>, String> {
    let Some(request) = ai::models_request(provider, secret) else {
        return Ok(ai::models(provider, ""));
    };
    let (status, body) = call(provider, &request)?;
    let said = text(body);
    if !(200..300).contains(&status) {
        return Err(ai::explain(provider, status, &said));
    }
    Ok(ai::models(provider, &said))
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    /// A server that takes one request and gives `reply`; what it was asked comes back.
    fn serve(reply: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut asked = String::new();
            let mut lines = BufReader::new(stream.try_clone().unwrap());
            let mut length = 0;
            loop {
                let mut line = String::new();
                lines.read_line(&mut line).unwrap();
                if let Some(count) = line.to_lowercase().strip_prefix("content-length:") {
                    length = count.trim().parse().unwrap();
                }
                asked.push_str(&line);
                if line.trim().is_empty() {
                    break;
                }
            }
            let mut body = vec![0; length];
            lines.read_exact(&mut body).unwrap();
            asked.push_str(&String::from_utf8(body).unwrap());
            stream.write_all(reply.as_bytes()).unwrap();
            asked
        });
        (url, served)
    }

    fn hear(provider: Provider, reply: &'static str) -> (Vec<Event>, String) {
        let (url, served) = serve(reply);
        let (sender, events) = async_channel::unbounded();
        let request = Request {
            url,
            headers: vec![("x-api-key", "secret".into())],
            body: Some("why?".into()),
        };
        if let Err(problem) = over_http(provider, &request, &sender, &Stop::default()) {
            sender.send_blocking(Event::Problem(problem)).unwrap();
        }
        drop(sender);
        let heard = std::iter::from_fn(|| events.recv_blocking().ok()).collect();
        (heard, served.join().unwrap())
    }

    #[test]
    fn an_answer_comes_in_pieces() {
        let (heard, asked) = hear(
            Provider::OpenAi,
            "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n\
             data: {\"type\":\"response.output_text.delta\",\"delta\":\"Be\"}\n\n\
             data: {\"type\":\"response.output_text.delta\",\"delta\":\"cause\"}\n\n\
             data: {\"type\":\"response.completed\"}\n\n",
        );
        let text = |text: &str| Event::Text(text.into());
        assert_eq!(heard, [text("Be"), text("cause"), Event::Done]);
        assert!(
            asked.contains("x-api-key: secret") && asked.ends_with("why?"),
            "{asked}"
        );
    }

    #[test]
    fn a_refusal_says_why() {
        let (heard, _) = hear(
            Provider::Claude,
            "HTTP/1.1 400 Bad Request\r\nconnection: close\r\n\r\n\
             {\"error\":{\"type\":\"invalid_request_error\",\"message\":\"Your credit balance is too low\"}}",
        );
        assert_eq!(
            heard,
            [Event::Problem("Your credit balance is too low".into())]
        );
    }

    #[test]
    fn an_answer_that_breaks_off_is_no_answer() {
        let (heard, _) = hear(
            Provider::Ollama,
            "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n\
             {\"message\":{\"content\":\"Be\"},\"done\":false}\n",
        );
        assert_eq!(
            heard.last(),
            Some(&Event::Problem("Ollama stopped answering.".into()))
        );
    }
}
