//! What the action panel does to a running or installed app: quit it, restart it, end it,
//! run it as administrator, uninstall it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _};
use lamhix_core::AppEntry;
use lamhix_core::actions::AppState;
use lamhix_core::uninstall::Uninstall;

use crate::catalog::{self, Catalog};
use crate::native;

const LOOK: Duration = Duration::from_millis(200);
/// An app whose windows are closed gets this long to finish by itself.
const FINISH: Duration = Duration::from_secs(4);
/// One that still has a window after this is asking you something, and is left alone.
const GIVE_UP: Duration = Duration::from_secs(30);

/// An uninstaller is watched this long, to take the app off the list when it is gone.
const UNINSTALL: Duration = Duration::from_secs(10 * 60);
const UNINSTALL_LOOK: Duration = Duration::from_secs(3);

/// What the panel can offer for an app now.
pub fn state(app: &AppEntry) -> AppState {
    let started = Instant::now();
    let state = AppState {
        running: !native::app_processes(app).is_empty(),
        admin: native::can_run_as_admin(app),
        uninstall: native::uninstaller(app),
    };
    log::debug!("{} in {:?}: {state:?}", app.name, started.elapsed());
    state
}

/// Look for apps again.
fn rescan(cx: &mut App) {
    catalog::get(cx).update(cx, |_, cx| Catalog::rescan(cx));
}

/// What to do once an app has quit.
#[derive(Clone, PartialEq)]
pub enum Then {
    Nothing,
    Launch,
    /// Move this to the Trash.
    Trash(String),
}

/// Say that something didn't work: nobody sees the log.
pub fn failed(what: String, err: &anyhow::Error) {
    log::error!("{what}: {err:#}");
    native::notify(what, format!("{err:#}"));
}

/// Close an app's windows, and end what it keeps in the background once they are gone. An
/// app that asks about unsaved work stays open until you answer.
pub fn quit(app: AppEntry, then: Then, cx: &mut App) {
    let pids = native::app_processes(&app);
    let began = Instant::now();
    let had_windows = native::app_has_windows(&app, &pids);
    log::info!("quitting {} ({} processes)", app.name, pids.len());
    native::ask_to_close(&app, &pids);
    cx.spawn(async move |cx| {
        let mut closed: Option<Instant> = None;
        loop {
            let left: Vec<u32> = native::app_processes(&app)
                .into_iter()
                .filter(|pid| pids.contains(pid))
                .collect();
            if left.is_empty() {
                break;
            }
            if native::app_has_windows(&app, &left) {
                closed = None;
            } else if closed.get_or_insert_with(Instant::now).elapsed() >= FINISH || !had_windows {
                if let Err(err) = native::end_processes(&left) {
                    failed(format!("Could not quit {}", app.name), &err);
                    return;
                }
                log::info!("ended {} left of {}", left.len(), app.name);
                closed = Some(Instant::now());
            }
            if began.elapsed() > GIVE_UP {
                log::info!("{} is still open", app.name);
                return;
            }
            cx.background_executor().timer(LOOK).await;
        }
        log::info!("{} quit after {:?}", app.name, began.elapsed());
        let result = match &then {
            Then::Nothing => Ok(()),
            Then::Launch => lamhix_core::launch(&app),
            Then::Trash(path) => native::move_to_trash(path),
        };
        if matches!(then, Then::Trash(_)) && result.is_ok() {
            cx.update(rescan);
        }
        if let Err(err) = result {
            let what = if then == Then::Launch {
                "open"
            } else {
                "remove"
            };
            failed(format!("Could not {what} {}", app.name), &err);
        }
    })
    .detach();
}

/// End an app at once.
pub fn force_quit(app: &AppEntry) {
    let pids = native::app_processes(app);
    match native::end_processes(&pids) {
        Ok(()) => log::info!("ended {} ({pids:?})", app.name),
        Err(err) => failed(format!("Could not end {}", app.name), &err),
    }
}

/// Start an app as administrator, on its own thread: the system asks you first.
pub fn run_as_admin(app: AppEntry) {
    std::thread::spawn(move || {
        if let Err(err) = native::run_as_admin(&app) {
            failed(format!("Could not run {} as administrator", app.name), &err);
        }
    });
}

pub fn uninstall(app: AppEntry, how: Uninstall, cx: &mut App) {
    match how {
        Uninstall::Program {
            name,
            file,
            arguments,
        } => {
            log::info!("uninstalling {name}: {file} {arguments}");
            let called = name.clone();
            std::thread::spawn(move || {
                if let Err(err) = native::start_uninstaller(&file, &arguments) {
                    failed(format!("Could not uninstall {called}"), &err);
                }
            });
            // It asks and takes as long as it takes; the app leaves the list when it is gone.
            let Some(program) = app.program.map(PathBuf::from) else {
                return;
            };
            cx.spawn(async move |cx| {
                let began = Instant::now();
                while began.elapsed() < UNINSTALL {
                    cx.background_executor().timer(UNINSTALL_LOOK).await;
                    if !program.exists() {
                        log::info!("{name} is uninstalled");
                        cx.update(rescan);
                        return;
                    }
                }
            })
            .detach();
        }
        Uninstall::Package { full_name } => {
            log::info!("removing {full_name}");
            cx.spawn(async move |cx| {
                let removed = cx
                    .background_spawn(async move { native::remove_package(&full_name) })
                    .await;
                match removed {
                    Ok(()) => {
                        let text = format!("{} is off this computer.", app.name);
                        native::notify("Uninstalled".into(), text);
                        cx.update(rescan);
                    }
                    Err(err) => failed(format!("Could not uninstall {}", app.name), &err),
                }
            })
            .detach();
        }
        Uninstall::Trash { path } => quit(app, Then::Trash(path), cx),
    }
}
