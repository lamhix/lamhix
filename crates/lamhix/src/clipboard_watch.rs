//! Keeps clipboard history: checks the clipboard twice a second and records new text,
//! images and files (stored and searched by `lamhix_core::clipboard`).
//!
//! Copies also go to the paired computers (`devices`), with or without a history.
//!
//! Copies that apps mark as private (password managers) are skipped.

use std::time::Duration;

use gpui::{App, AppContext as _, ClipboardEntry, Global, ImageFormat};
use lamhix_core::clipboard::{Clip, History, images_dir};
use lamhix_core::now_secs;

use crate::native;

const POLL: Duration = Duration::from_millis(500);
/// How often a new copy with nothing in it is looked at again.
const LOOKS: u8 = 6;

struct ClipboardHistory {
    history: History,
    enabled: bool,
    last_token: Option<u32>,
    last_text: Option<String>,
    /// How often in a row a new copy had nothing in it.
    empty: u8,
    /// Lamhix itself is using the clipboard (see `fix_layout`).
    paused: bool,
    /// Whether copies were looked at last time, for the history or to share them.
    watching: bool,
    /// The id of what Lamhix put on the clipboard itself, which isn't a copy like others.
    own: Option<(String, Own)>,
    /// The id of what was shared last: reading it again is no new copy.
    shared: Option<String>,
}
impl Global for ClipboardHistory {}

/// What to do with something that Lamhix puts on the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    /// From another computer's list: it stays there and doesn't go back.
    FromDevice,
    /// A password it made: not for other computers.
    Secret,
}

/// What is about to be put on the clipboard is not a copy like others.
pub fn is_own(clip: &Clip, own: Own, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() {
        cx.global_mut::<ClipboardHistory>().own = Some((clip.id().to_string(), own));
    }
}

/// On unless it is turned off in the settings.
pub const DEFAULT_ENABLED: bool = true;

pub fn init(enabled: bool, cx: &mut App) {
    cx.set_global(ClipboardHistory {
        history: History::default(),
        enabled: false,
        last_token: None,
        last_text: None,
        empty: 0,
        paused: false,
        watching: false,
        own: None,
        shared: None,
    });
    set_enabled(enabled, cx);
    if !enabled {
        // Images that were deleted while it was off, too.
        cx.background_spawn(async {
            if let Some(dir) = images_dir() {
                let mut history = History::load(History::default_path());
                history.snapshot().delete_strays(&dir);
            }
        })
        .detach();
    }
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

/// Record again, as something else was copied since the clipboard was at `token`.
pub fn resume_after(token: Option<u32>, cx: &mut App) {
    if cx.has_global::<ClipboardHistory>() {
        let state = cx.global_mut::<ClipboardHistory>();
        state.last_token = token;
        state.paused = false;
    }
}

fn poll(cx: &mut App) {
    let sharing = crate::devices::sharing(cx);
    let state = cx.global_mut::<ClipboardHistory>();
    if state.paused {
        return;
    }
    if !state.enabled && !sharing {
        state.watching = false;
        return;
    }
    let token = native::clipboard_token();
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
        native::read_copied(cx)
    };
    // Something else was copied while looking: what was found is about the copy before.
    if token.is_some() && token != native::clipboard_token() {
        return;
    }
    let state = cx.global_mut::<ClipboardHistory>();
    // macOS counts a copy when the app empties the clipboard, before it puts anything there.
    if token.is_some() && !private && item.is_none() && state.empty < LOOKS {
        state.empty += 1;
        return;
    }
    state.empty = 0;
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
                let clip = Clip::files(files.collect(), now_secs());
                if let Some(send) = is_recorded(&clip, share, cx) {
                    if send {
                        crate::devices::share_files(paths.paths().to_vec(), cx);
                    }
                    add(clip, cx);
                }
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
        (None, Some(image)) => add_image(image, share, cx),
        (None, None) => {}
    }
}

/// Whether a copy is one for the history, and if so whether to send it to the other
/// computers too, where it may be shared.
fn is_recorded(clip: &Clip, share: bool, cx: &mut App) -> Option<bool> {
    let state = cx.global_mut::<ClipboardHistory>();
    match &state.own {
        Some((own, Own::FromDevice)) if own == clip.id() => return None,
        Some((own, Own::Secret)) if own == clip.id() => return Some(false),
        _ => state.own = None,
    }
    let send = share && state.shared.as_deref() != Some(clip.id());
    if send {
        state.shared = Some(clip.id().to_string());
    }
    Some(send)
}

fn add_text(text: String, share: bool, cx: &mut App) {
    if text.trim().is_empty() {
        return;
    }
    let clip = Clip::text(text, now_secs());
    if let Some(send) = is_recorded(&clip, share, cx) {
        if send {
            crate::devices::share(&clip.text, cx);
        }
        add(clip, cx);
    }
}

fn add(clip: Clip, cx: &mut App) {
    if !cx.global::<ClipboardHistory>().enabled {
        return;
    }
    if cx.global_mut::<ClipboardHistory>().history.push(clip) {
        save(cx);
    }
}

fn add_image(image: gpui::Image, share: bool, cx: &mut App) {
    let copied_at = now_secs();
    let dir = images_dir().filter(|_| cx.global::<ClipboardHistory>().enabled);
    if dir.is_none() && !share {
        return;
    }
    let prepared = cx.background_spawn(async move {
        let prepared = crate::clip_images::prepare(image.bytes())?;
        if let Some(dir) = dir {
            prepared.store(&dir)?;
        }
        anyhow::Ok(prepared)
    });
    cx.spawn(async move |cx| match prepared.await {
        Ok(prepared) => cx.update(|cx| {
            let image = &prepared.image;
            log::info!("copied image: {} x {}", image.width, image.height);
            let clip = Clip::image(image.clone(), copied_at);
            let Some(send) = is_recorded(&clip, share, cx) else {
                return;
            };
            if send {
                crate::devices::share_image(prepared.into_png(), cx);
            }
            // Turned off in the meantime: the file goes when it is turned on again.
            add(clip, cx);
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
    if !cx.has_global::<ClipboardHistory>() {
        return;
    }
    let removed = cx.global_mut::<ClipboardHistory>().history.remove(id);
    if let Some(clip) = removed {
        save(cx);
        crate::undo::deleted(vec![clip], cx);
    }
}

/// Put back what was removed.
pub fn put_back(clip: Clip, cx: &mut App) {
    change_file(cx, |history| history.put_back(clip));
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
    let mut cleared = crate::devices::clear(cx);
    change_file(cx, |history| cleared.extend(history.clear()));
    log::info!("clipboard history cleared");
    crate::undo::deleted(cleared, cx);
}

/// Change the history and save it, also while it is off.
fn change_file(cx: &mut App, change: impl FnOnce(&mut History)) {
    if !cx.has_global::<ClipboardHistory>() {
        return;
    }
    let state = cx.global_mut::<ClipboardHistory>();
    if !state.enabled {
        // Turned off it isn't loaded, but its file is still there.
        state.history = History::load(History::default_path());
    }
    change(&mut state.history);
    save(cx);
    let state = cx.global_mut::<ClipboardHistory>();
    if !state.enabled {
        state.history = History::default();
    }
}

#[cfg(test)]
mod tests {
    use lamhix_core::preferences::{FIELDS, Kind};

    #[test]
    fn the_settings_show_it_as_on_like_it_is() {
        let field = FIELDS.iter().find(|field| field.key == "clipboard_history");
        assert!(matches!(
            field.map(|field| &field.kind),
            Some(Kind::Toggle { default }) if *default == super::DEFAULT_ENABLED
        ));
    }
}
