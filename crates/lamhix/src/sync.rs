//! Keeping the paired computers that have it on set up alike (see `lamhix_core::sync`,
//! which decides). This looks when something may have changed, passes the notes on and makes
//! the changes that come of them, one after the other.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext as _, AsyncApp, Global};
use lamhix_core::sync::{self, Note, Sync, Turn};
use lamhix_core::transfer::Computer;

use crate::{catalog, config, devices};

enum Job {
    /// Something may have changed here.
    Look,
    /// This computer is connected now.
    Met(String),
    Note {
        device: String,
        text: String,
    },
}

struct Jobs {
    send: async_channel::Sender<Job>,
    /// A look is due already.
    looking: bool,
    connected: HashSet<String>,
}
impl Global for Jobs {}

pub fn init(cx: &mut App) {
    let Some(file) = lamhix_core::data_dir().map(|dir| dir.join("sync.json")) else {
        return;
    };
    let (send, jobs) = async_channel::unbounded();
    cx.set_global(Jobs {
        send,
        looking: false,
        connected: HashSet::new(),
    });
    cx.spawn(async move |cx| {
        let mut state = Sync::load(&file);
        while let Ok(job) = jobs.recv().await {
            state = match work(state, job, &file, cx).await {
                Ok(state) => state,
                Err(err) => {
                    log::warn!("the other computers aren't kept alike: {err:#}");
                    Sync::load(&file)
                }
            };
        }
    })
    .detach();
    look(cx);
    meet(cx);
}

fn add(job: Job, cx: &App) {
    if let Some(jobs) = cx.try_global::<Jobs>() {
        let _ = jobs.send.try_send(job);
    }
}

/// See whether something changed here that the other computers should have.
pub fn look(cx: &mut App) {
    if cx.has_global::<Jobs>() && !std::mem::replace(&mut cx.global_mut::<Jobs>().looking, true) {
        add(Job::Look, cx);
    }
}

/// A computer came or went: tell a new one what there is here.
pub fn meet(cx: &mut App) {
    if !cx.has_global::<Jobs>() {
        return;
    }
    let now: HashSet<String> = connected(cx).into_iter().collect();
    let before = std::mem::replace(&mut cx.global_mut::<Jobs>().connected, now.clone());
    for device in now.difference(&before) {
        add(Job::Met(device.clone()), cx);
    }
}

pub fn heard(device: String, text: String, cx: &App) {
    add(Job::Note { device, text }, cx);
}

fn connected(cx: &App) -> Vec<String> {
    let paired = devices::paired(cx).into_iter();
    paired.filter(|d| d.connected).map(|d| d.id).collect()
}

async fn work(mut state: Sync, job: Job, file: &Path, cx: &mut AsyncApp) -> anyhow::Result<Sync> {
    let here = cx.update(|cx| {
        if matches!(job, Job::Look) {
            cx.global_mut::<Jobs>().looking = false;
        }
        let parts = config::get(cx).keep_alike.clone();
        let settings = config::path(cx).filter(|_| !parts.is_empty())?;
        let catalog = catalog::get(cx);
        let catalog = catalog.read(cx);
        let pinned = catalog.frecency.pinned().to_vec();
        Some((settings, parts, catalog.apps.clone(), pinned))
    });
    let Some((settings, parts, apps, pinned)) = here else {
        if state.is_on() {
            state.stop();
            state.save(file)?;
        }
        return Ok(state);
    };
    let (met, from, note) = match job {
        Job::Look => (None, None, None),
        Job::Met(device) => (Some(device), None, None),
        Job::Note { device, text } => (None, Some(device), Some(text)),
    };
    let (state, turn) = cx
        .background_spawn({
            let (settings, apps) = (settings.clone(), apps.clone());
            async move {
                let note: Option<Note> = note.map(|text| Note::read(&text)).transpose()?;
                let computer = Computer {
                    settings: &settings,
                    home: dirs::home_dir(),
                    apps: &apps,
                };
                let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as u64;
                let turn = state.turn(note, &parts, &computer, &pinned, now)?;
                anyhow::Ok((state, turn))
            }
        })
        .await?;
    cx.update(|cx| apply(&turn, settings, &apps, cx))?;
    state.save(file)?;

    let mut notes: Vec<(String, Note)> = Vec::new();
    if let Some(from) = from {
        notes.extend(turn.answers.into_iter().map(|note| (from.clone(), note)));
    }
    if turn.tell {
        let all = cx.update(|cx| connected(cx));
        notes.extend(
            all.into_iter()
                .map(|device| (device, state.all(turn.joined))),
        );
    }
    if let Some(met) = met {
        notes.push((met, state.all(true)));
    }
    for (device, note) in notes {
        let text = note.write()?;
        cx.update(|cx| devices::send_note(&device, &text, cx));
    }
    Ok(state)
}

/// Make the changes other computers brought.
fn apply(
    turn: &Turn,
    settings: PathBuf,
    apps: &[lamhix_core::AppEntry],
    cx: &mut App,
) -> anyhow::Result<()> {
    if !turn.settings.is_empty() {
        sync::back_up_settings(&settings)?;
        let computer = Computer {
            settings: &settings,
            home: dirs::home_dir(),
            apps,
        };
        config::change_quietly(cx, |doc| sync::put(doc, &turn.settings, &computer))?;
    }
    if let Some(pinned) = &turn.pinned {
        catalog::get(cx).update(cx, |catalog, _| {
            catalog.change_frecency(|frecency| frecency.set_pinned(pinned.clone()))
        });
    }
    if !turn.files.is_empty() {
        crate::script_runner::reload_if_changed(cx);
        crate::plugin_host::reload_if_changed(cx);
    }
    let settings = turn.settings.iter().map(|(name, _)| name);
    let pins = turn.pinned.iter().map(|_| "pins");
    let names: Vec<&str> = settings
        .chain(&turn.files)
        .map(String::as_str)
        .chain(pins)
        .collect();
    if !names.is_empty() {
        log::info!("from another computer: {}", names.join(", "));
    }
    Ok(())
}
