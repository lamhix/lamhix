use std::sync::Mutex;

use gpui::{App, AppContext as _, Global};
use lamhix_core::clipboard::{self, Clip};
use lamhix_core::now_secs;
use lamhix_core::placement::{Order, Placement, Rect};
use lamhix_core::preferences::{self as prefs, Document};
use lamhix_core::undo::{self, Change, Changes, Kind};

use crate::selection::{self, Selected};
use crate::{native, plugin_host};

#[derive(Default)]
struct Last(Changes);
impl Global for Last {}

static MOVED: Mutex<Vec<(String, Kind)>> = Mutex::new(Vec::new());

pub fn list(cx: &App) -> &[Change] {
    cx.try_global::<Last>().map_or(&[], |last| last.0.list())
}

pub fn add(title: String, kind: Kind, cx: &mut App) {
    gather(cx);
    push(title, kind, cx);
}

fn push(title: String, kind: Kind, cx: &mut App) {
    let gone = cx.default_global::<Last>().0.push(title, kind, now_secs());
    let_go(gone, cx);
}

pub fn gather(cx: &mut App) {
    let moved = std::mem::take(&mut *MOVED.lock().unwrap_or_else(|err| err.into_inner()));
    for (title, kind) in moved {
        push(title, kind, cx);
    }
    if !list(cx).is_empty() {
        let gone = cx.default_global::<Last>().0.let_go(now_secs());
        let_go(gone, cx);
    }
}

fn let_go(gone: Vec<Change>, cx: &mut App) {
    if gone.is_empty() {
        return;
    }
    let mut kept: Vec<String> = list(cx)
        .iter()
        .flat_map(|change| change.images())
        .map(|image| image.name.clone())
        .collect();
    let histories = crate::clipboard_watch::clips(cx)
        .iter()
        .chain(crate::devices::all_clips(cx));
    kept.extend(
        histories
            .filter_map(|clip| clip.image.as_ref())
            .map(|image| image.name.clone()),
    );
    cx.background_spawn(async move {
        clipboard::delete_images(gone.iter().flat_map(|change| change.images()), &kept);
        for change in &gone {
            if let Kind::Chat(chat, _) = &change.kind {
                crate::ai::attach::forget(&chat.turns);
            }
        }
    })
    .detach();
}

pub fn forget(cx: &mut App) {
    let gone = cx.default_global::<Last>().0.clear();
    log::info!("{} changes can't be taken back any more", gone.len());
    let_go(gone, cx);
}

pub fn deleted(clips: Vec<Clip>, cx: &mut App) {
    if !clips.is_empty() {
        add(undo::deleted(&clips), Kind::Clips(clips), cx);
    }
}

pub fn replaced(before: String, after: String, cx: &mut App) {
    if !before.trim().is_empty() && before != after {
        let title = format!("Replaced a text with “{}”", undo::short(&after));
        add(title, Kind::Text { before, after }, cx);
    }
}

pub fn moved(id: u64, at: Rect, maximized: bool, by: Placement) {
    let title = format!(
        "Moved a window: {}",
        lamhix_core::placement::title(by).to_lowercase()
    );
    let kind = Kind::Window { id, at, maximized };
    let mut moved = MOVED.lock().unwrap_or_else(|err| err.into_inner());
    moved.push((title, kind));
}

pub fn settings_changed(before: &Document, after: &Document, cx: &mut App) {
    let differences = prefs::differences(before, after);
    if !differences.is_empty() {
        let title = undo::settings_title(&differences, |id| crate::launcher::item_title(id, cx));
        add(title, Kind::Settings(differences), cx);
    }
}

pub fn is_elsewhere(id: Option<u64>, cx: &App) -> bool {
    let change = match id {
        Some(id) => list(cx).iter().find(|change| change.id == id),
        None => list(cx).first(),
    };
    change.is_some_and(is_in_an_app)
}

fn is_in_an_app(change: &Change) -> bool {
    matches!(change.kind, Kind::Text { .. } | Kind::Window { .. })
}

pub fn run_here(since: u64, cx: &mut App) -> Option<String> {
    let id = last_here(since, cx)?.id;
    run(Some(id), cx)
}

pub fn is_here(since: u64, cx: &App) -> bool {
    last_here(since, cx).is_some()
}

pub fn last_here(since: u64, cx: &App) -> Option<&Change> {
    let last = list(cx).iter().find(|change| !is_in_an_app(change))?;
    (last.at >= since).then_some(last)
}

pub fn run(id: Option<u64>, cx: &mut App) -> Option<String> {
    gather(cx);
    let change = cx.default_global::<Last>().0.take(id)?;
    let title = change.title.clone();
    let result = match change.kind.clone() {
        Kind::Clips(clips) => {
            for clip in clips {
                if clipboard::is_from_device(clip.id()) {
                    crate::devices::put_back(clip, cx);
                } else {
                    crate::clipboard_watch::put_back(clip, cx);
                }
            }
            Ok(())
        }
        Kind::Chat(chat, place) => {
            crate::chat::put_back(*chat, place, cx);
            Ok(())
        }
        Kind::Text { before, after } => {
            put_text_back(before, after, cx);
            Ok(())
        }
        Kind::Window { id, at, maximized } => {
            crate::move_windows::run(Order {
                window: Some(id),
                back: Some((at, maximized)),
                ..Order::new(Placement::Restore)
            });
            Ok(())
        }
        Kind::Settings(differences) => {
            crate::config::change_quietly(cx, |doc| prefs::take_back(doc, &differences))
        }
        Kind::Ranking(id, usage) => {
            crate::catalog::get(cx).update(cx, |catalog, _| {
                catalog.change_frecency(|frecency| frecency.remember(&id, usage))
            });
            Ok(())
        }
        Kind::Extension(id) => plugin_host::install(&id, cx),
        Kind::Timer(timer) => {
            crate::timers::go_on(timer, cx);
            Ok(())
        }
    };
    if let Err(err) = result {
        log::error!("could not take back {title:?}: {err:#}");
        native::notify("Could not undo it".into(), format!("{title}. {err:#}"));
        cx.default_global::<Last>().0.put_back(change);
        return None;
    }
    log::info!("undone: {title}");
    Some(title)
}

fn put_text_back(before: String, after: String, cx: &mut App) {
    if !selection::begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        selection::pause(cx, 120).await;
        let selected = match selection::read(cx).await {
            Some(Selected::Text(text)) => text,
            _ => String::new(),
        };
        let lines = |text: &str| text.trim().replace("\r\n", "\n");
        if lines(&selected) == lines(&after) {
            selection::replace(before, cx).await;
        } else {
            cx.update(|cx| native::copy_text(before, cx));
            native::notify(
                "The text as it was is copied".into(),
                "Paste it where you want it. Select the new text before you undo, and it is \
                 replaced for you."
                    .into(),
            );
        }
        cx.update(selection::end);
    })
    .detach();
}
