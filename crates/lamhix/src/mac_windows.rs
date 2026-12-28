//! Other apps' windows on macOS: listing, switching, closing and moving them, through the
//! Accessibility API (the permission pasting needs already). It sees the windows of the
//! current Space and minimised ones.

use std::cell::RefCell;
use std::ffi::c_void;

use anyhow::Context as _;
use lamhix_core::AppEntry;
use lamhix_core::open_windows::OpenWindow;
use lamhix_core::placement::{Now, Order, Placement, Rect, Step};
use lamhix_core::projects::Project;
use lamhix_core::workspaces::{self, Display, Goal, Seen};

use crate::move_windows;
use crate::objc::{self, Id, class, items, send, text};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Id;
    fn AXUIElementCreateSystemWide() -> Id;
    fn AXUIElementSetMessagingTimeout(element: Id, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: Id, name: Id, value: *mut Id) -> i32;
    fn AXUIElementSetAttributeValue(element: Id, name: Id, value: Id) -> i32;
    fn AXUIElementCopyElementAtPosition(app: Id, x: f32, y: f32, element: *mut Id) -> i32;
    fn AXUIElementGetPid(element: Id, pid: *mut i32) -> i32;
    fn AXUIElementPerformAction(element: Id, name: Id) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> Id;
    fn AXValueGetValue(value: Id, kind: u32, into: *mut c_void) -> bool;
    fn AXValueGetTypeID() -> usize;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGWindowListCopyWindowInfo(options: u32, relative_to: u32) -> Id;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Id;
    static kCFBooleanFalse: Id;
    fn CFRelease(object: *const c_void);
    fn CFEqual(a: Id, b: Id) -> bool;
    fn CFGetTypeID(object: Id) -> usize;
}

/// An object we own.
struct Owned(Id);

impl Owned {
    fn new(object: Id) -> Option<Self> {
        (!object.is_null()).then_some(Self(object))
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: made by a Create or Copy function, not null (see `new`).
        unsafe { CFRelease(self.0) }
    }
}

/// An app or a window, as Accessibility sees it.
struct Element(Owned);

/// The kinds of AXValue used here: a CGPoint and a CGSize, two doubles each.
const POINT: u32 = 1;
const SIZE: u32 = 2;

// The calls below are safe on any element, also one whose app or window is gone: they
// answer with an error. An app that hangs gets `TIMEOUT`.
impl Element {
    fn app(pid: i32) -> Option<Self> {
        // SAFETY: makes an element for any number.
        Owned::new(unsafe { AXUIElementCreateApplication(pid) }).map(Self)
    }

    fn get(&self, name: &str) -> Option<Owned> {
        let mut value = std::ptr::null_mut();
        // SAFETY: `value` is ours to release when the call says it worked.
        let error =
            unsafe { AXUIElementCopyAttributeValue(self.0.0, objc::string(name), &mut value) };
        (error == 0).then(|| Owned::new(value)).flatten()
    }

    fn element(&self, name: &str) -> Option<Self> {
        self.get(name).map(Self)
    }

    fn text(&self, name: &str) -> String {
        // SAFETY: any CoreFoundation value is an object too.
        self.get(name)
            .map_or_else(String::new, |value| unsafe { text(value.0) })
    }

    fn is(&self, name: &str) -> bool {
        // SAFETY: both are valid objects.
        self.get(name)
            .is_some_and(|value| unsafe { CFEqual(value.0, kCFBooleanTrue) })
    }

    fn pair(&self, name: &str, kind: u32) -> Option<[f64; 2]> {
        let value = self.get(name)?;
        let mut pair = [0f64; 2];
        // SAFETY: only an AXValue is read, and one of another kind says no; a CGPoint or
        // CGSize fills the two doubles.
        unsafe {
            (CFGetTypeID(value.0) == AXValueGetTypeID()
                && AXValueGetValue(value.0, kind, pair.as_mut_ptr().cast()))
            .then_some(pair)
        }
    }

    fn set(&self, name: &str, value: Id) -> bool {
        // SAFETY: `value` is an object that outlives the call.
        unsafe { AXUIElementSetAttributeValue(self.0.0, objc::string(name), value) == 0 }
    }

    fn set_flag(&self, name: &str, on: bool) -> bool {
        // SAFETY: constants of the system.
        self.set(name, unsafe {
            if on { kCFBooleanTrue } else { kCFBooleanFalse }
        })
    }

