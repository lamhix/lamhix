//! "Fix Wrong Keyboard Layout": the text selected in the app in front was typed with the
//! other keyboard on; replace it with what it should have been (`layouts::fix`).
//!
//! No system lets another app read a selection directly, so it is copied, converted and
//! pasted over itself, and what was on the clipboard is put back.

use std::time::Duration;

use gpui::{App, AsyncApp, ClipboardItem, Global};

use crate::{clipboard_watch, native};

/// Set while one is under way: the hotkey pressed again waits for nothing new.
struct Busy;
impl Global for Busy {}

/// Fix the selection in the app in front (Lamhix has just hidden, or was never shown).
pub fn run(cx: &mut App) {
    if cx.has_global::<Busy>() {
        return;
    }
    cx.set_global(Busy);
    clipboard_watch::pause(cx);
    cx.spawn(async move |cx| {
        if let Err(problem) = fix_selection(cx).await {
            log::info!("fix layout: {problem}");
            native::notify("Nothing to fix".into(), problem.into());
        }
        cx.update(|cx| {
            cx.remove_global::<Busy>();
            clipboard_watch::resume(cx);
        });
    })
    .detach();
}

async fn fix_selection(cx: &mut AsyncApp) -> Result<(), &'static str> {
    crate::launcher::keys_released(cx).await;
    if native::terminal_in_front() {
        return Err("Text in a terminal can't be replaced.");
    }
    let token = native::clipboard_token();
    let before = cx.update(native::save_clipboard);
    let copied = copy_selection(cx).await;
    let installed = cx
        .background_executor()
        .spawn(async { native::keyboards_installed() })
        .await;
    let result = match copied {
        None => Err("Select the text you typed in the wrong language first."),
        Some(text) => lamhix_core::layouts::fix(&text, &installed)
            .ok_or("The selected text has no letters another keyboard could have typed."),
    };
    if let Ok(fixed) = &result {
        log::info!("fix layout: {} characters", fixed.chars().count());
        cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(fixed.clone())));
        native::paste_keystroke();
        // The app reads the clipboard when it gets to the key press.
        pause(cx, 300).await;
    }
    if token.is_none() || native::clipboard_token() != token {
        cx.update(|cx| native::restore_clipboard(before, cx));
    }
    result.map(drop)
}

/// Copy what is selected and read it; `None` when nothing is.
async fn copy_selection(cx: &mut AsyncApp) -> Option<String> {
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

async fn pause(cx: &AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}
