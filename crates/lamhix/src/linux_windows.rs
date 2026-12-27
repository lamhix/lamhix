//! Other apps' windows on Linux: listing, switching, closing and moving them. X11 has one
//! way for all window managers; on Wayland each desktop has its own, and those without one
//! show no windows.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use lamhix_core::AppEntry;
use lamhix_core::linux_apps::{self, PasteKeys};
use lamhix_core::open_windows::OpenWindow;
use lamhix_core::placement::{Placement, Rect, display_of, place};
use lamhix_core::projects::Project;
use lamhix_core::workspaces::{self, Display, Goal, Seen};

use crate::desktop_ipc::{Hyprland, Sway};

pub mod gnome;
mod hyprland;
mod kde;
mod sway;
mod x11;

/// How long the desktop has to answer: the UI waits for it.
pub const PATIENCE: Duration = Duration::from_millis(700);

/// A window as the desktop tells of it.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub id: u64,
    pub title: String,
    /// Its class and instance on X11, its app id on Wayland.
    pub classes: Vec<String>,
    pub pid: Option<u32>,
    pub frame: Option<Rect>,
    pub active: bool,
    pub maximized: bool,
    /// Not on the screen: minimised, or on another workspace.
    pub away: bool,
    /// Its place is up to the window manager.
    pub tiled: bool,
}

impl Found {
    fn program(&self) -> Option<String> {
        let exe = std::fs::read_link(format!("/proc/{}/exe", self.pid?)).ok()?;
        Some(exe.to_string_lossy().trim_end_matches(" (deleted)").into())
    }

    fn owner<'a>(&self, apps: &'a [AppEntry]) -> Option<&'a AppEntry> {
        let classes: Vec<&str> = self.classes.iter().map(String::as_str).collect();
        linux_apps::owner(&classes, self.program().as_deref(), apps)
    }

    /// What to call it where no app is known.
    fn name(&self) -> String {
        let class = self.classes.iter().rev().find(|class| !class.is_empty());
        class.map_or_else(
            || {
                let program = self.program().unwrap_or_default();
                program.rsplit('/').next().unwrap_or_default().to_string()
            },
            |class| class.rsplit('.').next().unwrap_or(class).to_string(),
        )
    }
}

/// What each desktop can do with windows. Numbers of windows that are gone are errors.
trait Desktop {
    /// Front-most first.
    fn windows(&mut self) -> anyhow::Result<Vec<Found>>;
    fn displays(&mut self) -> anyhow::Result<Vec<Display>>;
    fn focus(&mut self, id: u64) -> anyhow::Result<()>;
    fn close(&mut self, id: u64) -> anyhow::Result<()>;
    /// To the workspace in use, on the screen.
    fn bring(&mut self, id: u64) -> anyhow::Result<()>;
    fn put(&mut self, id: u64, frame: Rect, maximized: bool) -> anyhow::Result<()>;
    /// Back into the layout, where the window manager has one.
    fn tile(&mut self, _id: u64) -> anyhow::Result<()> {
        Ok(())
    }
    /// What to do about a window that stayed where it was.
    fn why_not(&self) -> &'static str {
        "The window didn't take the place."
    }
}

fn connect() -> anyhow::Result<Box<dyn Desktop>> {
    if !crate::native::on_wayland() {
        let x11 = x11::X11::connect()?;
        if let Some(socket) = x11.i3_socket() {
            return Ok(Box::new(sway::Tiling::new(Sway::at(socket), Some(x11))));
        }
        return Ok(Box::new(x11));
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let is = |name: &str| desktop.split(':').any(|it| it.eq_ignore_ascii_case(name));
    if std::env::var_os("SWAYSOCK").is_some() {
        Ok(Box::new(sway::Tiling::new(Sway::running()?, None)))
    } else if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        Ok(Box::new(hyprland::Windows(Hyprland::running()?)))
    } else if is("KDE") {
        Ok(Box::new(kde::Kde::connect()?))
    } else if is("GNOME") {
        Ok(Box::new(gnome::Gnome::connect()?))
    } else {
        anyhow::bail!("{desktop} doesn't let programs see windows")
    }
}

struct State {
    desktop: Box<dyn Desktop>,
    /// From the last look.
    found: Vec<Found>,
}

