//! Extensions written in JavaScript (`main = "main.js"` in `extension.toml`). Lamhix runs
//! them itself, so they work the same on every system with nothing to install, and they
//! reach only what is handed to them here: requests to the sites their manifest names
//! ([`fetch`]), and a small store of their own ([`store`]). There is no way to a file, a
//! program or the clipboard from inside.
//!
//! Each runs in a process of its own, `lamhix --extension <folder>`, and speaks the same
//! JSON lines as an extension in any other language (`lamhix_core::plugins`): one that
//! hangs or crashes never takes the launcher with it.

mod engine;
mod fetch;
mod store;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::mpsc;

use lamhix_core::plugins::{self, Program};

/// Run the extension in `dir` until its input ends. The exit code for the process.
pub fn run(dir: &Path) -> i32 {
    let result = plugins::read(dir).and_then(|plugin| match plugin.run {
        Program::Script(script) => {
            let source = std::fs::read_to_string(dir.join(&script.main))
                .map_err(|err| anyhow::anyhow!("{}: {err}", script.main))?;
            engine::Engine {
                name: script.main,
                source,
                delay: script.delay,
                fetcher: fetch::Fetcher::new(script.sites),
                store: store::Store::new(dir.join(store::FILE)),
            }
            .serve(std::io::stdin(), std::io::stdout(), std::io::stderr())
        }
        Program::Command(_) => anyhow::bail!("it isn't written in JavaScript"),
    });
    match result {
        Ok(()) => 0,
        Err(err) => {
            // Lamhix shows the last line of what an extension wrote here.
            eprintln!("{err:#}");
            1
        }
    }
}

/// What the engine waits for.
enum Event {
    Line(String),
    Fetched(u32, Result<fetch::Response, String>),
    /// Lamhix is done with the extension.
    Ended,
}

/// Pass on the lines of `input` as they come.
fn read_lines(input: impl Read + Send + 'static, events: mpsc::Sender<Event>) {
    std::thread::spawn(move || {
        for line in BufReader::new(input).lines().map_while(Result::ok) {
            if events.send(Event::Line(line)).is_err() {
                return;
            }
        }
        events.send(Event::Ended).ok();
    });
}

/// One line at once, so that Lamhix sees it now.
fn write_line(output: &mut impl Write, line: &str) -> std::io::Result<()> {
    output.write_all(format!("{}\n", line.replace(['\n', '\r'], " ")).as_bytes())?;
    output.flush()
}
