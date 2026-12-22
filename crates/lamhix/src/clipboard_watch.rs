//! Keeps clipboard history: checks the clipboard twice a second and records new text,
//! images and files (stored and searched by `lamhix_core::clipboard`).
//!
//! Copied text also goes to the paired computers (`devices`), with or without a history.
//!
//! Copies that apps mark as private (password managers) are skipped on Windows and macOS.
//! Linux has no such check yet. History is off outside Windows unless turned on in settings.

use std::time::Duration;

use gpui::{App, AppContext as _, ClipboardEntry, Global, ImageFormat};
use lamhix_core::clipboard::{Clip, History, images_dir};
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
    /// Whether copies were looked at last time, for the history or to share them.
    watching: bool,
    /// Text Lamhix put on the clipboard itself, which isn't a copy like others.
    own: Option<(String, Own)>,
    /// What was shared last: reading it again is no new copy.
    shared: Option<String>,
}
impl Global for ClipboardHistory {}

/// What to do with text that Lamhix puts on the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    /// From another computer's list: it stays there and doesn't go back.
    FromDevice,
    /// A password it made: not for other computers.
    Secret,
}

/// Text about to be put on the clipboard is not a copy like others.
pub fn is_own(text: &str, own: Own, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() {
        cx.global_mut::<ClipboardHistory>().own = Some((text.to_string(), own));
    }
}

/// On by default only on Windows, where it always has been.
pub const DEFAULT_ENABLED: bool = cfg!(target_os = "windows");

pub fn init(enabled: bool, cx: &mut App) {
    cx.set_global(ClipboardHistory {
        history: History::default(),
        enabled: false,
        last_token: None,
        last_text: None,
        paused: false,
        watching: false,
        own: None,
        shared: None,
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
        state.watching = true;
        log::info!("clipboard history is on");
        let snapshot = state.history.snapshot();
        cx.background_spawn(async move {
            if let Some(dir) = images_dir() {
                snapshot.delete_strays(&dir);
            }
        })
        .detach();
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
    let sharing = crate::devices::sharing(cx);
    let token = native::clipboard_token();
    let state = cx.global_mut::<ClipboardHistory>();
    if state.paused {
        return;
    }
    if !state.enabled && !sharing {
        state.watching = false;
        return;
    }
    if !state.watching {
        // What is on the clipboard now was copied before; only later copies count.
        state.watching = true;
        state.last_token = token;
        if token.is_none() {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            cx.global_mut::<ClipboardHistory>().last_text = text;
        }
        return;
    }
    if token.is_some() && token == state.last_token {
        return;
    }
    let private = native::clipboard_is_private();
    let share = !private && crate::devices::may_share(cx);
    let item = if private {
        None
    } else {
        cx.read_from_clipboard()
    };
    // Something else was copied while looking: what was found is about the copy before.
    if token.is_some() && token != native::clipboard_token() {
        return;
    }
    let state = cx.global_mut::<ClipboardHistory>();
    state.last_token = token;
    let Some(item) = item else { return };
    // Without a token the clipboard is read again and again: text only then, compared with
    // what was last seen so an old copy isn't added again.
    if token.is_none() {
        let text = item.text();
        if text.is_none() || state.last_text == text {
            return;
        }
        state.last_text = text.clone();
        add_text(text.unwrap_or_default(), share, cx);
        return;
    }
    let mut image = None;
    let mut text = None;
    for entry in item.into_entries() {
        match entry {
            ClipboardEntry::ExternalPaths(paths) => {
                let files = paths.paths().iter().map(|p| p.display().to_string());
                add(Clip::files(files.collect(), now_secs()), cx);
                return;
            }
            ClipboardEntry::String(string) if !string.text.trim().is_empty() => {
                text.get_or_insert(string.text);
            }
            ClipboardEntry::Image(picture) if picture.format != ImageFormat::SVG => {
                image.get_or_insert(picture);
            }
            _ => {}
        }
    }
    // Spreadsheets and editors copy a picture of the text beside it.
    match (text, image) {
        (Some(text), _) => add_text(text, share, cx),
        (None, Some(image)) => add_image(image, cx),
        (None, None) => {}
    }
}

fn add_text(text: String, share: bool, cx: &mut App) {
    let state = cx.global_mut::<ClipboardHistory>();
    let own = match &state.own {
        Some((own, kind)) if *own == text => Some(*kind),
        _ => None,
    };
    if own.is_none() {
        state.own = None;
    }
    if own == Some(Own::FromDevice) {
        return;
    }
    if own.is_none() && state.shared.as_ref() != Some(&text) && !text.trim().is_empty() {
        state.shared = Some(text.clone());
        if share {
            crate::devices::share(&text, cx);
        }
    }
    add(Clip::text(text, now_secs()), cx);
}

fn add(clip: Clip, cx: &mut App) {
    if !cx.global::<ClipboardHistory>().enabled {
        return;
    }
    if cx.global_mut::<ClipboardHistory>().history.push(clip) {
        save(cx);
    }
}

fn add_image(image: gpui::Image, cx: &mut App) {
    let Some(dir) = images_dir() else { return };
    let copied_at = now_secs();
    let stored = cx.background_spawn(async move { crate::clip_images::store(image.bytes(), &dir) });
    cx.spawn(async move |cx| match stored.await {
        Ok(image) => cx.update(|cx| {
            // Turned off in the meantime: the file goes when it is turned on again.
            if cx.global::<ClipboardHistory>().enabled {
                log::info!("copied image: {} x {}", image.width, image.height);
                add(Clip::image(image, copied_at), cx);
            }
        }),
        Err(err) => log::info!("copied image not kept: {err:#}"),
    })
    .detach();
}

fn save(cx: &mut App) {
    let snapshot = cx.global_mut::<ClipboardHistory>().history.snapshot();
    cx.background_spawn(async move {
        if let Err(err) = snapshot.save() {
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

pub fn remove(id: &str, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() && cx.global_mut::<ClipboardHistory>().history.remove(id)
    {
        save(cx);
    }
}

pub fn set_pinned(id: &str, pinned: bool, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>()
        && cx
            .global_mut::<ClipboardHistory>()
            .history
            .set_pinned(id, pinned)
    {
        log::info!("clip {}", if pinned { "pinned" } else { "unpinned" });
        save(cx);
    }
}

pub fn clear(cx: &mut App) {
    if !cx.has_global::<ClipboardHistory>() {
        return;
    }
    crate::devices::clear(cx);
    let state = cx.global_mut::<ClipboardHistory>();
    if !state.enabled {
        // Turned off it isn't loaded, but its file is still there.
        state.history = History::load(History::default_path());
    }
    state.history.clear();
    log::info!("clipboard history cleared");
    save(cx);
    let state = cx.global_mut::<ClipboardHistory>();
    if !state.enabled {
        state.history = History::default();
    }
}