thread_local! {
    // The UI thread's.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Ask the desktop something. After an error it is connected to again.
fn ask<T: Default>(what: &str, f: impl FnOnce(&mut State) -> anyhow::Result<T>) -> T {
    STATE.with_borrow_mut(|state| {
        let attempt = || {
            if state.is_none() {
                *state = Some(State {
                    desktop: connect()?,
                    found: Vec::new(),
                });
            }
            f(state.as_mut().context("not connected")?)
        };
        match attempt() {
            Ok(it) => it,
            Err(err) => {
                log::warn!("could not {what}: {err:#}");
                *state = None;
                T::default()
            }
        }
    })
}

/// Windows of other apps, front-most first.
fn look() -> Vec<Found> {
    let ours = std::process::id();
    ask("list the windows", |state| {
        let mut found = state.desktop.windows()?;
        found.retain(|window| window.pid != Some(ours));
        // The one in use first, wherever it is in the list.
        found.sort_by_key(|window| !window.active);
        state.found = found.clone();
        Ok(found)
    })
}

pub fn list(apps: &[AppEntry]) -> Vec<OpenWindow> {
    look()
        .into_iter()
        .map(|window| {
            let owner = window.owner(apps).map(|app| app.name.clone());
            let app = owner.unwrap_or_else(|| window.name());
            OpenWindow {
                id: window.id,
                title: if window.title.trim().is_empty() {
                    app.clone()
                } else {
                    window.title
                },
                app,
            }
        })
        .collect()
}

pub fn seen(apps: &[AppEntry], projects: &[Project]) -> Vec<Seen> {
    look()
        .into_iter()
        .filter_map(|window| {
            let owner = window.owner(apps);
            let program = window.program();
            if owner.is_none() && program.is_none() {
                return None;
            }
            let app = owner.map_or_else(|| window.name(), |app| app.name.clone());
            let folder = workspaces::project_in(&app, &window.title, projects);
            Some(Seen {
                id: window.id,
                program: if owner.is_none() { program } else { None },
                app,
                folder: folder.map(|project| project.path.clone()),
                title: window.title,
                frame: window.frame?,
                maximized: window.maximized,
                minimized: window.away,
                tiled: window.tiled,
            })
        })
        .collect()
}

pub fn displays() -> Vec<Display> {
    let mut displays = ask("list the displays", |state| state.desktop.displays());
    displays.sort_by_key(|display| (display.whole.x, display.whole.y));
    displays
}

pub fn focus(id: u64) {
    ask("switch to the window", |state| state.desktop.focus(id));
}

pub fn close(id: u64) {
    ask("close the window", |state| state.desktop.close(id));
}

fn near(a: Rect, b: Rect) -> bool {
    let near = |a: i32, b: i32| (a - b).abs() <= 2;
    near(a.x, b.x) && near(a.y, b.y) && near(a.width, b.width) && near(a.height, b.height)
}

/// Bring a window one step nearer to its place; true once it is there. Goes by the last
/// look at the windows.
pub fn settle(id: u64, goal: &Goal) -> bool {
    ask("move the window", |state| {
        let Some(window) = state.found.iter().find(|window| window.id == id) else {
            return Ok(false);
        };
        if window.away {
            state.desktop.bring(id)?;
            return Ok(false);
        }
        let there = if goal.tiled {
            window.tiled
        } else if goal.maximized {
            window.maximized || window.frame.is_some_and(|frame| near(frame, goal.frame))
        } else {
            !window.maximized && window.frame.is_some_and(|frame| near(frame, goal.frame))
        };
        if there {
            return Ok(true);
        }
        if goal.tiled {
            state.desktop.tile(id)?;
        } else {
            state.desktop.put(id, goal.frame, goal.maximized)?;
        }
        Ok(false)
    })
}

/// Put windows above all others, the last one front-most and in use.
pub fn raise(ids: &[u64]) {
    ask("bring the windows to the front", |state| {
        for id in ids {
            state.desktop.focus(*id)?;
        }
        Ok(())
    });
}

/// Move the window that was in front before Lamhix showed. It gets the keyboard back when
/// Lamhix is gone, which takes a moment.
pub fn place_previous(placement: Placement) {
    std::thread::spawn(move || {
        if let Err(err) = place_front(placement) {
            log::warn!("could not move the window: {err:#}");
            crate::native::notify("The window stayed where it is".into(), format!("{err:#}"));
        }
    });
}

/// The keys that paste in the window in front. It may have the keyboard back only in a
/// moment; where the desktop doesn't tell, they are the usual ones.
pub fn paste_keys() -> PasteKeys {
    let ours = std::process::id();
    let look = || -> anyhow::Result<PasteKeys> {
        let mut desktop = connect()?;
        for _ in 0..5 {
            let front = desktop.windows()?.into_iter().find(|window| window.active);
            if let Some(window) = front.filter(|window| window.pid != Some(ours)) {
                let classes: Vec<&str> = window.classes.iter().map(String::as_str).collect();
                let program = window.program();
                return Ok(linux_apps::paste_keys(&classes, program.as_deref()));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        anyhow::bail!("no window is in front")
    };
    look().unwrap_or_else(|err| {
        log::debug!("pasting with Ctrl+V: {err:#}");
        PasteKeys::CtrlV
    })
}

fn place_front(placement: Placement) -> anyhow::Result<()> {
    let ours = std::process::id();
    let mut desktop = connect()?;
    let began = Instant::now();
    let window = loop {
        let windows = desktop.windows()?;
        let front = windows.into_iter().find(|window| window.active);
        match front.filter(|window| window.pid != Some(ours)) {
            Some(window) => break window,
            None if began.elapsed() > Duration::from_secs(1) => {
                anyhow::bail!("No window is in front.")
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    };
    let current = window
        .frame
        .context("The window doesn't say where it is.")?;
    let mut displays = desktop.displays()?;
    displays.sort_by_key(|display| (display.whole.x, display.whole.y));
    let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
    let mut display = display_of(current, &whole).context("There is no display.")?;
    if placement == Placement::NextDisplay {
        anyhow::ensure!(displays.len() > 1, "There is only one display.");
        display = (display + 1) % displays.len();
    }
    let to = place(placement, displays[display].work, current);
    desktop.put(window.id, to, placement == Placement::Maximize)?;
    let mut now = current;
    for look in 0..12 {
        std::thread::sleep(Duration::from_millis(50));
        if look == 5 {
            // Its frame has other sides once it is no longer maximized.
            desktop.put(window.id, to, placement == Placement::Maximize)?;
        }
        let windows = desktop.windows()?;
        let same = windows.into_iter().find(|it| it.id == window.id);
        now = same.and_then(|it| it.frame).unwrap_or(now);
        if near(now, to) {
            break;
        }
    }
    // The test script reads this line.
    log::info!("window moved: {}, wanted {to:?}, is {now:?}", near(now, to));
    // One that keeps to steps of its own, like a terminal, is only nearly there.
    anyhow::ensure!(now != current || near(now, to), "{}", desktop.why_not());
    Ok(())
}

/// The processes of an app: those behind its windows, and those that run its program.
pub fn processes(app: &AppEntry) -> Vec<u32> {
    let mut pids: Vec<u32> = windows_of(app)
        .iter()
        .filter_map(|window| window.pid)
        .collect();
    let folders = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    let me = std::fs::metadata("/proc/self")
        .ok()
        .map(|own| owner_of(&own));
    for folder in folders {
        let Some(pid) = folder
            .file_name()
            .to_str()
            .and_then(|name| name.parse().ok())
        else {
            continue;
        };
        if folder.metadata().ok().map(|its| owner_of(&its)) != me {
            continue;
        }
        let command = std::fs::read(folder.path().join("cmdline")).unwrap_or_default();
        if linux_apps::runs(app, &String::from_utf8_lossy(&command)) {
            pids.push(pid);
        }
    }
    pids.retain(|pid| *pid != std::process::id());
    pids.sort();
    pids.dedup();
    pids
}

fn owner_of(folder: &std::fs::Metadata) -> u32 {
    std::os::unix::fs::MetadataExt::uid(folder)
}

/// The windows of an app, from a new look.
pub fn windows_of(app: &AppEntry) -> Vec<Found> {
    look()
        .into_iter()
        .filter(|window| window.owner(std::slice::from_ref(app)).is_some())
        .collect()
}
