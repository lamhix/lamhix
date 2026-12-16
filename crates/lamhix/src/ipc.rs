//! Talking to the running Lamhix: `lamhix toggle`, `lamhix show`, `lamhix hide`.
//!
//! A local socket (a named pipe on Windows, a Unix socket elsewhere). It makes Lamhix
//! single-instance and lets anything trigger it: a Wayland compositor binding (no global
//! hotkeys there), a Stream Deck button, a script.

use std::io::{BufRead, BufReader, Write};
use std::time::Instant;

use gpui::App;
use interprocess::local_socket::{
    GenericNamespaced, ListenerOptions, Name, Stream, ToNsName, prelude::*,
};

use crate::launcher;

/// What a client can ask for. One per line on the socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Toggle,
    Show,
    Hide,
}

impl Command {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim() {
            "toggle" => Some(Self::Toggle),
            "show" => Some(Self::Show),
            "hide" => Some(Self::Hide),
            _ => None,
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Show => "show",
            Self::Hide => "hide",
        }
    }
}

fn socket_name() -> std::io::Result<Name<'static>> {
    // Per user, so two people on one machine each get their own Lamhix.
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_default();
    format!("lamhix-{user}.sock").to_ns_name::<GenericNamespaced>()
}

/// Whether another Lamhix is already listening.
pub fn is_running() -> bool {
    socket_name().is_ok_and(|name| Stream::connect(name).is_ok())
}

/// Ask a running Lamhix to do `command`. `false` if none is running.
pub fn send(command: Command) -> bool {
    let Ok(name) = socket_name() else {
        return false;
    };
    let Ok(mut stream) = Stream::connect(name) else {
        return false;
    };
    stream
        .write_all(format!("{}\n", command.as_str()).as_bytes())
        .is_ok()
}

/// Listen for commands on a background thread and run them on the UI thread.
pub fn serve(cx: &mut App) {
    let listener = match socket_name().and_then(|name| {
        ListenerOptions::new()
            .name(name)
            .reclaim_name(true)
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
                let mut line = String::new();
                if BufReader::new(connection).read_line(&mut line).is_ok()
                    && let Some(command) = Command::parse(&line)
                    && tx.send_blocking((command, Instant::now())).is_err()
                {
                    break;
                }
            }
        })
        .expect("spawn IPC thread");

    cx.spawn(async move |cx| {
        while let Ok((command, at)) = rx.recv().await {
            cx.update(|cx| match command {
                Command::Toggle => launcher::toggle(at, cx),
                Command::Show => launcher::show(at, cx),
                Command::Hide => launcher::hide(cx),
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
    }
}
