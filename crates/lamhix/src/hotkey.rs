//! The global "show launcher" hotkey, Alt+Space unless settings say otherwise.
//!
//! Works on Windows, macOS and X11. Wayland has no global hotkey API for normal clients;
//! there users bind a compositor shortcut to `lamhix toggle`.

use std::time::Instant;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

const DEFAULT: &str = "Alt+Space";

/// Keeps the hotkey registered for as long as the app runs.
struct Registration {
    manager: GlobalHotKeyManager,
    current: Option<HotKey>,
}
impl Global for Registration {}

pub fn init(spec: &str, cx: &mut App) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(err) => {
            log::warn!("global hotkeys unavailable: {err}");
            return;
        }
    };

    // The callback runs on the hotkey backend's thread; forward to GPUI's foreground executor.
    let (tx, rx) = async_channel::unbounded::<Instant>();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = tx.try_send(Instant::now());
        }
    }));
    cx.set_global(Registration {
        manager,
        current: None,
    });
    rebind(spec, cx);

    cx.spawn(async move |cx| {
        while let Ok(pressed_at) = rx.recv().await {
            cx.update(|cx| crate::launcher::toggle(pressed_at, cx));
        }
    })
    .detach();
}

/// Let go of the hotkey while the settings screen records a new one, so pressing the old
/// one there doesn't close the launcher. [`rebind`] takes it back.
pub fn suspend(cx: &mut App) {
    if !cx.has_global::<Registration>() {
        return;
    }
    let registration = cx.global_mut::<Registration>();
    if let Some(old) = registration.current.take() {
        let _ = registration.manager.unregister(old);
    }
}

/// Whether `spec` is a hotkey this platform can register.
pub fn is_valid(spec: &str) -> bool {
    spec.parse::<HotKey>().is_ok()
}

/// Register `spec` ("Ctrl+Shift+K") in place of the current hotkey. An invalid spec
/// falls back to Alt+Space.
pub fn rebind(spec: &str, cx: &mut App) {
    if !cx.has_global::<Registration>() {
        return;
    }
    let hotkey = spec.parse::<HotKey>().unwrap_or_else(|err| {
        log::error!("hotkey \"{spec}\" is not valid ({err}); using {DEFAULT}");
        DEFAULT.parse().expect("the default hotkey parses")
    });
    let registration = cx.global_mut::<Registration>();
    if let Some(old) = registration.current.take() {
        let _ = registration.manager.unregister(old);
    }
    match registration.manager.register(hotkey) {
        Ok(()) => {
            registration.current = Some(hotkey);
            log::info!("{spec} opens the launcher");
        }
        Err(err) => log::warn!("could not register {spec} (is another app using it?): {err}"),
    }
}
