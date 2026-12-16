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
}
impl Global for ClipboardHistory {}

/// On by default only where private copies can be recognised.
pub const DEFAULT_ENABLED: bool = cfg!(target_os = "windows");

pub fn init(enabled: bool, cx: &mut App) {
    let history = if enabled {
        History::load(History::default_path())
    } else {
        History::default()
    };
    cx.set_global(ClipboardHistory {
        history,
        enabled,
        last_token: None,
        last_text: None,
    });
    if !enabled {
        log::info!("clipboard history is off");
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(POLL).await;
            cx.update(poll);
        }
    })
    .detach();
}

fn poll(cx: &mut App) {
    let token = native::clipboard_token();
    let state = cx.global::<ClipboardHistory>();
    if !state.enabled || (token.is_some() && token == state.last_token) {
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
