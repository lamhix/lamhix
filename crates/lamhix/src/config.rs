//! The loaded `settings.toml`, reloaded when the file changes (checked each time the
//! launcher opens, so edits apply without a restart).

use std::path::PathBuf;
use std::time::SystemTime;

use gpui::{App, Global};
use lamhix_core::settings::{self, Settings};

struct Config {
    settings: Settings,
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
}
impl Global for Config {}

pub fn init(cx: &mut App) {
    let path = Settings::default_path();
    let (settings, modified) = load(path.as_deref());
    cx.set_global(Config {
        settings,
        path,
        modified,
    });
}

fn load(path: Option<&std::path::Path>) -> (Settings, Option<SystemTime>) {
    let Some(path) = path else {
        return (Settings::default(), None);
    };
    let (settings, error) = Settings::load(path);
    if let Some(error) = error {
        log::error!("{}: {error}; using defaults", path.display());
    }
    (settings, settings::modified(path))
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Config>().settings
}

/// Reload if the file changed since it was read; apply what can change while running.
pub fn reload_if_changed(cx: &mut App) {
    let config = cx.global::<Config>();
    let Some(path) = config.path.clone() else {
        return;
    };
    let modified = settings::modified(&path);
    if modified == config.modified {
        return;
    }
    let (settings, modified) = load(Some(&path));
    let old = std::mem::replace(&mut cx.global_mut::<Config>().settings, settings.clone());
    cx.global_mut::<Config>().modified = modified;
    log::info!("settings reloaded");
    if old.hotkey != settings.hotkey {
        crate::hotkey::rebind(&settings.hotkey, cx);
    }
    if old.clipboard_history != settings.clipboard_history {
        log::warn!("restart Lamhix to turn clipboard history on or off");
    }
}

/// Create the file if needed and open it in the user's editor.
pub fn open_in_editor(cx: &App) -> anyhow::Result<()> {
    let path = cx
        .global::<Config>()
        .path
        .clone()
        .ok_or_else(|| anyhow::anyhow!("no config folder"))?;
    Settings::ensure_file(&path)?;
    #[cfg(target_os = "macos")]
    {
        // `-t`: the default text editor, whatever handles .toml.
        std::process::Command::new("open")
            .arg("-t")
            .arg(&path)
            .spawn()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let opened = lamhix_core::open_target(&path.to_string_lossy());
        // Windows has no editor for .toml out of the box.
        #[cfg(target_os = "windows")]
        if opened.is_err() {
            std::process::Command::new("notepad").arg(&path).spawn()?;
            return Ok(());
        }
        opened
    }
}
