//! Talking to sway (and i3, which speaks the same way) and to Hyprland over their sockets.

use std::io::{Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::Context as _;

const PATIENCE: Duration = Duration::from_secs(2);

pub struct Sway(PathBuf);

impl Sway {
    pub const RUN: u32 = 0;
    pub const WORKSPACES: u32 = 1;
    pub const SUBSCRIBE: u32 = 2;
    pub const OUTPUTS: u32 = 3;
    pub const TREE: u32 = 4;
    pub const VERSION: u32 = 7;
    pub const CONFIG: u32 = 9;

    pub fn running() -> anyhow::Result<Self> {
        Ok(Self::at(
            std::env::var_os("SWAYSOCK").context("no socket")?.into(),
        ))
    }

    pub fn at(socket: PathBuf) -> Self {
        Self(socket)
    }

    pub fn connect(&self) -> anyhow::Result<UnixStream> {
        Ok(UnixStream::connect(&self.0)?)
    }

    pub fn send(stream: &mut UnixStream, kind: u32, text: &str) -> anyhow::Result<()> {
        let mut message = b"i3-ipc".to_vec();
        message.extend((text.len() as u32).to_ne_bytes());
        message.extend(kind.to_ne_bytes());
        message.extend(text.as_bytes());
        Ok(stream.write_all(&message)?)
    }

    pub fn receive(stream: &mut dyn std::io::Read) -> anyhow::Result<serde_json::Value> {
        let mut head = [0; 14];
        stream.read_exact(&mut head)?;
        let length = u32::from_ne_bytes(head[6..10].try_into()?);
        let mut text = Vec::new();
        stream.take(length.into()).read_to_end(&mut text)?;
        Ok(serde_json::from_slice(&text)?)
    }

    pub fn ask(&self, kind: u32, text: &str) -> anyhow::Result<serde_json::Value> {
        let mut stream = self.connect()?;
        stream.set_read_timeout(Some(PATIENCE))?;
        Self::send(&mut stream, kind, text)?;
        Self::receive(&mut stream)
    }

    pub fn run(&self, command: &str) -> anyhow::Result<()> {
        let answer = self.ask(Self::RUN, command)?;
        let failed = |it: &&serde_json::Value| it["success"] != true;
        match answer.as_array().and_then(|all| all.iter().find(failed)) {
            Some(failed) => anyhow::bail!("{}", failed["error"]),
            None => Ok(()),
        }
    }
}

/// The folder of its sockets.
#[derive(Clone)]
pub struct Hyprland(PathBuf);

impl Hyprland {
    pub fn running() -> anyhow::Result<Self> {
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let session = std::env::var("HYPRLAND_INSTANCE_SIGNATURE")?;
        Ok(Self(Path::new(&runtime).join("hypr").join(session)))
    }

    pub fn events(&self) -> anyhow::Result<UnixStream> {
        Ok(UnixStream::connect(self.0.join(".socket2.sock"))?)
    }

    pub fn ask(&self, text: &str) -> anyhow::Result<String> {
        let mut stream = UnixStream::connect(self.0.join(".socket.sock"))?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.write_all(text.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }

    pub fn json(&self, what: &str) -> anyhow::Result<serde_json::Value> {
        Ok(serde_json::from_str(&self.ask(&format!("j/{what}"))?)?)
    }

    /// `old` where its settings are in its own language, `new` where they are in Lua.
    pub fn tell(&self, old: &str, new: &str) -> anyhow::Result<()> {
        let mut answer = self.ask(old)?;
        if answer.trim() != "ok" {
            answer = self.ask(new)?;
        }
        anyhow::ensure!(answer.trim() == "ok", "Hyprland says {}", answer.trim());
        Ok(())
    }
}
