//! The global "show launcher" hotkey: Alt+Space (Option+Space on macOS).
//!
//! Works on Windows, macOS and X11. Wayland has no global hotkey API for normal clients;
//! there users will bind a compositor shortcut to `lamhix toggle` (coming with IPC).

use std::time::Instant;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global};

/// Keeps the hotkey registered for as long as the app runs.
struct HotkeyRegistration {
    _manager: GlobalHotKeyManager,
}
impl Global for HotkeyRegistration {}

pub fn init(cx: &mut App) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(err) => {
            log::warn!("global hotkeys unavailable: {err}");
            return;
        }
    };
    let hotkey = HotKey::new(Some(Modifiers::ALT), Code::Space);
    if let Err(err) = manager.register(hotkey) {
        log::warn!("could not register Alt+Space (is another launcher using it?): {err}");
        return;
    }

    // The callback runs on the hotkey backend's thread; forward to GPUI's foreground executor.
    let (tx, rx) = async_channel::unbounded::<Instant>();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = tx.try_send(Instant::now());
        }
    }));
    cx.set_global(HotkeyRegistration { _manager: manager });

    cx.spawn(async move |cx| {
        while let Ok(pressed_at) = rx.recv().await {
            cx.update(|cx| crate::launcher::toggle(pressed_at, cx));
        }
    })
    .detach();
    log::info!("Alt+Space opens the launcher");
}