    fn set_pair(&self, name: &str, kind: u32, pair: [i32; 2]) -> bool {
        let pair = pair.map(f64::from);
        // SAFETY: copies the two doubles of a CGPoint or CGSize.
        let value = Owned::new(unsafe { AXValueCreate(kind, pair.as_ptr().cast()) });
        value.is_some_and(|value| self.set(name, value.0))
    }

    fn perform(&self, action: &str) {
        // SAFETY: an action it doesn't have is an error.
        unsafe { AXUIElementPerformAction(self.0.0, objc::string(action)) };
    }

    fn frame(&self) -> Option<Rect> {
        let [x, y] = self.pair("AXPosition", POINT)?;
        let [width, height] = self.pair("AXSize", SIZE)?;
        Some(Rect::new(
            x.round() as i32,
            y.round() as i32,
            width.round() as i32,
            height.round() as i32,
        ))
    }
}

/// A window from the last [`list`], found again by its number.
struct Known {
    id: u64,
    pid: i32,
    window: Element,
}

#[derive(Default)]
struct State {
    known: Vec<Known>,
    last_id: u64,
    /// The app that was in front when Lamhix showed.
    previous: Option<i32>,
}

thread_local! {
    // The UI thread's: nothing here is used from another.
    static STATE: RefCell<State> = RefCell::default();
}

/// Lets a hung app hold the list up only this long, instead of six seconds.
const TIMEOUT: f32 = 0.25;

fn set_timeout() {
    // SAFETY: on the system-wide element, it holds for all of this process's calls.
    unsafe {
        if let Some(all) = Owned::new(AXUIElementCreateSystemWide()) {
            AXUIElementSetMessagingTimeout(all.0, TIMEOUT);
        }
    }
}

fn own_pid() -> i32 {
    std::process::id() as i32
}

pub fn workspace() -> Id {
    // SAFETY: a class method without arguments.
    unsafe { send(class(c"NSWorkspace"), c"sharedWorkspace", 0) }
}

pub fn pid_of(app: Id) -> i32 {
    // SAFETY: `app` is an NSRunningApplication or null; a pid_t comes back in the low bits.
    unsafe { send(app, c"processIdentifier", 0) as usize as i32 }
}

/// Apps by who owns the front-most window. Known without any permission.
fn front_to_back() -> Vec<i32> {
    const ON_SCREEN: u32 = 1;
    const WITHOUT_DESKTOP: u32 = 1 << 4;
    // SAFETY: a CFArray of CFDictionary with CFNumber values, which are also an NSArray of
    // NSDictionary with NSNumber.
    unsafe {
        let Some(list) = Owned::new(CGWindowListCopyWindowInfo(ON_SCREEN | WITHOUT_DESKTOP, 0))
        else {
            return Vec::new();
        };
        let number = |window: Id, key: &str| {
            let value = send(window, c"objectForKey:", objc::string(key) as usize);
            send(value, c"integerValue", 0) as isize
        };
        let mut pids = Vec::new();
        for window in items(list.0) {
            let pid = number(window, "kCGWindowOwnerPID") as i32;
            // Layer 0: normal windows, not the menu bar or the dock.
            if number(window, "kCGWindowLayer") == 0 && !pids.contains(&pid) {
                pids.push(pid);
            }
        }
        pids
    }
}

/// Whether macOS itself is asking on the screen for a permission that some app wants.
pub fn permission_question() -> bool {
    const ON_SCREEN: u32 = 1;
    let _pool = objc::Pool::new();
    // SAFETY: as in `front_to_back`; the name is a CFString, which is an NSString.
    unsafe {
        Owned::new(CGWindowListCopyWindowInfo(ON_SCREEN, 0)).is_some_and(|list| {
            items(list.0).into_iter().any(|window| {
                let key = objc::string("kCGWindowOwnerName") as usize;
                text(send(window, c"objectForKey:", key)) == "universalAccessAuthWarn"
            })
        })
    }
}

