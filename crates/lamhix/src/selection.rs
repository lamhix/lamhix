//! The text selected in the app in front: read it, and put another in its place.
//!
//! No system lets another app read a selection directly, so it is copied, and what was on
//! the clipboard is put back.

use std::time::Duration;

use gpui::{App, AsyncApp, Global};

use crate::{clipboard_watch, native};

/// Set while one is under way: the hotkey pressed again waits for nothing new.
struct Busy;
impl Global for Busy {}

/// Work with the clipboard without keeping what passes through it. False when something
/// else does so already.
pub fn begin(cx: &mut App) -> bool {
    if cx.has_global::<Busy>() {
        return false;
    }
    cx.set_global(Busy);
    clipboard_watch::pause(cx);
    true
}

pub fn end(cx: &mut App) {
    cx.remove_global::<Busy>();
    clipboard_watch::resume(cx);
}

/// The selected text, with the clipboard as it was. `None` when nothing is selected.
pub async fn read(cx: &mut AsyncApp) -> Option<String> {
    crate::launcher::keys_released(cx).await;
    // Ctrl+C stops what runs in a terminal. On Linux nothing has to be copied.
    if cfg!(windows) && native::terminal_in_front() {
        return None;
    }
    let text = if cfg!(all(unix, not(target_os = "macos"))) {
        copy(cx).await
    } else {
        let token = native::clipboard_token();
        let before = cx.update(native::save_clipboard);
        let text = copy(cx).await;
        if native::clipboard_token() != token {
            cx.update(|cx| native::restore_clipboard(before, cx));
        }
        text
    };
    text.filter(|text| !text.trim().is_empty())
}

/// Paste `text` over the selection, with the clipboard as it was.
pub async fn replace(text: String, cx: &mut AsyncApp) {
    crate::launcher::keys_released(cx).await;
    let before = cx.update(native::save_clipboard);
    if paste(text, cx).await {
        cx.update(|cx| native::restore_clipboard(before, cx));
    }
}

/// Paste `text`. True once the app has had time to read it from the clipboard; false when
/// the keys could not be pressed and the user was told to press them, so it stays there.
pub async fn paste(text: String, cx: &mut AsyncApp) -> bool {
    cx.update(|cx| native::copy_text(text, cx));
    native::paste_keystroke();
    let pasted = loop {
        match native::pasted() {
            Some(pasted) => break pasted,
            None => pause(cx, 50).await,
        }
    };
    if pasted {
        // The app reads the clipboard when it gets to the key press.
        pause(cx, 300).await;
    }
    pasted
}

/// Copy what is selected and read it; `None` when nothing is.
pub async fn copy(cx: &mut AsyncApp) -> Option<String> {
    // X11 and Wayland keep the selection where it can be read without copying.
    if cfg!(all(unix, not(target_os = "macos"))) {
        return cx
            .background_executor()
            .spawn(async { native::primary_selection() })
            .await;
    }
    let token = native::clipboard_token();
    native::copy_keystroke();
    for _ in 0..60 {
        pause(cx, 10).await;
        if native::clipboard_token() == token {
            continue;
        }
        // The app may still be writing it: try again a few times.
        for _ in 0..10 {
            let text = cx.update(|cx| cx.read_from_clipboard().and_then(|item| item.text()));
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                return Some(text);
            }
            pause(cx, 20).await;
        }
        break;
    }
    None
}

pub async fn pause(cx: &AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}
