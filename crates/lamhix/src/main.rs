//! Lamhix: a fast, native, cross-platform launcher.
//!
//! Runs in the background; Alt+Space (Cmd+Space on macOS) toggles the launcher window.
//!
//! - `lamhix`: start (or show the already running one).
//! - `lamhix --hidden`: start without showing the window (for autostart).
//! - `lamhix toggle | show | hide`: control the running one, from a key of the desktop.
//! - `lamhix search <text>`: show it with `<text>` already typed.
//! - `lamhix convert <files> to <kind>`: turn files into another kind, without the window.
//! - `lamhix update`: install the latest release (through the running copy if there is one).
//! - `lamhix autostart [on|off]`: start at login, or check whether it does.
//! - `lamhix --version`: print the version.
//! - `lamhix bench [file]`: measure opening, searching and memory, write them as JSON.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod adjust;
mod ai;
mod app_control;
mod assets;
mod autostart;
mod bench;
mod bookmarks;
mod catalog;
mod chat;
mod clip_images;
mod clipboard_watch;
mod config;
mod convert;
#[cfg(all(unix, not(target_os = "macos")))]
mod desktop_ipc;
#[cfg(target_os = "linux")]
mod desktop_keys;
mod devices;
mod drawing;
#[cfg(target_os = "linux")]
mod emoji_font;
mod expander;
mod file_index;
mod fix_layout;
mod grid_view;
mod hotkey;
mod ipc;
mod launcher;
mod links;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux_scale;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux_screen;
#[cfg(all(unix, not(target_os = "macos")))]
mod linux_windows;
#[cfg(target_os = "macos")]
mod mac_apps;
#[cfg(target_os = "macos")]
mod mac_mouse;
#[cfg(target_os = "macos")]
mod mac_windows;
mod move_windows;
mod native;
mod net;
#[cfg(target_os = "macos")]
mod objc;
mod ocr;
mod permissions;
mod place_shadow;
mod plugin_host;
mod projects;
mod rates;
mod screen_text;
mod script_runner;
mod secrets;
mod selection;
mod settings_view;
mod store_list;
mod sync;
mod tasks;
mod text_input;
mod theme;
mod timers;
mod tray;
mod undo;
mod updater;
#[cfg(all(unix, not(target_os = "macos")))]
mod wayland_clipboard;
#[cfg(target_os = "linux")]
mod wayland_paste;
mod welcome_view;
#[cfg(target_os = "windows")]
mod win_apps;
#[cfg(target_os = "windows")]
mod win_place;
#[cfg(target_os = "windows")]
mod win_workspace;
mod workspace;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11_clipboard;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11_expander;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11_keyboard;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11_mouse;

use std::time::Instant;

use gpui::{App, QuitMode};