/// Open windows of other apps, front-most first.
pub fn list() -> Vec<OpenWindow> {
    if !crate::native::accessibility_allowed() {
        return Vec::new();
    }
    let _pool = objc::Pool::new();
    set_timeout();
    let order = front_to_back();
    // SAFETY: an NSArray of NSRunningApplication, whose methods these are.
    let mut apps: Vec<(i32, String)> = unsafe {
        items(send(workspace(), c"runningApplications", 0))
            .into_iter()
            // Regular apps: the ones in the dock.
            .filter(|app| send(*app, c"activationPolicy", 0).is_null())
            .map(|app| (pid_of(app), text(send(app, c"localizedName", 0))))
            .filter(|(pid, _)| *pid != own_pid())
            .collect()
    };
    apps.sort_by_key(|(pid, _)| order.iter().position(|p| p == pid).unwrap_or(usize::MAX));

    STATE.with_borrow_mut(|state| {
        let before = std::mem::take(&mut state.known);
        let mut found = Vec::new();
        for (pid, app) in apps {
            let Some(windows) = Element::app(pid).and_then(|app| app.get("AXWindows")) else {
                continue;
            };
            // SAFETY: an array of elements; each is kept past the array by retaining it.
            let windows = unsafe {
                items(windows.0)
                    .into_iter()
                    .filter_map(|window| Owned::new(send(window, c"retain", 0)))
                    .map(Element)
                    .collect::<Vec<_>>()
            };
            for window in windows {
                let kind = window.text("AXSubrole");
                if kind != "AXStandardWindow" && kind != "AXDialog" {
                    continue;
                }
                let title = window.text("AXTitle");
                let title = if title.trim().is_empty() {
                    app.clone()
                } else {
                    title
                };
                // The number it had, so a selected row stays the same one.
                // SAFETY: both are elements.
                let same = before
                    .iter()
                    .find(|old| unsafe { CFEqual(old.window.0.0, window.0.0) });
                let id = same.map_or_else(
                    || {
                        state.last_id += 1;
                        state.last_id
                    },
                    |old| old.id,
                );
                state.known.push(Known { id, pid, window });
                found.push(OpenWindow {
                    id,
                    title,
                    app: app.clone(),
                });
            }
        }
        found
    })
}

fn with_known(id: u64, f: impl FnOnce(&Known)) {
    let _pool = objc::Pool::new();
    STATE.with_borrow(|state| match state.known.iter().find(|w| w.id == id) {
        Some(window) => f(window),
        None => log::warn!("window {id} is gone"),
    });
}

/// Bring a window to the front, out of the dock if it is minimised.
pub fn focus(id: u64) {
    with_known(id, |known| {
        if known.window.is("AXMinimized") {
            known.window.set_flag("AXMinimized", false);
        }
        known.window.set_flag("AXMain", true);
        known.window.perform("AXRaise");
        activate(known.pid);
    });
}

fn activate(pid: i32) {
    // Since macOS 14 an app in the background can't always activate another by asking the
    // system, but Accessibility can.
    if Element::app(pid).is_some_and(|app| app.set_flag("AXFrontmost", true)) {
        return;
    }
    const IGNORING_OTHER_APPS: usize = 1 << 1;
    // SAFETY: null for a pid that is gone.
    unsafe {
        let app = send(
            class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:",
            pid as usize,
        );
        send(app, c"activateWithOptions:", IGNORING_OTHER_APPS);
    }
}

/// Press a window's close button; the app may ask about unsaved work.
pub fn close(id: u64) {
    with_known(id, |known| {
        if let Some(button) = known.window.element("AXCloseButton") {
            button.perform("AXPress");
        }
    });
}

/// Note the app in front, unless it is Lamhix.
pub fn remember_front() {
    let _pool = objc::Pool::new();
    // SAFETY: a method without arguments.
    let front = pid_of(unsafe { send(workspace(), c"frontmostApplication", 0) });
    if front > 0 && front != own_pid() {
        STATE.with_borrow_mut(|state| state.previous = Some(front));
    }
}

/// Each display and the part of it the menu bar and dock leave, from the top left of the
/// main one, from left to right.
pub fn displays() -> Vec<Display> {
    // SAFETY: an NSArray of NSScreen, whose methods return an NSRect.
    let mut displays: Vec<Display> = unsafe {
        let screens = items(send(class(c"NSScreen"), c"screens", 0));
        // AppKit counts from the bottom of the main display, the first; windows from its top.
        let main = screens
            .first()
            .map_or(0., |main| objc::send_rect(*main, c"frame")[3]);
        let turned = |[x, y, width, height]: [f64; 4]| {
            Rect::new(
                x as i32,
                (main - y - height) as i32,
                width as i32,
                height as i32,
            )
        };
        screens
            .into_iter()
            .map(|screen| Display {
                whole: turned(objc::send_rect(screen, c"frame")),
                work: turned(objc::send_rect(screen, c"visibleFrame")),
            })
            .collect()
    };
    displays.sort_by_key(|display| (display.whole.x, display.whole.y));
    displays
}

