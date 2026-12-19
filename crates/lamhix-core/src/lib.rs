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
pub mod script_commands;
pub mod search;
pub mod settings;
pub mod snippets;
pub mod system_settings;
pub mod text_tools;
pub mod timers;
pub mod tools;
pub mod web;
#[cfg(target_os = "windows")]
mod win;

pub use apps::{AppEntry, Launch, discover};
pub mod app_cache {
    //! Saving the app list between runs.
    pub use crate::apps::{default_cache_path, load_cache, save_cache};
}
pub use frecency::{Frecency, now_secs};
pub use icons::{Icon, load_icons};
pub use items::{Action, Glyph, Item};
pub use launch::{launch, open_target, reveal};
pub use search::Searcher;
