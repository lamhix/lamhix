use std::io::{BufRead, BufReader, Read, Write};
use std::time::Instant;

use gpui::App;
use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name, Stream, ToNsName, prelude::*,
};

use crate::launcher;

const MAX_LINE: u64 = 1 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Hide,
    Search(String),
    Update,
    Hotkey(u32),
}

impl Command {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim_start().trim_end_matches(['\n', '\r']);
        let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
        match word.trim_end() {
            "toggle" => Some(Self::Toggle),
            "show" => Some(Self::Show),
            "hide" => Some(Self::Hide),
            "search" => Some(Self::Search(rest.trim_start().to_string())),
            "update" => Some(Self::Update),
            "hotkey" => rest.trim().parse().ok().map(Self::Hotkey),
            _ => None,
        }
    }

    fn to_line(&self) -> String {
        match self {
            Self::Toggle => "toggle".into(),
            Self::Show => "show".into(),
            Self::Hide => "hide".into(),
            Self::Search(text) => format!("search {}", text.replace(['\n', '\r'], " ")),
            Self::Update => "update".into(),
            Self::Hotkey(id) => format!("hotkey {id}"),
        }
    }
}

fn socket_name() -> std::io::Result<Name<'static>> {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    match std::env::var("LAMHIX_INSTANCE") {
        Ok(instance) if !instance.is_empty() => format!("lamhix-{user}-{instance}.sock"),
        _ => format!("lamhix-{user}.sock"),
    }
    .to_ns_name::<GenericNamespaced>()
}

pub fn is_running() -> bool {
    socket_name().is_ok_and(|name| Stream::connect(name).is_ok())
}

pub fn send(command: Command) -> bool {
    let Ok(name) = socket_name() else {
        return false;
    };
    let Ok(mut stream) = Stream::connect(name) else {
        return false;
    };
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    }
    stream
        .write_all(format!("{}\n", command.to_line()).as_bytes())
        .is_ok()
}

pub fn serve(cx: &mut App) {
    let listener = match socket_name().and_then(|name| {
        ListenerOptions::new()
            .name(name)
            .reclaim_name(true)
            .try_overwrite(true)
            .create_sync()
    }) {
        Ok(listener) => listener,
        Err(err) => {
            log::warn!("`lamhix toggle` will not work: {err}");
            return;
        }
    };
    let (tx, rx) = async_channel::unbounded::<(Command, Instant)>();
    std::thread::Builder::new()
        .name("lamhix-ipc".into())
        .spawn(move || {
            for connection in listener.incoming().flatten() {
                let tx = tx.clone();
                let _ = std::thread::Builder::new().spawn(move || {
                    let mut line = String::new();
                    let mut connection = BufReader::new(connection.take(MAX_LINE));
                    if connection.read_line(&mut line).is_ok()
                        && let Some(command) = Command::parse(&line)
                    {
                        let _ = tx.send_blocking((command, Instant::now()));
                    }
                });
            }
        })
        .expect("spawn IPC thread");

    cx.spawn(async move |cx| {
        while let Ok((command, at)) = rx.recv().await {
            cx.update(|cx| match command {
                Command::Toggle => launcher::toggle(at, cx),
                Command::Show => launcher::show(at, cx),
                Command::Hide => launcher::hide(cx),
                Command::Search(text) => launcher::search(text, at, cx),
                Command::Update => {
                    crate::updater::check_now(cx);
                    launcher::show_updates(cx);
                }
                Command::Hotkey(id) => crate::hotkey::run(id, at, cx),
            });
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::Command;

    #[test]
    fn parses_commands() {
        assert_eq!(Command::parse("toggle\n"), Some(Command::Toggle));
        assert_eq!(Command::parse(" show "), Some(Command::Show));
        assert_eq!(Command::parse("hide"), Some(Command::Hide));
        assert_eq!(Command::parse("rm -rf"), None);
        assert_eq!(Command::parse("hotkey 65598"), Some(Command::Hotkey(65598)));
        assert_eq!(Command::parse("hotkey x"), None);
        assert_eq!(
            Command::parse("search 5 km to mi\n"),
            Some(Command::Search("5 km to mi".into()))
        );
        assert_eq!(
            Command::parse("search clip \r\n"),
            Some(Command::Search("clip ".into()))
        );
        let line = Command::Search("a\nb".into()).to_line();
        assert_eq!(Command::parse(&line), Some(Command::Search("a b".into())));
    }
}