/// Move a window of `app` and give it its size. Whether it took the place.
fn put(app: &Element, window: &Element, to: Rect) -> bool {
    // With this on (screen readers set it, and some tools), windows glide to their place
    // and the size that follows is lost.
    let glides = app.is("AXEnhancedUserInterface");
    if glides {
        app.set_flag("AXEnhancedUserInterface", false);
    }
    // The size twice: before the move the old display limits it, after it the new one.
    let size = [to.width, to.height];
    window.set_pair("AXSize", SIZE, size);
    let moved = window.set_pair("AXPosition", POINT, [to.x, to.y]);
    window.set_pair("AXSize", SIZE, size);
    if glides {
        app.set_flag("AXEnhancedUserInterface", true);
    }
    moved
}

/// The `.app` folder of a running app.
pub fn bundle_of(pid: i32) -> Option<String> {
    // SAFETY: null, which answers null to everything, for a pid that is gone.
    let path = unsafe {
        let app = send(
            class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:",
            pid as usize,
        );
        text(send(send(app, c"bundleURL", 0), c"path", 0))
    };
    (!path.is_empty()).then_some(path)
}

/// Windows of other apps with whose they are and where, for workspaces.
pub fn seen(apps: &[AppEntry], projects: &[Project]) -> Vec<Seen> {
    let windows = list();
    let _pool = objc::Pool::new();
    STATE.with_borrow(|state| {
        windows
            .into_iter()
            .filter_map(|window| {
                let known = state.known.iter().find(|known| known.id == window.id)?;
                let program = bundle_of(known.pid);
                let app = workspaces::owner(None, program.as_deref(), apps);
                let name = app.map_or(window.app, |app| app.name.clone());
                // Finder tells the folder where it tells anything, and an editor its file.
                let document = known.window.text("AXDocument");
                let folder = workspaces::path_of_url(&document)
                    .filter(|path| std::path::Path::new(path).is_dir())
                    .or_else(|| {
                        workspaces::project_in(&name, &window.title, projects)
                            .map(|project| project.path.clone())
                    });
                Some(Seen {
                    id: window.id,
                    title: window.title,
                    program: if app.is_none() { program } else { None },
                    app: name,
                    folder,
                    frame: known.window.frame()?,
                    // macOS has no such state: a full screen window is a Space of its own.
                    maximized: known.window.is("AXFullScreen"),
                    minimized: known.window.is("AXMinimized"),
                    tiled: false,
                })
            })
            .collect()
    })
}

/// Bring a window one step nearer to its place; true once it is there.
pub fn settle(id: u64, goal: &Goal) -> bool {
    let mut settled = false;
    with_known(id, |known| {
        if known.window.is("AXFullScreen") {
            // In a Space of its own, where it can't be moved.
            settled = true;
            return;
        }
        if known.window.is("AXMinimized") {
            known.window.set_flag("AXMinimized", false);
            return;
        }
        let Some(frame) = known.window.frame() else {
            return;
        };
        let to = goal.frame;
        let near = |a: i32, b: i32| (a - b).abs() <= 2;
        settled = near(frame.x, to.x)
            && near(frame.y, to.y)
            && near(frame.width, to.width)
            && near(frame.height, to.height);
        if !settled && let Some(app) = Element::app(known.pid) {
            put(&app, &known.window, to);
        }
    });
    settled
}

/// Put windows above all others, the last one front-most and in use.
pub fn raise(ids: &[u64]) {
    for id in ids {
        with_known(*id, |known| known.window.perform("AXRaise"));
    }
    if let Some(last) = ids.last() {
        focus(*last);
    }
}

pub use crate::mac_mouse::{stop, watch};

/// The number that [`list`] gave a window, or a new one.
fn number_of(pid: i32, window: Element) -> u64 {
    STATE.with_borrow_mut(|state| {
        // SAFETY: both are elements.
        let same = |known: &&Known| unsafe { CFEqual(known.window.0.0, window.0.0) };
        if let Some(known) = state.known.iter().find(same) {
            return known.id;
        }
        state.last_id += 1;
        let id = state.last_id;
        state.known.push(Known { id, pid, window });
        id
    })
}

/// How a window is now. Zoomed ones are like all others here.
fn look(pid: i32, window: Element) -> Option<Now> {
    let frame = window.frame()?;
    Some(Now {
        window: number_of(pid, window),
        seen: frame,
        frame,
        maximized: false,
        scale: 1.,
    })
}

/// The window at a point of the screen, that of another app, with the displays.
pub fn under((x, y): (i32, i32)) -> Option<(Now, Vec<Display>)> {
    let _pool = objc::Pool::new();
    set_timeout();
    // SAFETY: what the call gives is ours to release where it says it worked.
    let there = unsafe {
        let all = Owned::new(AXUIElementCreateSystemWide())?;
        let mut there = std::ptr::null_mut();
        let error = AXUIElementCopyElementAtPosition(all.0, x as f32, y as f32, &mut there);
        Element((error == 0).then(|| Owned::new(there)).flatten()?)
    };
    let mut pid = 0;
    // SAFETY: fills a number.
    unsafe { AXUIElementGetPid(there.0.0, &mut pid) };
    if pid == own_pid() {
        return None;
    }
    let window = match there.text("AXRole").as_str() {
        "AXWindow" => there,
        // The desktop, the menu bar and the dock are in no window.
        _ => there.element("AXWindow")?,
    };
    Some((look(pid, window)?, displays()))
}

