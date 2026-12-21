//! Keeps clipboard history: checks the clipboard twice a second and records new text
//! (stored and searched by `lamhix_core::clipboard`).
//!
//! Copies that apps mark as private (password managers) are skipped on Windows. macOS and
//! Linux have no such check yet, so history is off there unless turned on in settings.

use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::clipboard::{Clip, History, save_to};
use lamhix_core::now_secs;

use crate::native;

const POLL: Duration = Duration::from_millis(500);

struct ClipboardHistory {
    history: History,
    enabled: bool,
    last_token: Option<u32>,
    last_text: Option<String>,
    /// Lamhix itself is using the clipboard (see `fix_layout`).
    paused: bool,
}
impl Global for ClipboardHistory {}

/// On by default only where private copies can be recognised.
pub const DEFAULT_ENABLED: bool = cfg!(target_os = "windows");

pub fn init(enabled: bool, cx: &mut App) {
    cx.set_global(ClipboardHistory {
        history: History::default(),
        enabled: false,
        last_token: None,
        last_text: None,
        paused: false,
    });
    set_enabled(enabled, cx);
    // Runs even while history is off (then it only checks the flag), so turning it on in
    // settings takes effect at once.
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            cx.update(poll);
        }
    })
    .detach();
}

/// Start or stop recording. Turning it on loads the saved history; turning it off keeps
/// the file (clear it with the "Clear Clipboard History" command).
pub fn set_enabled(enabled: bool, cx: &mut App) {
    let state = cx.global_mut::<ClipboardHistory>();
    if state.enabled == enabled {
        if !enabled {
            log::info!("clipboard history is off");
        }
        return;
    }
    state.enabled = enabled;
    if enabled {
        state.history = History::load(History::default_path());
        // What is on the clipboard now was copied before; only later copies are recorded.
        state.last_token = native::clipboard_token();
        state.last_text = None;
        log::info!("clipboard history is on");
    } else {
        state.history = History::default();
        log::info!("clipboard history is off");
    }
}

/// Don't record what is copied from now until [`resume`].
pub fn pause(cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() {
        // Something copied a moment ago still counts.
        poll(cx);
        cx.global_mut::<ClipboardHistory>().paused = true;
    }
}

/// Record again. What is on the clipboard now was there before.
pub fn resume(cx: &mut App) {
    if !cx.has_global::<ClipboardHistory>() {
        return;
    }
    let text = match native::clipboard_token() {
        Some(_) => None,
        None => cx.read_from_clipboard().and_then(|item| item.text()),
    };
    let state = cx.global_mut::<ClipboardHistory>();
    state.last_token = native::clipboard_token();
    if text.is_some() {
        state.last_text = text;
    }
    state.paused = false;
}

fn poll(cx: &mut App) {
    let state = cx.global::<ClipboardHistory>();
    if !state.enabled || state.paused {
        return;
    }
    let token = native::clipboard_token();
    let state = cx.global::<ClipboardHistory>();
    if token.is_some() && token == state.last_token {
        return;
    }
    let text = if native::clipboard_is_private() {
        None
    } else {
        cx.read_from_clipboard().and_then(|item| item.text())
    };
    let state = cx.global_mut::<ClipboardHistory>();
    state.last_token = token;
    let Some(text) = text else { return };
    // Without a token, compare with what was last seen so an old copy isn't re-added.
    if state.last_text.as_ref() == Some(&text) {
        return;
    }
    let changed = state.history.push(&text, now_secs());
    state.last_text = Some(text);
    if changed {
        save(cx);
    }
}

fn save(cx: &mut App) {
    let (path, clips) = cx.global::<ClipboardHistory>().history.snapshot();
    let Some(path) = path else { return };
    cx.background_spawn(async move {
        if let Err(err) = save_to(&path, &clips) {
            log::warn!("could not save clipboard history: {err:#}");
        }
    })
    .detach();
}

/// History, newest first (empty when it is off).
pub fn clips(cx: &App) -> &[Clip] {
    cx.try_global::<ClipboardHistory>()
        .map_or(&[], |state| state.history.clips())
}

pub fn remove(text: &str, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>()
        && cx.global_mut::<ClipboardHistory>().history.remove(text)
    {
        save(cx);
    }
}

pub fn clear(cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() {
        cx.global_mut::<ClipboardHistory>().history.clear();
        log::info!("clipboard history cleared");
        save(cx);
    }
}
