//! Other apps' windows on Linux: listing, switching, closing and moving them. X11 has one
//! way for all window managers; on Wayland each desktop has its own, and those without one
//! show no windows.

use std::cell::RefCell;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use lamhix_core::AppEntry;
use lamhix_core::linux_apps::{self, PasteKeys};
use lamhix_core::open_windows::OpenWindow;
use lamhix_core::placement::{Now, Order, Placement, Rect, Step, display_of, near};
use lamhix_core::projects::Project;
use lamhix_core::workspaces::{self, Display, Goal, Seen};

use crate::desktop_ipc::{Hyprland, Sway};
use crate::move_windows;

pub mod gnome;
mod hyprland;
mod kde;
mod sway;
mod x11;

/// Where there is no desktop on that side.
const NO_DESKTOP: &str = "There is no desktop on that side.";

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
    /// No longer over the whole screen, at the size it had before.
    fn unmaximize(&mut self, _id: u64) -> anyhow::Result<()> {
        Ok(())
    }
    fn minimize(&mut self, _id: u64) -> anyhow::Result<()> {
        anyhow::bail!("This window manager has no minimized windows.")
    }
    /// Over the whole screen without a bar, or back.
    fn full_screen(&mut self, id: u64) -> anyhow::Result<()>;
    /// So many desktops (workspaces) further on, and the screen with it.
    fn to_desktop(&mut self, id: u64, by: i32) -> anyhow::Result<()>;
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
    ordered(ask("list the displays", |state| state.desktop.displays()))
}

pub fn focus(id: u64) {
    ask("switch to the window", |state| state.desktop.focus(id));
}