fn front() -> Option<Now> {
    let pid = STATE.with_borrow(|state| state.previous)?;
    let app = Element::app(pid)?;
    let window = app.element("AXFocusedWindow");
    look(pid, window.or_else(|| app.element("AXMainWindow"))?)
}

/// The window in front before Lamhix, with the displays.
pub fn in_front() -> Option<(Now, Vec<Display>)> {
    let _pool = objc::Pool::new();
    set_timeout();
    Some((front()?, displays()))
}

/// Do what `order` says.
pub fn carry_out(order: &Order) -> anyhow::Result<()> {
    if !crate::native::accessibility_allowed() {
        log::warn!("could not move the window: Accessibility is not allowed for Lamhix");
        crate::native::notify(
            "Lamhix can't move windows yet".into(),
            crate::native::how_to_allow(),
        );
        return Ok(());
    }
    let _pool = objc::Pool::new();
    set_timeout();
    let id = match order.window {
        Some(id) => id,
        None => front().context("No window was in front.")?.window,
    };
    let displays = displays();
    let mut done = Err(anyhow::anyhow!("The window is gone."));
    let mut minimize = None;
    with_known(id, |known| {
        done = carry_out_for(order, known, &displays, &mut minimize);
    });
    if let Some(display) = minimize {
        // All that `list` sees, with the numbers it gives them.
        let windows = list();
        let mut count = 0;
        for window in windows {
            with_known(window.id, |known| {
                let middle = |it: Rect| (it.x + it.width / 2, it.y + it.height / 2);
                let middle = known.window.frame().map(middle);
                if middle.is_some_and(|(x, y)| display.contains(x, y))
                    && known.window.set_flag("AXMinimized", true)
                {
                    count += 1;
                }
            });
        }
        // The test script reads this line, and those of the other steps.
        log::info!("{count} windows minimized");
    }
    done
}

/// `minimize`: the display whose windows all have to go, for after this.
fn carry_out_for(
    order: &Order,
    known: &Known,
    displays: &[Display],
    minimize: &mut Option<Rect>,
) -> anyhow::Result<()> {
    let Known { id, pid, window } = known;
    let app = Element::app(*pid).context("The app is gone.")?;
    let full = window.is("AXFullScreen");
    anyhow::ensure!(
        !full || !move_windows::moves(order) && order.placement != Placement::Maximize,
        "It is full screen. Leave that first (Control+Command+F), then move it."
    );
    let frame = window
        .frame()
        .context("The window doesn't say where it is.")?;
    let now = Now {
        window: *id,
        seen: frame,
        frame,
        maximized: false,
        scale: 1.,
    };
    match move_windows::decide(order, &now, displays)? {
        Step::Put { to, .. } => {
            let mut to = to;
            let moved = put(&app, window, to);
            let mut is = window.frame().unwrap_or(frame);
            // One that can't be that small is kept on the screen.
            let kept = move_windows::kept_on(is, to, displays);
            if moved && (is.width > to.width || is.height > to.height) {
                put(&app, window, kept);
                (to, is) = (kept, window.frame().unwrap_or(kept));
            }
            move_windows::came_to(*id, is);
            // The test script reads this line.
            log::info!("window moved: {moved}, wanted {to:?}, is {is:?}");
            anyhow::ensure!(moved, "The app doesn't let its window be moved.");
        }
        Step::Minimize => {
            anyhow::ensure!(
                window.set_flag("AXMinimized", true),
                "This window can't be minimized."
            );
            log::info!("window minimized");
            return Ok(());
        }
        Step::MinimizeAll(display) => {
            *minimize = Some(display);
            return Ok(());
        }
        Step::FullScreen => {
            anyhow::ensure!(
                window.set_flag("AXFullScreen", !full),
                "This window has no full screen."
            );
            log::info!("window full screen or back");
        }
        Step::Desktop(_) => anyhow::bail!("macOS lets no app do that."),
    }
    if order.window.is_none() {
        activate(*pid);
    } else {
        // In sight, but the keyboard stays where it is.
        window.perform("AXRaise");
    }
    Ok(())
}
