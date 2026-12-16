//! The UI-free heart of Lamhix: finding apps, ranking them, launching them.
//! Kept free of GPUI so it builds and tests in seconds.

pub mod apps;
pub mod frecency;
pub mod icons;
pub mod launch;
pub mod search;
#[cfg(target_os = "windows")]
mod win;

pub use apps::{AppEntry, Launch, discover};
pub use frecency::{Frecency, now_secs};
pub use icons::{Icon, load_icons};
pub use launch::launch;
pub use search::Searcher;
