//! The text selected in the app in front: read it, and put another in its place.
//!
//! No system lets another app read a selection directly, so it is copied, and what was on
//! the clipboard is put back.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{App, AsyncApp, ClipboardEntry, Global};
use lamhix_core::convert;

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

/// What is selected in an app.
pub enum Selected {
    Text(String),
    /// In a file manager.
    Files(Vec<PathBuf>),
}

/// What is selected, with the clipboard as it was. `None` when nothing is.
pub async fn read(cx: &mut AsyncApp) -> Option<Selected> {
    crate::launcher::keys_released(cx).await;
    // Ctrl+C stops what runs in a terminal. On Linux nothing has to be copied.
    if cfg!(windows) && native::terminal_in_front() {
        return None;
    }
    let selected = if cfg!(all(unix, not(target_os = "macos"))) {
        copied(cx).await
    } else {
        let token = native::clipboard_token();
        let before = cx.update(native::save_clipboard);
        let selected = copied(cx).await;
        if native::clipboard_token() != token {
            cx.update(|cx| native::restore_clipboard(before, cx));
        }
        selected
    };
    selected.filter(|selected| match selected {
        Selected::Text(text) => !text.trim().is_empty(),
        Selected::Files(files) => !files.is_empty(),
    })
}

/// The files selected in the file manager in front, else those that were copied. Neither
/// changes the clipboard.
pub async fn files(cx: &mut AsyncApp) -> Vec<PathBuf> {
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    if let Some(Selected::Files(files)) = read(cx).await {
        return files;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(files) = linux_files(cx).await {
        return files;
    }
    let item = cx.update(|cx| native::read_copied(cx));
    let entries = item.iter().flat_map(|item| item.entries());
    let mut files = Vec::new();
    for entry in entries {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => files.extend(paths.paths().to_vec()),
            ClipboardEntry::String(text) => files.extend(convert::paths(&text.text)),
            ClipboardEntry::Image(_) => {}
        }
    }
    // They come as text too on some systems.
    let mut seen = std::collections::HashSet::new();
    files.retain(|file| seen.insert(file.clone()));
    files
}

/// File managers don't put files where [`native::primary_selection`] is, so they are copied.
/// The clipboard is asked off the main thread: it may be Lamhix's own.
#[cfg(all(unix, not(target_os = "macos")))]
async fn linux_files(cx: &mut AsyncApp) -> Option<Vec<PathBuf>> {
    crate::launcher::keys_released(cx).await;
    let aside = cx.background_executor().clone();
    let before = aside.spawn(async { native::copied_files() }).await;
    let in_front = || aside.spawn(async { crate::linux_windows::file_manager_in_front() });
    if !in_front().await {
        // Lamhix was in front of it just now.
        pause(cx, 100).await;
        if !in_front().await {
            return before;
        }
    }
    let text = cx
        .update(|cx| native::read_copied(cx))
        .and_then(|item| item.text());
    for turn in 0..45 {
        // Once more if nothing came of it: some take a moment to have the keyboard again.
        if turn % 15 == 0 {
            native::copy_keystroke();
        }
        pause(cx, 20).await;
        let now = aside.spawn(async { native::copied_files() }).await;
        if now.is_none() || now == before {
            continue;
        }
        match (before, text) {
            (Some(before), _) => {
                let before: Vec<_> = before
                    .iter()
                    .map(|file| file.display().to_string())
                    .collect();
                native::copy_as_files(&before);
            }
            (None, Some(text)) => cx.update(|cx| native::copy_text(text, cx)),
            (None, None) => {}
        }
        return now;
    }
    // Those that were copied, or nothing is selected.
    before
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

/// Copy the selected text and read it; `None` when none is.
pub async fn copy(cx: &mut AsyncApp) -> Option<String> {
    match copied(cx).await? {
        Selected::Text(text) => Some(text),
        Selected::Files(_) => None,
    }
}

async fn copied(cx: &mut AsyncApp) -> Option<Selected> {
    // X11 and Wayland keep the selection where it can be read without copying.
    if cfg!(all(unix, not(target_os = "macos"))) {
        let read = cx
            .background_executor()
            .spawn(async { native::primary_selection() });
        return read.await.map(Selected::Text);
    }
    let token = native::clipboard_token();
    native::copy_keystroke();
    // By the clock: macOS stretches short pauses while Lamhix is hidden.
    let began = Instant::now();
    while began.elapsed() < Duration::from_millis(600) {
        pause(cx, 10).await;
        if native::clipboard_token() == token {
            continue;
        }
        // The app may still be writing it: try again a few times.
        for _ in 0..10 {
            let item = cx.update(|cx| cx.read_from_clipboard());
            // Files come with their names as text on some systems.
            let files = item.iter().flat_map(|item| item.entries());
            let files = files.filter_map(|entry| match entry {
                ClipboardEntry::ExternalPaths(paths) => Some(paths.paths().to_vec()),
                _ => None,
            });
            let files: Vec<PathBuf> = files.flatten().collect();
            if !files.is_empty() {
                return Some(Selected::Files(files));
            }
            let text = item.and_then(|item| item.text());
            if let Some(text) = text.filter(|text| !text.is_empty()) {
                return Some(Selected::Text(text));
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
