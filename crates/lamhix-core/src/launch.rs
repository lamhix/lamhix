//! Starting an application, detached from the launcher.

use std::process::{Command, Stdio};

use anyhow::Context as _;

use crate::apps::{AppEntry, Launch};

pub fn launch(app: &AppEntry) -> anyhow::Result<()> {
    match &app.launch {
        Launch::Open(path) => {
            open::that_detached(path).with_context(|| format!("opening {}", path.display()))
        }
        Launch::Exec { command, terminal } => {
            let line = if *terminal {
                // Honour $TERMINAL, fall back to a common default.
                let term = std::env::var("TERMINAL").unwrap_or_else(|_| "xterm".into());
                format!("{term} -e {command}")
            } else {
                command.clone()
            };
            Command::new("sh")
                .arg("-c")
                .arg(&line)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .with_context(|| format!("running `{line}`"))?;
            Ok(())
        }
    }
}

/// Open a URL, file or folder with the system's default handler.
pub fn open_target(target: &str) -> anyhow::Result<()> {
    open::that_detached(target).with_context(|| format!("opening {target}"))
}