fn main() {
    let started = Instant::now();
    // Not a launcher but one of its extensions: nothing below is for it.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == plugin_host::EXTENSION) {
        let dir = args.next().unwrap_or_default();
        std::process::exit(lamhix_js::run(std::path::Path::new(&dir)));
    }
    // Nor this: a copy that turns one file into another kind.
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|arg| arg == convert::work::ONE) {
        let job = args.next().unwrap_or_default();
        std::process::exit(convert::work::one(std::path::Path::new(&job)));
    }
    // Or one that draws the first page of a PDF.
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg| arg == convert::work::LOOK) {
        std::process::exit(convert::work::look(&args[1..]));
    }
    if matches!(std::env::args().nth(1).as_deref(), Some("--version" | "-V")) {
        println!("lamhix {}", updater::VERSION);
        return;
    }
    env_logger::Builder::from_env(
        env_logger::Env::default()
            .default_filter_or("lamhix=info,lamhix_core=info,lamhix_link=info"),
    )
    .init();
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Opened by a link. Only the link counts: nothing a website puts after it.
    let link = args.first().and_then(|arg| links::search_for(arg));
    let args = if link.is_some() { Vec::new() } else { args };
    if let Some(search) = &link
        && ipc::send(ipc::Command::Search(search.clone()))
    {
        return;
    }
    if let Some(command) = ipc::Command::parse(&args.join(" ")) {
        let update = command == ipc::Command::Update;
        if ipc::send(command) {
            if update {
                println!("Lamhix is checking for updates; it shows what it finds.");
            }
            return;
        }
        if update {
            std::process::exit(updater::command_line());
        }
        eprintln!("Lamhix is not running. Start it with `lamhix --hidden`.");
        std::process::exit(1);
    }
    if args.first().map(String::as_str) == Some("autostart") {
        std::process::exit(autostart_command(args.get(1).map(String::as_str)));
    }
    if args.first().map(String::as_str) == Some("convert") {
        std::process::exit(convert::command_line(&args[1..]));
    }
    // What uninstalling does last.
    #[cfg(target_os = "linux")]
    if args.first().map(String::as_str) == Some("forget-hotkeys") {
        desktop_keys::forget();
        return;
    }
    // What shows Lamhix your windows on GNOME: `on`, or `off` when uninstalling.
    #[cfg(target_os = "linux")]
    if args.first().map(String::as_str) == Some("gnome-extension") {
        let done = match args.get(1).map(String::as_str) {
            Some("off") => linux_windows::gnome::remove(),
            _ => linux_windows::gnome::install(),
        };
        if let Err(err) = done {
            eprintln!("{err:#}");
            std::process::exit(1);
        }
        return;
    }
    let bench = (args.first().map(String::as_str) == Some("bench"))
        .then(|| bench::out_path(args.get(1).map(String::as_str)));
    let start_hidden = args.iter().any(|arg| arg == "--hidden");
    // Started again by an update.
    let updated = args.iter().any(|arg| arg == "--updated");
    // Single instance: hand over to the copy that is already running. A bench runs beside
    // it, without the hotkey, tray or socket.
    if bench.is_none() && ipc::is_running() {
        if !start_hidden {
            ipc::send(ipc::Command::Show);
        }
        return;
    }

    // Before anything writes to the data folder: whether it exists tells a new install.
    let intro = if bench.is_none() {
        welcome_view::startup(updated)
    } else {
        lamhix_core::welcome::Intro::Nothing
    };

    if let Some(dir) = lamhix_core::data_dir()
        && let Err(err) = lamhix_core::make_private(&dir)
    {
        log::warn!("{} may be open to others: {err}", dir.display());
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    let told_scale = linux_scale::tell();
    let app = gpui_platform::application()
        .with_assets(assets::Assets)
        .with_quit_mode(QuitMode::Explicit);
    // macOS hands links to the app itself, running or just started.
    let (opened, links) = async_channel::unbounded();
    app.on_open_urls(move |urls| {
        for search in urls.iter().filter_map(|url| links::search_for(url)) {
            opened.try_send(search).ok();
        }
    });
    // Opened again from Finder or the Dock while it runs in the background. Only macOS
    // starts no second copy, which would ask this one to show itself.
    app.on_reopen(|cx| launcher::show(Instant::now(), cx));
    app.run(move |cx: &mut App| {
        // GPUI has read it by now, and not before.
        #[cfg(all(unix, not(target_os = "macos")))]
        if told_scale {
            linux_scale::forget();
        }
        // A launcher lives in the background: no Dock icon, no place in Cmd+Tab. GPUI
        // makes every windowed app a regular one, whatever Info.plist's LSUIElement says.
        #[cfg(target_os = "macos")]
        cx.set_activation_policy(gpui::ActivationPolicy::Accessory);
        text_input::bind_keys(cx);
        launcher::bind_keys(cx);
        settings_view::bind_keys(cx);
        grid_view::bind_keys(cx);
        welcome_view::bind_keys(cx);
        config::init(cx);
        #[cfg(target_os = "linux")]
        emoji_font::init(cx);
        theme::apply(cx);
        catalog::init(cx);
        let settings = config::get(cx).clone();
        clipboard_watch::init(
            settings
                .clipboard_history
                .unwrap_or(clipboard_watch::DEFAULT_ENABLED),
            cx,
        );
        if bench.is_none() {
            devices::init(cx);
            hotkey::init(cx);
            expander::init(cx);
            move_windows::init(cx);
        }
        chat::init(cx);
        rates::init(cx);
        file_index::init(cx);
        bookmarks::init(cx);
        projects::init(cx);
        script_runner::init(cx);
        plugin_host::init(cx);
        if let Some(out) = bench.clone() {
            bench::run(started, out, cx);
            return;
        }
        sync::init(cx);
        tasks::init(cx);
        ipc::serve(cx);
        cx.background_executor()
            .spawn(async {
                // Read the languages now, not at the first letter you type.
                lamhix_core::lang::get();
                let keyboards = native::keyboards_installed();
                lamhix_core::layouts::set_installed(&keyboards);
                lamhix_core::translate::set_yours(&native::system_languages(), &keyboards);
            })
            .detach();
        tray::init(cx);
        updater::init(cx);
        store_list::init(cx);
        links::register();
        if updated {
            updater::announce_updated();
        }
        welcome_view::init(intro, cx);
        // A new install opens on the tour, even when started in the background.
        if start_hidden && intro != lamhix_core::welcome::Intro::Tour {
            launcher::prewarm(cx);
        } else {
            launcher::toggle(started, cx);
        }
        if let Some(search) = link {
            launcher::search(search, started, cx);
        }
        cx.spawn(async move |cx| {
            while let Ok(search) = links.recv().await {
                cx.update(|cx| launcher::search(search, Instant::now(), cx));
            }
        })
        .detach();
    });
}

/// `lamhix autostart [on|off]`: turn starting at login on or off, or print whether it is.
fn autostart_command(arg: Option<&str>) -> i32 {
    let result = match arg {
        Some("on") => autostart::set_enabled(true),
        Some("off") => autostart::set_enabled(false),
        None | Some("status") => Ok(()),
        Some(other) => {
            eprintln!("unknown option `{other}`: use `lamhix autostart on|off`");
            return 2;
        }
    };
    if let Err(err) = result {
        eprintln!("{err:#}");
        return 1;
    }
    let state = if autostart::is_enabled() { "on" } else { "off" };
    println!("Start at login: {state}");
    0
}
