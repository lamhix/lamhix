//! "Fix Wrong Keyboard Layout": the text selected in the app in front was typed with the
//! other keyboard on; replace it with what it should have been (`layouts::fix`).
//!
//! No system lets another app read a selection directly, so it is copied, converted and
//! pasted over itself, and what was on the clipboard is put back.

use gpui::{App, AsyncApp};

use crate::{native, selection};

/// Fix the selection in the app in front (Lamhix has just hidden, or was never shown).
pub fn run(cx: &mut App) {
    if !selection::begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        if let Err(problem) = fix_selection(cx).await {
            log::info!("fix layout: {problem}");
            native::notify("Nothing to fix".into(), problem.into());
        }
        cx.update(selection::end);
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
    let copied = selection::copy(cx).await;
    let installed = cx
        .background_executor()
        .spawn(async { native::keyboards_installed() })
        .await;
    let typed = copied.clone();
    let result = match copied {
        None => Err("Select the text you typed in the wrong language first."),
        Some(text) => lamhix_core::layouts::fix(&text, &installed)
            .ok_or("The selected text has no letters another keyboard could have typed."),
    };
    if let Ok(fixed) = &result {
        log::info!("fix layout: {} characters", fixed.chars().count());
        let (typed, text) = (typed.unwrap_or_default(), fixed.clone());
        cx.update(|cx| crate::undo::replaced(typed, text, cx));
        if !selection::paste(fixed.clone(), cx).await {
            return Ok(());
        }
    }
    if token.is_none() || native::clipboard_token() != token {
        cx.update(|cx| native::restore_clipboard(before, cx));
    }
    result.map(drop)
}
