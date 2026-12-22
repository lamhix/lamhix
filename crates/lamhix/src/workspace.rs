//! Opening a workspace: starts what isn't open and keeps an eye on the windows until each
//! is in its place. Which window goes where is decided in `lamhix_core::workspaces`.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::{App, Global, Task};
use lamhix_core::workspaces::{self, Opening, Seen, Spot, Start};

/// How often the windows are looked at while some are on their way.
const LOOK: Duration = Duration::from_millis(200);
/// Slow apps take a while; after this, what isn't there is reported.
const GIVE_UP: Duration = Duration::from_secs(40);
/// A window that just opened is watched this long: many apps move theirs to where it was
/// last, after showing it.
const WATCH: Duration = Duration::from_millis(2500);
/// How often a window is moved. One that can't be the size asked for would never settle.
const MOVES: usize = 6;
/// Later than this, you are doing something else: the windows aren't brought to the front.
const TO_FRONT: Duration = Duration::from_secs(12);

/// The workspace being opened; another one takes over from it.
struct Running(#[allow(dead_code, reason = "dropping it stops it")] Task<()>);
impl Global for Running {}

fn seen(cx: &App) -> Vec<Seen> {
    let apps = crate::catalog::get(cx).read(cx).apps.clone();
    crate::native::seen_windows(&apps, crate::projects::get(cx))
}

/// The windows open now, as a workspace.
pub fn capture(cx: &App) -> Vec<Spot> {
    let started = Instant::now();
    let spots = workspaces::capture(&seen(cx), &crate::native::displays());
    log::info!(
        "{} windows in {:?}: {}",
        spots.len(),
        started.elapsed(),
        workspaces::summary(&spots)
    );
    spots
}

/// What happened to a window so far.
struct Watched {
    since: Instant,
    moves: usize,
    /// It was open before, so nothing else is moving it.
    old: bool,
}

struct Job {
    opening: Opening,
    name: String,
    began: Instant,
    watched: HashMap<u64, Watched>,
    gone: Vec<String>,
    looked: bool,
}

impl Job {
    /// One look: start what is missing, move what is out of place. True once all is done.
    fn step(&mut self, cx: &App) -> bool {
        let now = Instant::now();
        let seen = seen(cx);
        let first = !std::mem::replace(&mut self.looked, true);
        for ix in self.opening.step(&seen, now - self.began) {
            self.start(ix, cx);
        }
        let mut done = true;
        for (ix, window) in self.opening.windows.iter().enumerate() {
            let Some(id) = *window else {
                done &= self.gone.contains(&self.opening.spots[ix].app);
                continue;
            };
            let watched = self.watched.entry(id).or_insert(Watched {
                since: now,
                moves: 0,
                old: first,
            });
            let waiting = !watched.old && now - watched.since < WATCH;
            if watched.moves < MOVES {
                let settled = crate::native::settle_window(id, &self.opening.goal(ix));
                if !settled {
                    watched.moves += 1;
                }
                done &= settled && !waiting;
            } else {
                done &= !waiting;
            }
        }
        done
    }

    fn start(&mut self, ix: usize, cx: &App) {
        let apps = crate::catalog::get(cx).read(cx).apps.clone();
        let spot = &self.opening.spots[ix];
        let started = match workspaces::start(spot, &apps) {
            Start::App(app) => lamhix_core::launch(app),
            Start::On(app, folder) => lamhix_core::launch_on(app, &folder),
            Start::Target(target) => lamhix_core::open_target(&target),
            Start::Gone => Err(anyhow::anyhow!("it isn't on this computer")),
        };
        match started {
            Ok(()) => log::info!("workspace {}: started {}", self.name, spot.app),
            Err(err) => {
                log::warn!("workspace {}: {}: {err:#}", self.name, spot.app);
                self.gone.push(spot.app.clone());
            }
        }
    }

    fn complete(&self) -> bool {
        self.opening.windows.iter().all(Option::is_some)
    }

    /// The windows in the order they were saved in, the front-most one last.
    fn to_front(&self) {
        let ids: Vec<u64> = self
            .opening
            .windows
            .iter()
            .rev()
            .flatten()
            .copied()
            .collect();
        crate::native::raise_windows(&ids);
    }

    fn finish(&self) {
        log::info!(
            "workspace {} is open after {:?}, {} of {} windows",
            self.name,
            self.began.elapsed(),
            self.opening.windows.iter().flatten().count(),
            self.opening.windows.len(),
        );
        let missing = self.opening.missing();
        if !missing.is_empty() {
            let apps: Vec<&str> = missing.iter().map(|spot| spot.app.as_str()).collect();
            crate::native::notify(
                format!("Not everything in “{}” opened", self.name),
                format!("Without: {}", apps.join(", ")),
            );
        }
    }
}

/// Bring a workspace back.
pub fn open(name: &str, cx: &mut App) -> anyhow::Result<()> {
    let spots = crate::config::get(cx)
        .workspaces
        .get(name)
        .cloned()
        .ok_or_else(|| anyhow::anyhow!("there is no workspace called {name}"))?;
    if !crate::native::accessibility_allowed() {
        crate::native::notify(
            "Lamhix can't move windows yet".into(),
            "Allow Lamhix in System Settings > Privacy & Security > Accessibility.".into(),
        );
        anyhow::bail!("Accessibility is not allowed for Lamhix");
    }
    let opening = Opening::new(spots, &crate::native::displays())
        .ok_or_else(|| anyhow::anyhow!("the workspace {name} is empty"))?;
    let mut job = Job {
        opening,
        name: name.to_string(),
        began: Instant::now(),
        watched: HashMap::new(),
        gone: Vec::new(),
        looked: false,
    };
    let task = cx.spawn(async move |cx| {
        let mut done = cx.update(|cx| job.step(cx));
        job.to_front();
        let mut complete = job.complete();
        while !done && job.began.elapsed() < GIVE_UP {
            cx.background_executor().timer(LOOK).await;
            done = cx.update(|cx| {
                let done = job.step(cx);
                // Once more when the last window is there, as each came up over the others;
                // not over Lamhix, if you opened it again meanwhile.
                if job.complete() && !complete {
                    complete = true;
                    if job.began.elapsed() < TO_FRONT && !crate::launcher::is_visible(cx) {
                        job.to_front();
                    }
                }
                done
            });
        }
        job.finish();
    });
    cx.set_global(Running(task));
    Ok(())
}
