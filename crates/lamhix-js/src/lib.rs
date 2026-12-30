mod engine;
mod fetch;
mod store;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::sync::mpsc;

use lamhix_core::plugins::{self, Program};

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
            eprintln!("{err:#}");
            1
        }
    }
}

enum Event {
    Line(String),
    Fetched(u32, Result<fetch::Response, String>),
    Ended,
}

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

fn write_line(output: &mut impl Write, line: &str) -> std::io::Result<()> {
    output.write_all(format!("{}\n", line.replace(['\n', '\r'], " ")).as_bytes())?;
    output.flush()
}