pub fn close(id: u64) {
    ask("close the window", |state| state.desktop.close(id));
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

/// How many pixels one of Lamhix's is on X11, times a thousand. Wayland has done that sum.
static SCALE: AtomicU32 = AtomicU32::new(1000);

pub fn set_scale(scale: f32) {
    if !crate::native::on_wayland() {
        SCALE.store((scale * 1000.) as u32, Ordering::Relaxed);
    }
}

pub fn scale() -> f32 {
    SCALE.load(Ordering::Relaxed) as f32 / 1000.
}

pub use crate::x11_mouse::{stop, watch};

/// Windows that were taken out of the layout of their window manager, to go back into it.
static FROM_LAYOUT: Mutex<Vec<u64>> = Mutex::new(Vec::new());

fn ordered(mut displays: Vec<Display>) -> Vec<Display> {
    displays.sort_by_key(|display| (display.whole.x, display.whole.y));
    displays
}

fn now(window: &Found) -> Option<Now> {
    Some(Now {
        window: window.id,
        seen: window.frame?,
        frame: window.frame?,
        maximized: window.maximized,
        scale: scale(),
    })
}

/// The window at a point of the screen, that of another app, with the displays.
pub fn under((x, y): (i32, i32)) -> Option<(Now, Vec<Display>)> {
    let mut windows = look();
    // What floats is above the layout.
    windows.sort_by_key(|window| window.tiled);
    let there = windows
        .iter()
        .find(|window| !window.away && window.frame.is_some_and(|frame| frame.contains(x, y)));
    Some((now(there?)?, displays()))
}

/// The window in front behind Lamhix, with the displays.
pub fn in_front() -> Option<(Now, Vec<Display>)> {
    let ours = std::process::id();
    let ask = || -> anyhow::Result<_> {
        let mut desktop = connect()?;
        let windows = desktop.windows()?;
        let mut others = windows.iter().filter(|window| window.pid != Some(ours));
        let front = others.find(|window| !window.away).and_then(now);
        Ok(front.zip(Some(ordered(desktop.displays()?))))
    };
    ask().unwrap_or_else(|err| {
        log::info!("no window in front: {err:#}");
        None
    })
}

/// The window that has the keyboard, once Lamhix is gone, which takes a moment.
fn front(desktop: &mut dyn Desktop) -> anyhow::Result<Found> {
    let ours = std::process::id();
    let began = Instant::now();
    loop {
        let windows = desktop.windows()?;
        let front = windows.into_iter().find(|window| window.active);
        match front.filter(|window| window.pid != Some(ours)) {
            Some(window) => return Ok(window),
            None if began.elapsed() > Duration::from_secs(1) => {
                anyhow::bail!("No window is in front.")
            }
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn frame_of(desktop: &mut dyn Desktop, id: u64) -> anyhow::Result<Option<Rect>> {
    let windows = desktop.windows()?.into_iter();
    let mut same = windows.filter(|window| window.id == id);
    Ok(same.next().and_then(|window| window.frame))
}

/// Do what `order` says. Waits for the window, so never on the UI thread.
pub fn carry_out(order: &Order) -> anyhow::Result<()> {
    let mut desktop = connect()?;
    let desktop = desktop.as_mut();
    let window = match order.window {
        Some(id) => {
            let mut windows = desktop.windows()?.into_iter();
            windows.find(|window| window.id == id)
        }
        None => Some(front(desktop)?),
    };
    let window = window.context("The window is gone.")?;
    let mut now = now(&window).context("The window doesn't say where it is.")?;
    let displays = ordered(desktop.displays()?);
    // Its own size counts, not that of the screen it fills now.
    let put_back = window.maximized && !window.tiled && move_windows::moves(order);
    if put_back && desktop.unmaximize(window.id).is_ok() {
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(40));
            let frame = frame_of(desktop, window.id)?.unwrap_or(now.frame);
            if frame != now.seen {
                now.frame = frame;
                break;
            }
        }
    }
    let step = move_windows::decide(order, &now, &displays);
    if step.is_err() && put_back {
        desktop.put(window.id, now.seen, true)?;
    }
    let (to, maximized) = match step? {
        Step::Put { to, maximized } => (to, maximized),
        Step::Minimize => {
            desktop.minimize(window.id)?;
            log::info!("window minimized");
            return Ok(());
        }
        Step::MinimizeAll(display) => {
            let windows = desktop.windows()?.into_iter().filter(|window| {
                let middle = |it: Rect| (it.x + it.width / 2, it.y + it.height / 2);
                let middle = window.frame.map(middle);
                !window.away && middle.is_some_and(|(x, y)| display.contains(x, y))
            });
            let windows: Vec<u64> = windows.map(|window| window.id).collect();
            for id in &windows {
                desktop.minimize(*id)?;
            }
            log::info!("{} windows minimized", windows.len());
            return Ok(());
        }
        Step::FullScreen => {
            desktop.full_screen(window.id)?;
            log::info!("window full screen or back");
            return Ok(());
        }
        Step::Desktop(by) => {
            desktop.to_desktop(window.id, by)?;
            log::info!("window moved {by} desktops on");
            return Ok(());
        }
    };
    let mut from_layout = FROM_LAYOUT.lock().unwrap_or_else(|err| err.into_inner());
    let known = from_layout.iter().position(|id| *id == window.id);
    if order.placement == Placement::Restore
        && let Some(known) = known
    {
        from_layout.remove(known);
        log::info!("window back in the layout");
        return desktop.tile(window.id);
    }
    if window.tiled && known.is_none() {
        from_layout.push(window.id);
    }
    drop(from_layout);

    let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
    if maximized && display_of(to, &whole) != display_of(now.seen, &whole) {
        // It fills the display it is on.
        desktop.put(window.id, to, false)?;
        std::thread::sleep(Duration::from_millis(60));
    }
    desktop.put(window.id, to, maximized)?;
    let (mut is, mut asked, mut still) = (now.seen, to, 0);
    for look in 0..24 {
        std::thread::sleep(Duration::from_millis(25));
        if look == 10 {
            // Its frame has other sides once it is no longer maximized.
            desktop.put(window.id, asked, maximized)?;
        }
        let was = is;
        is = frame_of(desktop, window.id)?.unwrap_or(is);
        if near(is, to) {
            break;
        }
        // One that can't be that small is kept on the screen. It is still asked for the size
        // it should have: it may only be slow. GNOME moves some only with the size they have.
        still = if is == was { still + 1 } else { 0 };
        let kept = move_windows::kept_on(is, to, &displays);
        if still >= 4 && !maximized && !near(is, kept) && asked != kept {
            let again = (kept.x, kept.y) == (asked.x, asked.y);
            asked = match again {
                true => kept,
                false => Rect::new(kept.x, kept.y, to.width, to.height),
            };
            desktop.put(window.id, asked, maximized)?;
            still = 0;
        }
    }
    let to = match is.width > to.width || is.height > to.height {
        true if !maximized => move_windows::kept_on(is, to, &displays),
        _ => to,
    };
    move_windows::came_to(window.id, is);
    // The test script reads this line.
    log::info!("window moved: {}, wanted {to:?}, is {is:?}", near(is, to));
    // One that keeps to steps of its own, like a terminal, is only nearly there.
    anyhow::ensure!(is != now.seen || near(is, to), "{}", desktop.why_not());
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
