//! Lamhix: a fast, native, cross-platform launcher.
//!
//! Runs in the background; Alt+Space toggles the launcher window.
//!
//! - `lamhix`: start (or show the already running one).
//! - `lamhix --hidden`: start without showing the window (for autostart).
//! - `lamhix toggle | show | hide`: control the running one (bind these on Wayland).

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod autostart;
mod catalog;
mod hotkey;
mod ipc;
mod launcher;
mod native;
mod text_input;
mod tray;

use std::time::Instant;

use gpui::{App, QuitMode};

fn main() {
    let started = Instant::now();
    env_logger::Builder::from_env(
        env_logger::Env::default().default_filter_or("lamhix=info,lamhix_core=info"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(command) = args.first().and_then(|arg| ipc::Command::parse(arg)) {
        if ipc::send(command) {
            return;
        }
        eprintln!("Lamhix is not running. Start it with `lamhix --hidden`.");
        std::process::exit(1);
    }
    let start_hidden = args.iter().any(|arg| arg == "--hidden");
    // Single instance: hand over to the copy that is already running.
    if ipc::is_running() {
        if !start_hidden {
            ipc::send(ipc::Command::Show);
        }
        return;
    }

    gpui_platform::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(move |cx: &mut App| {
            text_input::bind_keys(cx);
            launcher::bind_keys(cx);
            catalog::init(cx);
            hotkey::init(cx);
            ipc::serve(cx);
            tray::init(cx);
            if start_hidden {
                launcher::prewarm(cx);
            } else {
                launcher::toggle(started, cx);
            }
        });
}
