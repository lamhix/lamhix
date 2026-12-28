//! Other apps' windows on macOS: listing, switching, closing and moving them, through the
//! Accessibility API (the permission pasting needs already). It sees the windows of the
//! current Space and minimised ones.

use std::cell::RefCell;
use std::ffi::c_void;

use lamhix_core::AppEntry;
use lamhix_core::open_windows::OpenWindow;
use lamhix_core::placement::{Placement, Rect, display_of, place};
use lamhix_core::projects::Project;
use lamhix_core::workspaces::{self, Display, Goal, Seen};

use crate::objc::{self, Id, class, items, send, text};

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> Id;
    fn AXUIElementCreateSystemWide() -> Id;
    fn AXUIElementSetMessagingTimeout(element: Id, seconds: f32) -> i32;
    fn AXUIElementCopyAttributeValue(element: Id, name: Id, value: *mut Id) -> i32;
    fn AXUIElementSetAttributeValue(element: Id, name: Id, value: Id) -> i32;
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

/// Move the window that was in front before Lamhix showed.
pub fn place_previous(placement: Placement) {
    if !crate::native::accessibility_allowed() {
        log::warn!("could not move the window: Accessibility is not allowed for Lamhix");
        crate::native::notify(
            "Lamhix can't move windows yet".into(),
            crate::native::how_to_allow(),
        );
        return;
    }
    let _pool = objc::Pool::new();
    set_timeout();
    let Some(pid) = STATE.with_borrow(|state| state.previous) else {
        log::warn!("no window to move");
        return;
    };
    let Some(app) = Element::app(pid) else { return };
    let window = app
        .element("AXFocusedWindow")
        .or_else(|| app.element("AXMainWindow"));
    let Some((window, current)) = window.and_then(|w| w.frame().map(|frame| (w, frame))) else {
        log::warn!("no window to move");
        return;
    };
    if window.is("AXFullScreen") {
        log::warn!("the window is full screen");
        crate::native::notify(
            "This window is full screen".into(),
            "Leave full screen first (Control+Command+F), then move it.".into(),
        );
        return;
    }
    let displays = displays();
    let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
    let Some(mut display) = display_of(current, &whole) else {
        return;
    };
    if placement == Placement::NextDisplay {
        if displays.len() < 2 {
            return;
        }
        display = (display + 1) % displays.len();
    }
    let to = place(placement, displays[display].work, current);

    let moved = put(&app, &window, to);
    // The test script reads this line.
    log::info!(
        "window moved: {moved}, wanted {to:?}, is {:?}",
        window.frame()
    );
    activate(pid);
}
