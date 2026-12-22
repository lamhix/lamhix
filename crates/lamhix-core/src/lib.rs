//! The UI-free heart of Lamhix: finding apps, ranking them, launching them.
//! Kept free of GPUI so it builds and tests in seconds.

pub mod actions;
pub mod apps;
pub mod bookmarks;
pub mod calc;
pub mod clipboard;
pub mod commands;
pub mod currency;
pub mod emoji;
pub mod extensions;
pub mod files;
pub mod frecency;
pub mod icons;
pub mod items;
pub mod lang;
pub mod launch;
pub mod layouts;
pub mod open_windows;
pub mod placement;
pub mod plugins;
pub mod prayer;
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
pub mod system_settings;
pub mod text_tools;
pub mod timers;
pub mod tools;
pub mod transfer;
pub mod uninstall;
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
pub mod app_cache {
    //! Saving the app list between runs.
    pub use crate::apps::{default_cache_path, load_cache, save_cache};
}
pub use frecency::{Frecency, now_secs};
pub use icons::{Icon, load_icons};
pub use items::{Action, Glyph, Item};
pub use launch::{launch, launch_on, open_target, reveal};
pub use search::Searcher;
