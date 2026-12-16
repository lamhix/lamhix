//! The UI-free heart of Lamhix: finding apps, ranking them, launching them.
//! Kept free of GPUI so it builds and tests in seconds.

pub mod apps;
pub mod calc;
pub mod frecency;
pub mod icons;
pub mod launch;
pub mod layouts;
pub mod search;
#[cfg(target_os = "windows")]
mod win;

pub use apps::{AppEntry, Launch, discover};
pub mod app_cache {
    //! Saving the app list between runs.
    pub use crate::apps::{default_cache_path, load_cache, save_cache};
}
pub use frecency::{Frecency, now_secs};
pub use icons::{Icon, load_icons};
pub use launch::launch;
pub use search::Searcher;
