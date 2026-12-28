//! Windows on GNOME's Wayland session, which shows them to nobody but extensions of its
//! own. So Lamhix brings one (`gnome/`), that answers on the message bus. GNOME takes a new
//! extension in when you sign in.

use std::path::PathBuf;

use anyhow::Context as _;
use futures_lite::future::block_on;
use lamhix_core::placement::Rect;
use lamhix_core::workspaces::Display;
use serde_json::Value;

use super::{Desktop, Found, NO_DESKTOP, kde};

const UUID: &str = "lamhix@lamhix.github.io";
const METADATA: &str = include_str!("../../gnome/metadata.json");
const WINDOWS: &str = include_str!("../../gnome/windows.js");
/// GNOME 45 took to modules.
const EXTENSION: &str = include_str!("../../gnome/extension.js");
const EXTENSION_BEFORE_45: &str = include_str!("../../gnome/extension-42.js");

pub struct Gnome(zbus::Proxy<'static>);

impl Gnome {
    pub fn connect() -> anyhow::Result<Self> {
        let proxy: zbus::Result<_> = block_on(async {
            let bus = zbus::Connection::session().await?;
            let path = "/org/gnome/Shell/Extensions/Lamhix";
            let proxy =
                zbus::Proxy::new(&bus, "org.gnome.Shell", path, "org.lamhix.Windows").await?;
            let _: String = proxy.call("Look", &()).await?;
            Ok(proxy)
        });
        Ok(Self(proxy.context(
            "GNOME doesn't show Lamhix your windows yet. Type “w ” in Lamhix and press Enter.",
        )?))
    }

    fn look(&self) -> anyhow::Result<Value> {
        let told: String = block_on(self.0.call("Look", &()))?;
        Ok(serde_json::from_str(&told)?)
    }

    /// Something that the first version of the extension didn't know yet.
    fn act_new(&self, id: u64, what: &str, by: i32) -> anyhow::Result<()> {
        self.act(id, what, Rect::new(by, 0, 0, 0)).map_err(|_| {
            anyhow::anyhow!("GNOME takes Lamhix's extension in anew when you sign in again.")
        })
    }

    fn act(&self, id: u64, what: &str, to: Rect) -> anyhow::Result<()> {
        let arguments = (id, what, to.x, to.y, to.width, to.height);
        let done: bool = block_on(self.0.call("Act", &arguments))?;
        anyhow::ensure!(done, "the window is gone");
        Ok(())
    }
}

/// What is missing before Lamhix sees windows here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    Extension,
    /// It is there, and GNOME hasn't taken it in yet.
    SignIn,
}

fn folder() -> Option<PathBuf> {
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    let data = data.or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/share")));
    Some(data?.join("gnome-shell/extensions").join(UUID))
}

pub fn missing() -> Option<Missing> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let gnome = desktop
        .split(':')
        .any(|it| it.eq_ignore_ascii_case("GNOME"));
    if !gnome || !crate::native::on_wayland() || Gnome::connect().is_ok() {
        return None;
    }
    let there = folder().is_some_and(|folder| folder.join("metadata.json").exists());
    Some(if there {
        Missing::SignIn
    } else {
        Missing::Extension
    })
}

/// Bring the extension up to date where it is there. GNOME takes it in at the next sign-in.
pub fn renew() {
    let Some(file) = folder().map(|folder| folder.join("extension.js")) else {
        return;
    };
    if std::fs::read_to_string(file).is_ok_and(|text| !text.contains(WINDOWS.trim_end()))
        && let Err(err) = install()
    {
        log::warn!("GNOME's extension stays as it was: {err:#}");
    }
}

