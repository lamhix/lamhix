use std::io::{BufRead, BufReader, Read, Write as _};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs as _};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_channel::{Receiver, Sender};
use lamhix_core::ai::{self, Ask, Event, Model, Provider, Request};

use super::claude_code;

const OLLAMA_IS_OFF: &str = "Ollama isn't running. Start it and ask again.";

pub struct Answer {
    pub events: Receiver<Event>,
    pub effort: Option<String>,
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
            std::thread::spawn(move || program.wait());
        }
    }
}

pub fn send(ask: Ask, secret: String) -> Answer {
    let (sender, events) = async_channel::unbounded();
    let stop = Arc::new(Stop::default());
    let ours = stop.clone();
    let effort = ask.effort.clone();
    std::thread::spawn(move || {
        if ask.provider != Provider::ClaudeCode {
            let _ = sender.send_blocking(Event::Model(ask.model.clone()));
        }
        let ended = match ai::request(&ask, &secret) {
            Some(request) => over_http(ask.provider, &request, &sender, &ours),
            None => run_program(&ask, &sender, &ours),
        };
        if let Err(problem) = ended {
            let _ = sender.send_blocking(Event::Problem(problem));
        }
    });
    Answer {
        events,
        effort,
        stop,
    }
}

fn closed_on_this_computer(url: &str) -> bool {
    const LONG_ENOUGH: Duration = Duration::from_millis(250);
    let address = url
        .split("://")
        .nth(1)
        .and_then(|rest| rest.split('/').next());
    let Some(Ok(places)) = address.map(|address| address.to_socket_addrs()) else {
        return false;
    };
    let places: Vec<SocketAddr> = places.collect();
    places.iter().all(|place| {
        place.ip().is_loopback() && TcpStream::connect_timeout(place, LONG_ENOUGH).is_err()
    })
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
            Provider::Ollama => OLLAMA_IS_OFF.into(),
            _ => format!("{} can't be reached. Are you online?", provider.title()),
        }
    })?;
    Ok((answer.status().as_u16(), answer.into_body()))
}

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
        let more = matches!(
            event,
            Event::Text(_) | Event::Model(_) | Event::Searching | Event::Sources(_)
        );
        let sources = ai::sources(provider, &line);
        if !sources.is_empty() {
            let _ = sender.send_blocking(Event::Sources(sources));
        }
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

fn run_program(ask: &Ask, sender: &Sender<Event>, stop: &Stop) -> Result<(), String> {
    let program = claude_code::find().ok_or("Install Claude Code first, in Settings › AI.")?;
    let (mut args, input) = ai::program(ask);
    if program.extension().is_some_and(|kind| kind == "cmd") {
        for arg in &mut args {
            *arg = arg.replace(['\r', '\n'], " ");
        }
    }
    let mut command = claude_code::quietly(&program);
    command
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|err| {
        log::warn!("{}: {err}", program.display());
        "Claude Code could not be started.".to_string()
    })?;
    let (stdin, stdout) = (child.stdin.take(), child.stdout.take());
    *stop.program.lock().unwrap() = Some(child);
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

pub fn models(provider: Provider, secret: &str) -> Result<Vec<Model>, String> {
    let Some(request) = ai::models_request(provider, secret) else {
        return Ok(ai::models(provider, ""));
    };
    if provider == Provider::Ollama && closed_on_this_computer(&request.url) {
        return Err(OLLAMA_IS_OFF.into());
    }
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
    use std::time::Instant;

    use super::*;

    #[test]
    fn tells_at_once_that_nothing_listens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/api", listener.local_addr().unwrap());
        assert!(!closed_on_this_computer(&url));
        drop(listener);
        let asked = Instant::now();
        assert!(closed_on_this_computer(&url));
        assert!(asked.elapsed() < Duration::from_secs(1));
        assert!(!closed_on_this_computer("http://192.0.2.1:11434/api"));
    }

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
