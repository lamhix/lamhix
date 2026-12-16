//! The UI-free heart of Lamhix: finding apps, ranking them, launching them.
//! Kept free of GPUI so it builds and tests in seconds.

pub mod apps;
pub mod launch;

pub use apps::{AppEntry, Launch, discover};
pub use launch::launch;
