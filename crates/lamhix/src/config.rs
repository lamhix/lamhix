use std::path::PathBuf;
use std::time::SystemTime;

use gpui::{App, Global};
use lamhix_core::settings::{self, Settings};

pub struct Config {
    settings: Settings,
    path: Option<PathBuf>,
    modified: Option<SystemTime>,
}
impl Global for Config {}

pub fn init(cx: &mut App) {
    let path = Settings::default_path();
    let (settings, error, modified) = load(path.as_deref());
    if let Some(error) = error {
        tell(
            &error,
            "the defaults apply, and what you copy is neither kept nor shared",
        );
    }
    cx.set_global(Config {
        settings,
        path,
        modified,
    });
}

fn load(path: Option<&std::path::Path>) -> (Settings, Option<String>, Option<SystemTime>) {
    let Some(path) = path else {
        return (Settings::default(), None, None);
    };
    let (settings, error) = Settings::load(path);
    (settings, error, settings::modified(path))
}

fn tell(error: &str, until: &str) {
    log::error!("settings.toml: {error}");
    let place = error.lines().next().unwrap_or_default();
    crate::native::notify(
        "settings.toml has a mistake".into(),
        format!("{place}. Until it is fixed, {until}."),
    );
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<Config>().settings
}

pub fn path(cx: &App) -> Option<PathBuf> {
    cx.global::<Config>().path.clone()
}

pub fn reload_if_changed(cx: &mut App) {
    let config = cx.global::<Config>();
    let Some(path) = config.path.clone() else {
        return;
    };
    if settings::modified(&path) != config.modified {
        reload(cx);
    }
}

pub fn reload(cx: &mut App) {
    let Some(path) = cx.global::<Config>().path.clone() else {
        return;
    };
    let (settings, error, modified) = load(Some(&path));
    if let Some(error) = error {
        cx.global_mut::<Config>().modified = modified;
        tell(&error, "the settings from before stay");
        return;
    }
    let old = std::mem::replace(&mut cx.global_mut::<Config>().settings, settings.clone());
    cx.global_mut::<Config>().modified = modified;
    log::info!("settings reloaded");
    crate::sync::look(cx);
    if old.hotkey != settings.hotkey || old.hotkeys != settings.hotkeys {
        crate::hotkey::apply(cx);
    }
    if (old.theme != settings.theme || old.accent != settings.accent) && crate::theme::apply(cx) {
        cx.refresh_windows();
    }
    if old.snippets != settings.snippets || old.snippet_expansion != settings.snippet_expansion {
        crate::expander::apply(cx);
    }
    if old.mouse_keys != settings.mouse_keys {
        crate::move_windows::apply(cx);
    }
    if old.keep_chats != settings.keep_chats {
        crate::chat::save(cx);
    }
    if old.clipboard_history != settings.clipboard_history {
        crate::clipboard_watch::set_enabled(
            settings
                .clipboard_history
                .unwrap_or(crate::clipboard_watch::DEFAULT_ENABLED),
            cx,
        );
    }
}

pub fn change(
    cx: &mut App,
    change: impl FnOnce(&mut lamhix_core::preferences::Document),
) -> anyhow::Result<()> {
    let (before, after) = write(cx, change)?;
    crate::undo::settings_changed(&before, &after, cx);
    Ok(())
}

pub fn change_quietly(
    cx: &mut App,
    change: impl FnOnce(&mut lamhix_core::preferences::Document),
) -> anyhow::Result<()> {
    write(cx, change).map(drop)
}

fn write(
    cx: &mut App,
    change: impl FnOnce(&mut lamhix_core::preferences::Document),
) -> anyhow::Result<(
    lamhix_core::preferences::Document,
    lamhix_core::preferences::Document,
)> {
    use lamhix_core::preferences as prefs;
    let path = path(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    let mut doc =
        prefs::load(&path).map_err(|err| anyhow::anyhow!("settings.toml has a mistake: {err}"))?;
    let before = doc.clone();
    change(&mut doc);
    prefs::save(&path, &doc)?;
    reload(cx);
    Ok((before, doc))
}

pub fn open_in_editor(cx: &App) -> anyhow::Result<()> {
    let path = cx
        .global::<Config>()
        .path
        .clone()
        .ok_or_else(|| anyhow::anyhow!("no config folder"))?;
    Settings::ensure_file(&path)?;
    #[cfg(target_os = "macos")]
    {
        use lamhix_core::Start as _;
        std::process::Command::new("open")
            .arg("-t")
            .arg(&path)
            .start()?;
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let opened = lamhix_core::open_target(&path.to_string_lossy());
        #[cfg(target_os = "windows")]
        if opened.is_err() {
            use lamhix_core::Start as _;
            std::process::Command::new("notepad").arg(&path).start()?;
            return Ok(());
        }
        opened
    }
}
