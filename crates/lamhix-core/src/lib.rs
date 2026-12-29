//! The UI-free heart of Lamhix: finding apps, ranking them, launching them.
//! Kept free of GPUI so it builds and tests in seconds.

pub mod actions;
pub mod adjust;
pub mod ai;
pub mod apps;
pub mod bookmarks;
pub mod calc;
pub mod clipboard;
pub mod commands;
pub mod completion;
pub mod convert;
pub mod currency;
pub mod emoji;
pub mod files;
pub mod frecency;
pub mod gesture;
mod hangul;
pub mod icons;
pub mod items;
pub mod lang;
pub mod launch;
pub mod layouts;
pub mod linux_apps;
pub mod open_windows;
pub mod placement;
pub mod plugins;
pub mod preferences;
pub mod processes;
pub mod projects;
pub mod results;
pub mod screen_text;
pub mod script_commands;
pub mod search;
pub mod settings;
pub mod shortcuts;
pub mod snippets;
pub mod spotlight;
pub mod store;
pub mod sync;
pub mod system_settings;
pub mod tasks;
pub mod text_tools;
pub mod timers;
pub mod tools;
pub mod transfer;
pub mod translate;
pub mod undo;
pub mod uninstall;
pub mod unpacked_apps;
pub mod update;
pub mod web;
pub mod welcome;
#[cfg(target_os = "windows")]
mod win;
pub mod workspaces;

pub use apps::{AppEntry, Launch, discover};

/// Where Lamhix keeps what it learns about you (pins, usage, clipboard history):
/// `<data dir>/lamhix`. A separate copy started with `LAMHIX_INSTANCE` (the test runs) gets
/// `lamhix-<instance>` instead, so it never touches the data of the Lamhix you use.
pub fn data_dir() -> Option<std::path::PathBuf> {
    let name = match std::env::var("LAMHIX_INSTANCE") {
        Ok(instance) if !instance.is_empty() => format!("lamhix-{instance}"),
        _ => "lamhix".to_string(),
    };
    dirs::data_dir().map(|d| d.join(name))
}
/// Keep others who use this computer out of the folder `dir`: what you copied is in it. On
/// Windows folders in your profile are only yours already.
pub fn make_private(dir: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Write `path` so that it is never half written, whatever happens meanwhile: the old file
/// stays until the new one is complete.
pub fn replace_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    // Of a link (settings kept with other dotfiles) the file it leads to is replaced.
    let path = &path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".new");
    let new = path.with_file_name(name);
    let written = (|| {
        let mut file = std::fs::File::create(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        if let Ok(old) = std::fs::metadata(path) {
            std::fs::set_permissions(&new, old.permissions())?;
        }
        std::fs::rename(&new, path)
    })();
    written.or_else(|_| {
        let _ = std::fs::remove_file(&new);
        // A folder that takes no new files, or an editor that has this one open.
        std::fs::write(path, bytes)
    })
}

pub trait Start {
    /// Start a program that goes on by itself.
    fn start(&mut self) -> std::io::Result<()>;
}

impl Start for std::process::Command {
    fn start(&mut self) -> std::io::Result<()> {
        let child = self.spawn()?;
        // Nobody asks how it ended, but Unix keeps it in the list of processes until then.
        #[cfg(unix)]
        {
            let mut child = child;
            std::thread::Builder::new()
                .name("wait for a program".into())
                .spawn(move || child.wait())?;
        }
        #[cfg(not(unix))]
        drop(child);
        Ok(())
    }
}

pub mod app_cache {
    //! Saving the app list between runs.
    pub use crate::apps::{default_cache_path, load_cache, save_cache};
}
pub use frecency::{Frecency, now_secs};
pub use icons::{Icon, load_icons};
pub use items::{Action, Glyph, Item};
pub use launch::{launch, launch_on, open_target, reveal};
pub use search::Searcher;

#[cfg(test)]
mod tests {
    #[test]
    fn a_file_is_replaced_whole() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        super::replace_file(&path, b"one").unwrap();
        super::replace_file(&path, b"two").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            let link = dir.path().join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            super::replace_file(&link, b"three").unwrap();
            assert!(link.is_symlink());
            assert_eq!(std::fs::read(&path).unwrap(), b"three");
        }
    }
}