/// Put the extension where GNOME looks for them and turn it on.
pub fn install() -> anyhow::Result<()> {
    let folder = folder().context("no home folder")?;
    let version = std::process::Command::new("gnome-shell")
        .arg("--version")
        .output()
        .context("asking GNOME for its version")?;
    let version = String::from_utf8_lossy(&version.stdout).to_string();
    let major: u32 = version
        .split_whitespace()
        .find_map(|word| word.split('.').next()?.parse().ok())
        .with_context(|| format!("GNOME says it is {version:?}"))?;
    let extension = if major >= 45 {
        EXTENSION.replace("/* windows.js */", WINDOWS)
    } else {
        EXTENSION_BEFORE_45.replace("/* windows.js */", WINDOWS)
    };
    std::fs::create_dir_all(&folder)?;
    let metadata = METADATA.replace("\"GNOME\"", &format!("\"{major}\""));
    std::fs::write(folder.join("extension.js"), extension)?;
    std::fs::write(folder.join("metadata.json"), metadata)?;
    turn(true)?;
    log::info!("GNOME's extension is in {}", folder.display());
    Ok(())
}

/// Take it away again.
pub fn remove() -> anyhow::Result<()> {
    let folder = folder().context("no home folder")?;
    if folder.exists() {
        turn(false)?;
        std::fs::remove_dir_all(&folder)?;
    }
    Ok(())
}

/// Not with `gnome-extensions`, which knows only those that GNOME took in already.
fn turn(on: bool) -> anyhow::Result<()> {
    let settings = |args: &[&str]| -> anyhow::Result<String> {
        let output = std::process::Command::new("gsettings")
            .args(args)
            .output()?;
        let error = String::from_utf8_lossy(&output.stderr);
        anyhow::ensure!(output.status.success(), "gsettings: {}", error.trim());
        Ok(String::from_utf8(output.stdout)?)
    };
    const SHELL: &str = "org.gnome.shell";
    const KEY: &str = "enabled-extensions";
    let list = settings(&["get", SHELL, KEY])?;
    let mut enabled: Vec<&str> = list.split('\'').skip(1).step_by(2).collect();
    if enabled.contains(&UUID) == on {
        return Ok(());
    }
    if on {
        enabled.push(UUID);
    } else {
        enabled.retain(|it| *it != UUID);
    }
    let list: Vec<String> = enabled.iter().map(|it| format!("'{it}'")).collect();
    settings(&["set", SHELL, KEY, &format!("[{}]", list.join(", "))]).map(drop)
}

impl Desktop for Gnome {
    fn windows(&mut self) -> anyhow::Result<Vec<Found>> {
        let told = self.look()?;
        let windows = told["windows"].as_array().into_iter().flatten();
        Ok(windows
            .map(|window| kde::found(window, window["id"].as_u64().unwrap_or_default()))
            .collect())
    }

    fn displays(&mut self) -> anyhow::Result<Vec<Display>> {
        Ok(kde::screens(&self.look()?))
    }

    fn focus(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "focus", Rect::new(0, 0, 0, 0))
    }

    fn close(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "close", Rect::new(0, 0, 0, 0))
    }

    fn bring(&mut self, id: u64) -> anyhow::Result<()> {
        self.act(id, "bring", Rect::new(0, 0, 0, 0))
    }

    fn put(&mut self, id: u64, to: Rect, maximized: bool) -> anyhow::Result<()> {
        self.act(id, if maximized { "maximize" } else { "put" }, to)
    }

    fn unmaximize(&mut self, id: u64) -> anyhow::Result<()> {
        self.act_new(id, "unmaximize", 0)
    }

    fn minimize(&mut self, id: u64) -> anyhow::Result<()> {
        self.act_new(id, "minimize", 0)
    }

    fn full_screen(&mut self, id: u64) -> anyhow::Result<()> {
        self.act_new(id, "fullscreen", 0)
    }

    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()> {
        let told = self.look()?;
        let to = told["desktop"].as_i64().map(|now| now + i64::from(by));
        if let Some(to) = to {
            let count = told["desktops"].as_i64().unwrap_or_default();
            anyhow::ensure!((0..count).contains(&to), NO_DESKTOP);
        }
        self.act_new(id, "desktop", by)
    }
}
