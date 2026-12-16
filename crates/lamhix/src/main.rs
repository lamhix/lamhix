//! Lamhix: a fast, native, cross-platform launcher.
//!
//! Runs in the background; Alt+Space toggles the launcher window.
//! `lamhix --hidden` starts without showing the window (for autostart).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod catalog;
mod hotkey;
mod launcher;
mod native;
mod text_input;

use std::time::Instant;

use gpui::{App, QuitMode};

fn main() {
    let started = Instant::now();
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("lamhix=info,lamhix_core=info"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();

    let start_hidden = args.iter().any(|arg| arg == "--hidden");

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            text_input::bind_keys(cx);
            launcher::bind_keys(cx);
            catalog::init(cx);
            hotkey::init(cx);
            if start_hidden {
                launcher::prewarm(cx);
            } else {
                launcher::toggle(started, cx);
            }
        });
}
