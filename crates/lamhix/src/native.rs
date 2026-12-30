//! Things GPUI doesn't expose yet, done on the native window directly.
//!
//! The big one is hiding a window without destroying it: re-showing an existing window
//! skips window creation, swap chain setup and the first layout, which is most of the
//! hotkey-to-pixels time. Where this isn't implemented, callers fall back to closing and
//! reopening the window.

use gpui::{App, Window};

/// Whether [`set_visible`] works on this platform.
pub const CAN_HIDE: bool = cfg!(any(target_os = "windows", target_os = "macos"));

/// Hide or show `window` without destroying it. Showing also brings it to the front.
/// Whether the launcher is on screen (the snippet watcher leaves its search box alone).
static LAUNCHER_VISIBLE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "macos")]
pub fn launcher_visible() -> bool {
    LAUNCHER_VISIBLE.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_visible(window: &Window, visible: bool, cx: &mut App) {
    LAUNCHER_VISIBLE.store(visible, std::sync::atomic::Ordering::Relaxed);
    #[cfg(target_os = "windows")]
    {
        let _ = &cx;
        windows_impl::set_visible(window, visible);
    }
    // macOS: hide the whole app, like other launchers. That also hands focus back to the
    // app the user was in, and the window stays alive behind it.
    #[cfg(target_os = "macos")]
    {
        if visible {
            crate::mac_windows::remember_front();
            // The window is a non-activating panel: it takes the keyboard while the app
            // you were in stays active, as with Spotlight, so focus and pastes go back there.
            window.activate_window();
        } else {
            // A dialog that asks for a file would go with it.
            if !crate::dialog::is_open() {
                cx.hide();
            }
            // Hidden with the app alone, macOS would show the window again by itself as soon
            // as someone opens Lamhix from Finder or the Dock, and nothing here would know.
            // Not within this call: GPUI hears of it at once, and is busy with it.
            if let Some(view) = mac_view(window) {
                cx.spawn(async move |_| order_out(view)).detach();
            }
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (window, visible, cx);
}

/// The `NSView` that `window` draws in.
#[cfg(target_os = "macos")]
pub fn mac_view(window: &Window) -> Option<crate::objc::Id> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// Take the window of `view` off the screen, unless it was shown again meanwhile.
#[cfg(target_os = "macos")]
fn order_out(view: crate::objc::Id) {
    use crate::objc::send;
    if launcher_visible() {
        return;
    }
    // SAFETY: the launcher's window is never closed on macOS, so its view is still there,
    // and this is the main thread.
    unsafe {
        send(send(view, c"window", 0), c"orderOut:", 0);
    }
}

/// One-time native touches after the window is created.
pub fn prepare(window: &Window) {
    #[cfg(target_os = "windows")]
    windows_impl::round_corners(window);
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Open windows of other apps, front-most first. Empty where the desktop doesn't tell.
pub fn list_windows(apps: &[lamhix_core::AppEntry]) -> Vec<lamhix_core::open_windows::OpenWindow> {
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::list(apps);
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    let _ = apps;
    #[cfg(target_os = "windows")]
    return windows_impl::list_windows();
    #[cfg(target_os = "macos")]
    return crate::mac_windows::list();
}

/// Those windows with whose they are and where, for workspaces.
pub fn seen_windows(
    apps: &[lamhix_core::AppEntry],
    projects: &[lamhix_core::projects::Project],
) -> Vec<lamhix_core::workspaces::Seen> {
    #[cfg(target_os = "windows")]
    return crate::win_workspace::seen(apps, projects);
    #[cfg(target_os = "macos")]
    return crate::mac_windows::seen(apps, projects);
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::seen(apps, projects);
}

/// Every display, from left to right. Empty where windows can't be moved.
pub fn displays() -> Vec<lamhix_core::workspaces::Display> {
    #[cfg(target_os = "windows")]
    return crate::win_workspace::displays();
    #[cfg(target_os = "macos")]
    return crate::mac_windows::displays();
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::displays();
}

/// Bring a window one step nearer to its place; true once it is there.
pub fn settle_window(id: u64, goal: &lamhix_core::workspaces::Goal) -> bool {
    #[cfg(target_os = "windows")]
    return crate::win_workspace::settle(id, goal);
    #[cfg(target_os = "macos")]
    return crate::mac_windows::settle(id, goal);
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::settle(id, goal);
}

/// Put windows above all others, the last one front-most and in use.
pub fn raise_windows(ids: &[u64]) {
    #[cfg(target_os = "windows")]
    crate::win_workspace::raise(ids);
    #[cfg(target_os = "macos")]
    crate::mac_windows::raise(ids);
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::linux_windows::raise(ids);
}

/// The processes of an app. Empty where it can't be told, and for the system's own.
pub fn app_processes(app: &lamhix_core::AppEntry) -> Vec<u32> {
    #[cfg(target_os = "windows")]
    return crate::win_apps::processes(app);
    #[cfg(target_os = "macos")]
    return crate::mac_apps::processes(app);
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::processes(app);
}

/// Whether an app that was asked to close still has something open.
pub fn app_has_windows(app: &lamhix_core::AppEntry, pids: &[u32]) -> bool {
    #[cfg(target_os = "windows")]
    return crate::win_apps::has_windows(app, pids);
    #[cfg(all(unix, not(target_os = "macos")))]
    return !pids.is_empty() && !crate::linux_windows::windows_of(app).is_empty();
    // Quitting ends the whole app there, or it is waiting for your answer.
    #[cfg(target_os = "macos")]
    {
        let _ = app;
        !pids.is_empty()
    }
}

pub fn ask_to_close(app: &lamhix_core::AppEntry, pids: &[u32]) {
    #[cfg(target_os = "windows")]
    crate::win_apps::ask_to_close(app, pids);
    #[cfg(target_os = "macos")]
    crate::mac_apps::ask_to_quit(pids);
    #[cfg(all(unix, not(target_os = "macos")))]
    for window in crate::linux_windows::windows_of(app) {
        crate::linux_windows::close(window.id);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (app, pids);
}

/// End processes without asking them.
pub fn end_processes(pids: &[u32]) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return crate::mac_apps::end(pids);
    #[cfg(not(target_os = "macos"))]
    lamhix_core::processes::kill(pids)
}

pub fn can_run_as_admin(app: &lamhix_core::AppEntry) -> bool {
    #[cfg(target_os = "windows")]
    return crate::win_apps::can_run_as_admin(app);
    #[cfg(not(target_os = "windows"))]
    {
        let _ = app;
        false
    }
}

pub fn run_as_admin(app: &lamhix_core::AppEntry) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    return crate::win_apps::run_as_admin(app);
    #[cfg(not(target_os = "windows"))]
    anyhow::bail!("{} can't be run as administrator here", app.name)
}

/// How to uninstall an app, where that is certain.
pub fn uninstaller(app: &lamhix_core::AppEntry) -> Option<lamhix_core::uninstall::Uninstall> {
    #[cfg(target_os = "windows")]
    return crate::win_apps::uninstaller(app);
    #[cfg(target_os = "macos")]
    return crate::mac_apps::uninstaller(app);
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = app;
        None
    }
}

pub fn start_uninstaller(file: &str, arguments: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    return crate::win_apps::start_uninstaller(file, arguments);
    #[cfg(not(target_os = "windows"))]
    anyhow::bail!("{file} {arguments} is for Windows")
}

pub fn remove_package(full_name: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    return crate::win_apps::remove_package(full_name);
    #[cfg(not(target_os = "windows"))]
    anyhow::bail!("{full_name} is for Windows")
}

pub fn move_to_trash(path: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    return crate::mac_apps::move_to_trash(path);
    #[cfg(not(target_os = "macos"))]
    anyhow::bail!("{path} can't be moved to the Trash here")
}

#[cfg(target_os = "windows")]
pub use windows_impl::program_of;

/// Bring a window from [`list_windows`] to the front, restoring it if minimised.
pub fn focus_window(id: u64) {
    #[cfg(target_os = "windows")]
    windows_impl::focus_window(id);
    #[cfg(target_os = "macos")]
    crate::mac_windows::focus(id);
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::linux_windows::focus(id);
}

/// Ask a window to close (like clicking its close button).
pub fn close_window(id: u64) {
    #[cfg(target_os = "windows")]
    windows_impl::close_window(id);
    #[cfg(target_os = "macos")]
    crate::mac_windows::close(id);
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::linux_windows::close(id);
}

/// Note the window in front now as the one that [`move_windows`](crate::move_windows) places (for
/// its own hotkey, which doesn't show Lamhix).
pub fn remember_front_window() {
    #[cfg(target_os = "windows")]
    windows_impl::remember_front_window();
    #[cfg(target_os = "macos")]
    crate::mac_windows::remember_front();
}

/// Whether Ctrl, Alt, Shift or Win/Cmd is down: a hotkey's own keys still are when it
/// fires, and would turn a key sent to an app into another shortcut.
pub fn modifiers_held() -> bool {
    #[cfg(target_os = "windows")]
    return windows_impl::modifiers_held();
    #[cfg(target_os = "macos")]
    return mac_keys::modifiers_held();
    #[cfg(all(unix, not(target_os = "macos")))]
    false
}

/// How many pixels of the system are one of a usual screen, at a point of it.
pub fn display_scale(at: (i32, i32)) -> f32 {
    #[cfg(target_os = "windows")]
    return windows_impl::display_scale(at);
    #[cfg(not(target_os = "windows"))]
    {
        // X has one scale for everything, and macOS counts in points.
        let _ = at;
        #[cfg(target_os = "macos")]
        return 1.;
        #[cfg(not(target_os = "macos"))]
        return crate::linux_windows::scale();
    }
}

/// Have clicks go to what is behind a window of ours.
pub fn let_mouse_through(window: &Window) {
    #[cfg(target_os = "windows")]
    windows_impl::let_mouse_through(window);
    #[cfg(target_os = "macos")]
    crate::mac_mouse::let_mouse_through(window);
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::x11_mouse::shape(window, None);
}

#[cfg(target_os = "windows")]
pub use windows_impl::previous_window;

/// The display under the mouse pointer, where Lamhix opens: the screen
/// you are working on rather than always the main one. `None` where the pointer can't be
/// read (Wayland hides it), which means the primary display.
pub fn display_under_pointer() -> Option<gpui::DisplayId> {
    #[cfg(target_os = "windows")]
    return windows_impl::display_under_pointer();
    #[cfg(target_os = "macos")]
    return mac_display::under_pointer();
    #[cfg(all(unix, not(target_os = "macos")))]
    return None;
}

/// How often a mouse button went down anywhere since the user signed in, and where the
/// pointer is, in global points.
#[cfg(target_os = "macos")]
pub fn mouse() -> (u32, Option<(f64, f64)>) {
    (mac_display::presses(), mac_display::pointer())
}

/// Where `display` starts in global coordinates, for the "window at" log line: GPUI gives
/// macOS window bounds relative to their display, the test scripts capture the screen in
/// global points. Windows bounds are global already.
pub fn display_origin(display: Option<gpui::DisplayId>) -> (f32, f32) {
    #[cfg(target_os = "macos")]
    if let Some(display) = display {
        return mac_display::origin(display);
    }
    let _ = display;
    (0., 0.)
}

#[cfg(target_os = "macos")]
mod mac_keys {
    //! Cmd+V sent to the system as a key press, as the keyboard would. Only Accessibility is
    //! needed; going through System Events (osascript) also needed Automation, which macOS
    //! rarely asks a background app for, so pasting failed with Accessibility allowed.

    use std::ffi::c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventSourceCreate(state: i32) -> *mut c_void;
        fn CGEventCreateKeyboardEvent(source: *mut c_void, key: u16, down: bool) -> *mut c_void;
        fn CGEventSetFlags(event: *mut c_void, flags: u64);
        fn CGEventPost(tap: u32, event: *mut c_void);
        fn CGEventSourceFlagsState(state: i32) -> u64;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> bool;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// kVK_ANSI_V: the V key's position; with Command held, macOS reads it as Cmd+V in
    /// non-Latin layouts too.
    const KEY_V: u16 = 9;
    const KEY_C: u16 = 8;
    const FLAG_COMMAND: u64 = 1 << 20;
    /// Shift, Control, Option and Command.
    const FLAGS_ANY: u64 = (1 << 17) | (1 << 18) | (1 << 19) | FLAG_COMMAND;
    const HID_EVENT_TAP: u32 = 0;
    const HID_SYSTEM_STATE: i32 = 1;

    /// Whether Lamhix is allowed on `super::access_page`.
    pub fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() }
    }

    pub fn modifiers_held() -> bool {
        // SAFETY: reads the keyboard's state, no pointers involved.
        unsafe { CGEventSourceFlagsState(HID_SYSTEM_STATE) & FLAGS_ANY != 0 }
    }

    pub fn paste() {
        // Without the permission the key press would vanish without a word.
        if !unsafe { AXIsProcessTrusted() } {
            log::warn!("could not paste: Accessibility is not allowed for Lamhix");
            super::notify(
                "Lamhix can't paste yet".into(),
                format!(
                    "{} The text is on the clipboard: press Cmd+V.",
                    super::how_to_allow()
                ),
            );
            return;
        }
        command(KEY_V);
    }

    pub fn copy() {
        if trusted() {
            command(KEY_C);
        } else {
            log::warn!("could not copy: Accessibility is not allowed for Lamhix");
            super::notify(
                "Lamhix can't read the selection yet".into(),
                super::how_to_allow(),
            );
        }
    }

    /// Press Command and a key.
    fn command(key: u16) {
        unsafe {
            let source = CGEventSourceCreate(HID_SYSTEM_STATE);
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, key, down);
                if event.is_null() {
                    log::warn!("could not press a key: no key event");
                    break;
                }
                CGEventSetFlags(event, FLAG_COMMAND);
                CGEventPost(HID_EVENT_TAP, event);
                CFRelease(event);
            }
            if !source.is_null() {
                CFRelease(source);
            }
        }
    }
}

#[cfg(target_os = "macos")]
mod mac_display {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *mut c_void;
        fn CGEventGetLocation(event: *mut c_void) -> CGPoint;
        fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
        fn CGGetDisplaysWithPoint(
            point: CGPoint,
            max_displays: u32,
            displays: *mut u32,
            matching: *mut u32,
        ) -> i32;
        fn CGDisplayBounds(display: u32) -> CGRect;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(object: *const c_void);
    }

    /// The left, right and other buttons.
    pub fn presses() -> u32 {
        const SESSION: i32 = 0;
        const DOWN: [u32; 3] = [1, 3, 25];
        // SAFETY: only reads a counter, which needs no permission.
        DOWN.into_iter().fold(0, |all, kind| {
            all.wrapping_add(unsafe { CGEventSourceCounterForEventType(SESSION, kind) })
        })
    }

    /// In global display coordinates: the top left of the main display is 0, 0.
    pub fn pointer() -> Option<(f64, f64)> {
        location().map(|point| (point.x, point.y))
    }

    fn location() -> Option<CGPoint> {
        // SAFETY: a null source makes a fresh event whose location is the pointer; it is
        // released once read.
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return None;
            }
            let point = CGEventGetLocation(event);
            CFRelease(event);
            Some(point)
        }
    }

    /// GPUI's display ids on macOS are CoreGraphics display ids.
    pub fn under_pointer() -> Option<gpui::DisplayId> {
        let point = location()?;
        // SAFETY: the display list has room for the one display asked for.
        unsafe {
            let (mut display, mut count) = (0u32, 0u32);
            (CGGetDisplaysWithPoint(point, 1, &mut display, &mut count) == 0 && count == 1)
                .then(|| gpui::DisplayId::new(display as u64))
        }
    }

    pub fn origin(display: gpui::DisplayId) -> (f32, f32) {
        // SAFETY: plain lookup by id; an unknown id gives an empty rectangle.
        let bounds = unsafe { CGDisplayBounds(u64::from(display) as u32) };
        (bounds.origin.x as f32, bounds.origin.y as f32)
    }
}

/// Whether this is a Wayland desktop, which keeps more from apps than X11 does.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn on_wayland() -> bool {
    cfg!(target_os = "linux")
        && std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
}

/// A system notification, on its own thread so it never holds up the UI.
pub fn notify(title: String, body: String) {
    std::thread::spawn(move || {
        // macOS: not through notify-rust. Its mac-notification-sys passes Lamhix off as
        // Finder (a bare binary has no bundle identifier of its own), and after that the
        // next time Lamhix shows itself it does not come to the front: keys keep going to
        // the app you were in. osascript posts it from its own process instead. The title
        // and body go in as arguments, so no quoting can break the script.
        #[cfg(target_os = "macos")]
        let result = std::process::Command::new("osascript")
            .args([
                "-e",
                "on run argv",
                "-e",
                "display notification (item 2 of argv) with title (item 1 of argv) sound name \"default\"",
                "-e",
                "end run",
                &title,
                &body,
            ])
            .status()
            .map_err(|err| err.to_string())
            .and_then(|status| {
                status
                    .success()
                    .then_some(())
                    .ok_or_else(|| format!("osascript exited with {status}"))
            });
        #[cfg(not(target_os = "macos"))]
        let result = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .appname("Lamhix")
            .show()
            .map(drop)
            .map_err(|err| err.to_string());
        if let Err(err) = result {
            log::warn!("could not show the notification: {err}");
        }
    });
}

/// Whether the keys of the last [`paste_keystroke`] were pressed; `None` while a desktop
/// asks the user whether they may be.
pub fn pasted() -> Option<bool> {
    #[cfg(target_os = "linux")]
    if on_wayland() {
        return crate::wayland_paste::pasted();
    }
    Some(true)
}

/// Press the paste shortcut in whatever app is in front (after Lamhix hides).
/// macOS needs Accessibility permission for this, X11 `xdotool`, and Wayland what
/// `wayland_paste` says; without them the text is still on the clipboard.
pub fn paste_keystroke() {
    #[cfg(target_os = "windows")]
    windows_impl::paste_keystroke();
    #[cfg(target_os = "macos")]
    mac_keys::paste();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        #[cfg(target_os = "linux")]
        if on_wayland() {
            return crate::wayland_paste::paste();
        }
        std::thread::spawn(|| {
            use lamhix_core::{Start as _, linux_apps::PasteKeys};
            let keys = match crate::linux_windows::paste_keys() {
                PasteKeys::CtrlV => "ctrl+v",
                PasteKeys::CtrlShiftV => "ctrl+shift+v",
                PasteKeys::CtrlAltV => "ctrl+alt+v",
            };
            log::info!("pasting with {keys}");
            let mut xdotool = std::process::Command::new("xdotool");
            if let Err(err) = xdotool.args(["key", "--clearmodifiers", keys]).start() {
                log::warn!("could not paste (xdotool missing?): {err}");
            }
        });
    }
}

/// Press the copy shortcut in the app in front. For text Linux has [`primary_selection`]
/// instead.
pub fn copy_keystroke() {
    #[cfg(target_os = "linux")]
    if on_wayland() {
        return crate::wayland_paste::copy();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        use lamhix_core::Start as _;
        let mut xdotool = std::process::Command::new("xdotool");
        if let Err(err) = xdotool.args(["key", "--clearmodifiers", "ctrl+c"]).start() {
            log::warn!("could not copy (xdotool missing?): {err}");
        }
    }
    #[cfg(target_os = "windows")]
    windows_impl::copy_keystroke();
    #[cfg(target_os = "macos")]
    mac_keys::copy();
}

/// The text selected in the app in front, on X11 and Wayland (needs `xclip`, `xsel` or
/// `wl-paste`). `None` elsewhere.
pub fn primary_selection() -> Option<String> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let tools: &[(&str, &[&str])] = if on_wayland() {
            &[("wl-paste", &["--primary", "--no-newline"])]
        } else {
            &[
                ("xclip", &["-o", "-selection", "primary"]),
                ("xsel", &["-o", "-p"]),
            ]
        };
        for (program, args) in tools {
            match std::process::Command::new(program).args(*args).output() {
                Ok(output) => {
                    let text = String::from_utf8_lossy(&output.stdout).into_owned();
                    return (output.status.success() && !text.is_empty()).then_some(text);
                }
                Err(err) => log::warn!("could not read the selection ({program}): {err}"),
            }
        }
    }
    None
}

/// Whether the app in front is a terminal, where the copy shortcut without a selection
/// stops the running program, and text can't be replaced anyway. Not known on macOS.
pub fn terminal_in_front() -> bool {
    #[cfg(target_os = "windows")]
    return windows_impl::terminal_in_front();
    #[cfg(target_os = "macos")]
    return false;
    #[cfg(all(unix, not(target_os = "macos")))]
    return crate::linux_windows::paste_keys() != lamhix_core::linux_apps::PasteKeys::CtrlV;
}

/// The languages the system is shown in, by code and in the user's order, among whatever
/// else ("ar-JO en-US"). Runs a program on macOS, so call it off the UI thread.
pub fn system_languages() -> String {
    #[cfg(target_os = "windows")]
    return windows_impl::system_languages();
    #[cfg(target_os = "macos")]
    return std::process::Command::new("defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    #[cfg(all(unix, not(target_os = "macos")))]
    ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"]
        .map(|name| std::env::var(name).unwrap_or_default())
        .join(" ")
}

/// What the system says about the keyboards the user has, in their order: English names of
/// their languages, among whatever else. Empty when it can't tell. Runs a program on macOS
/// and Linux, so call it off the UI thread.
pub fn keyboards_installed() -> String {
    #[cfg(target_os = "windows")]
    return windows_impl::keyboards_installed();
    #[cfg(target_os = "macos")]
    return std::process::Command::new("defaults")
        .args(["read", "com.apple.HIToolbox", "AppleEnabledInputSources"])
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let ask = |program: &str, args: &[&str]| {
            std::process::Command::new(program)
                .args(args)
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                .unwrap_or_default()
        };
        let layouts = ask(
            "gsettings",
            &["get", "org.gnome.desktop.input-sources", "sources"],
        ) + &ask("setxkbmap", &["-query"]);
        lamhix_core::lang::get().names_of(&layouts)
    }
}

/// What was on the clipboard, to put back after using it for something else.
pub enum SavedClipboard {
    /// Every format as the apps wrote it, so files and formatted text survive.
    #[cfg(target_os = "windows")]
    Raw(windows_impl::RawClipboard),
    #[cfg(not(target_os = "windows"))]
    Item(Option<gpui::ClipboardItem>),
}

pub fn save_clipboard(cx: &mut App) -> SavedClipboard {
    #[cfg(target_os = "windows")]
    {
        let _ = cx;
        SavedClipboard::Raw(windows_impl::save_clipboard())
    }
    #[cfg(not(target_os = "windows"))]
    SavedClipboard::Item(cx.read_from_clipboard())
}

pub fn restore_clipboard(saved: SavedClipboard, cx: &mut App) {
    match saved {
        #[cfg(target_os = "windows")]
        SavedClipboard::Raw(raw) => {
            let _ = cx;
            windows_impl::restore_clipboard(raw);
        }
        #[cfg(not(target_os = "windows"))]
        SavedClipboard::Item(Some(item)) => cx.write_to_clipboard(item),
        #[cfg(not(target_os = "windows"))]
        SavedClipboard::Item(None) => {}
    }
}

/// Put text on the clipboard while Lamhix is closed. Wayland takes that only from the window
/// with the keyboard, or from a clipboard tool.
pub fn copy_text(text: String, cx: &mut App) {
    #[cfg(all(unix, not(target_os = "macos")))]
    if on_wayland() {
        match wl_copy(&text) {
            Ok(()) => return,
            Err(err) => log::warn!("wl-copy (of wl-clipboard) is needed to copy here: {err:#}"),
        }
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
}

#[cfg(all(unix, not(target_os = "macos")))]
fn wl_copy(text: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    use std::process::{Command, Stdio};
    // It stays behind to hand the text out, and holds what it has open.
    let mut tool = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    if let Some(mut input) = tool.stdin.take() {
        input.write_all(text.as_bytes())?;
    }
    anyhow::ensure!(tool.wait()?.success(), "it failed");
    Ok(())
}

/// A picture of a display: BGRA, from the top.
#[cfg(target_os = "windows")]
pub struct Picture {
    pub pixels: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[cfg(target_os = "windows")]
impl Picture {
    pub fn into_image(self) -> anyhow::Result<image::RgbaImage> {
        let mut pixels = self.pixels;
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        image::RgbaImage::from_raw(self.width, self.height, pixels)
            .ok_or_else(|| anyhow::anyhow!("no picture"))
    }

    /// A part of it, cut to what there is.
    pub fn part(&self, left: u32, top: u32, width: u32, height: u32) -> Self {
        let (left, top) = (left.min(self.width), top.min(self.height));
        let width = width.min(self.width - left);
        let height = height.min(self.height - top);
        let pixels = (top..top + height)
            .flat_map(|y| {
                let start = (y as usize * self.width as usize + left as usize) * 4;
                &self.pixels[start..start + width as usize * 4]
            })
            .copied()
            .collect();
        Self {
            pixels,
            width,
            height,
        }
    }
}

/// What is on a display now.
#[cfg(target_os = "windows")]
pub fn capture_display(display: gpui::DisplayId) -> anyhow::Result<Picture> {
    windows_impl::capture_display(display)
}

/// Put a picture on the clipboard, as PNG and as the bitmap older apps look for.
#[cfg(target_os = "windows")]
pub fn write_image(png: &[u8], dib: &[u8]) {
    windows_impl::write_image(png, dib);
}

/// Put files on the clipboard, as copying them in the file manager does. Linux gets their
/// paths as text (GPUI has no file copies there).
pub fn write_files(files: &[String], cx: &mut App) {
    #[cfg(target_os = "windows")]
    {
        let _ = cx;
        windows_impl::write_files(files);
    }
    #[cfg(target_os = "macos")]
    cx.write_to_clipboard(gpui::ClipboardItem {
        entries: vec![gpui::ClipboardEntry::ExternalPaths(gpui::ExternalPaths(
            files.iter().map(std::path::PathBuf::from).collect(),
        ))],
    });
    #[cfg(all(unix, not(target_os = "macos")))]
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(files.join("\n")));
}

/// Files that a file manager copied: GPUI has only their names as text on Linux.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn copied_files() -> Option<Vec<std::path::PathBuf>> {
    let mut ask = if on_wayland() {
        let mut ask = std::process::Command::new("wl-paste");
        ask.args(["--no-newline", "--type", "text/uri-list"]);
        ask
    } else {
        let mut ask = std::process::Command::new("xclip");
        ask.args(["-o", "-selection", "clipboard", "-t", "text/uri-list"]);
        ask
    };
    let told = ask.output().ok().filter(|told| told.status.success())?;
    let files = lamhix_core::convert::paths(&String::from_utf8_lossy(&told.stdout));
    (!files.is_empty()).then_some(files)
}

/// Copy `files` as a file manager does, so that one can paste them. False where the tool
/// for it is missing.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn copy_as_files(files: &[String]) -> bool {
    use std::io::Write as _;
    let mut tell = if on_wayland() {
        let mut tell = std::process::Command::new("wl-copy");
        tell.args(["--type", "text/uri-list"]);
        tell
    } else {
        let mut tell = std::process::Command::new("xclip");
        tell.args(["-i", "-selection", "clipboard", "-t", "text/uri-list"]);
        tell
    };
    let list = lamhix_core::convert::uris(files);
    let started = tell
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    // It stays behind to hand them over.
    started.is_ok_and(|mut tool| {
        let told = tool.stdin.take();
        let told = told.is_some_and(|mut told| told.write_all(list.as_bytes()).is_ok());
        std::thread::spawn(move || tool.wait());
        told
    })
}

/// Whether Lamhix may send key presses to other apps: macOS asks for Accessibility (for
/// pasting and snippet keywords); other systems need no permission.
pub fn accessibility_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return mac_keys::trusted();
    #[cfg(not(target_os = "macos"))]
    true
}

/// What the page of System Settings is called where macOS allows that.
pub fn access_page() -> &'static str {
    #[cfg(target_os = "macos")]
    return lamhix_core::system_settings::access_page(&macos_version());
    #[cfg(not(target_os = "macos"))]
    lamhix_core::system_settings::access_page("")
}

/// Where to allow Lamhix, for a message that says something didn't work without it.
pub fn how_to_allow() -> String {
    format!(
        "Allow Lamhix in System Settings > Privacy & Security > {}.",
        access_page()
    )
}

/// Such as "27.1", or nothing if macOS doesn't say.
#[cfg(target_os = "macos")]
fn macos_version() -> String {
    unsafe extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            old: *mut std::ffi::c_void,
            old_len: *mut usize,
            new: *mut std::ffi::c_void,
            new_len: usize,
        ) -> i32;
    }
    let mut version = [0u8; 32];
    let mut len = version.len();
    // SAFETY: macOS writes at most `len` bytes into `version`, and how many into `len`.
    let failed = unsafe {
        sysctlbyname(
            c"kern.osproductversion".as_ptr(),
            version.as_mut_ptr().cast(),
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if failed != 0 {
        return String::new();
    }
    String::from_utf8_lossy(&version[..len])
        .trim_end_matches('\0')
        .to_string()
}

/// `access_page` in System Settings, on macOS. The link has its first name still.
pub const ACCESSIBILITY_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// What Lamhix needs before it sees other apps' windows here, as a row to choose; `None`
/// where nothing is missing.
pub fn needed_for_windows() -> Option<lamhix_core::items::Item> {
    use lamhix_core::items::{Action, Item};
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(missing) = crate::linux_windows::gnome::missing() {
        use crate::linux_windows::gnome::Missing;
        let (title, text) = match missing {
            Missing::Extension => (
                "Allow Lamhix to see your windows",
                "Adds a small extension to GNOME, which works from your next sign-in",
            ),
            Missing::SignIn => (
                "Sign out and in again to see your windows here",
                "GNOME's extension for Lamhix is there, and starts then",
            ),
        };
        let action = Action::Run(lamhix_core::commands::Command::AllowWindows);
        let item = Item::new("allow:windows", title, action);
        return Some(item.subtitle(text).kind("Settings"));
    }
    (!accessibility_allowed()).then(|| {
        Item::new(
            "allow:accessibility",
            "Allow Lamhix to see your windows",
            Action::Open(ACCESSIBILITY_SETTINGS.into()),
        )
        .subtitle(format!(
            "System Settings > Privacy & Security > {}",
            access_page()
        ))
        .kind("Settings")
    })
}

/// Have the desktop let Lamhix see windows, where that takes an extension.
pub fn allow_windows() {
    #[cfg(all(unix, not(target_os = "macos")))]
    std::thread::spawn(|| match crate::linux_windows::gnome::install() {
        Ok(()) => notify(
            "Sign out and in again".into(),
            "Then Lamhix can switch between your windows and move them.".into(),
        ),
        Err(err) => {
            log::warn!("could not install GNOME's extension: {err:#}");
            notify("Could not add the extension".into(), format!("{err:#}"));
        }
    });
}

/// Keyboard in System Settings, on macOS. Its shortcuts are behind a button there.
pub const KEYBOARD_SETTINGS: &str =
    "x-apple.systempreferences:com.apple.Keyboard-Settings.extension";

/// Open one of these pages of System Settings (macOS only).
pub fn open_settings_page(page: &str) {
    use lamhix_core::Start as _;
    if cfg!(target_os = "macos")
        && let Err(err) = std::process::Command::new("open").arg(page).start()
    {
        log::warn!("could not open {page}: {err}");
    }
}

/// Hand the memory Lamhix isn't touching back to the system while it waits in the
/// background. The pages stay on the system's standby list, so the next show reads them
/// back in a few microseconds each; Task Manager's figure drops to a few MB. Windows only.
pub fn trim_memory() {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
        if let Err(err) = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) {
            log::warn!("could not trim memory: {err}");
        }
    }
}

/// The main screen's scale (1.5 for 150 %), before any window exists. Elsewhere than
/// Windows it isn't asked yet: 2, so icons stay sharp on Retina and HiDPI screens.
pub fn screen_scale() -> f32 {
    #[cfg(target_os = "windows")]
    return unsafe { windows::Win32::UI::HiDpi::GetDpiForSystem() } as f32 / 96.;
    #[cfg(not(target_os = "windows"))]
    2.
}

/// Changes whenever the clipboard does, where the system offers that cheaply (Windows, macOS
/// and most Wayland desktops); `None` means "unknown, read it and compare".
pub fn clipboard_token() -> Option<u32> {
    #[cfg(target_os = "windows")]
    return Some(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() });
    #[cfg(target_os = "macos")]
    return mac_pasteboard::change_count();
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::wayland_clipboard::token()
}

/// What another app copied. With no window in front only [`crate::wayland_clipboard`] can
/// read it on Wayland.
pub fn read_copied(cx: &gpui::App) -> Option<gpui::ClipboardItem> {
    #[cfg(all(unix, not(target_os = "macos")))]
    if crate::wayland_clipboard::token().is_some() {
        return crate::wayland_clipboard::read();
    }
    cx.read_from_clipboard()
}

#[cfg(target_os = "macos")]
mod mac_pasteboard {
    use crate::objc::{Pool, class, items, send, text};

    /// `[[NSPasteboard generalPasteboard] changeCount]`: goes up with every copy.
    pub fn change_count() -> Option<u32> {
        // SAFETY: both methods take no arguments and return a pointer and an NSInteger.
        unsafe {
            let board = send(class(c"NSPasteboard"), c"generalPasteboard", 0);
            (!board.is_null()).then(|| send(board, c"changeCount", 0) as usize as u32)
        }
    }

    /// Whether what is on it is marked as secret or not a copy the user made
    /// (nspasteboard.org; password managers and browsers follow it).
    pub fn is_private() -> bool {
        const MARKS: [&str; 3] = [
            "org.nspasteboard.ConcealedType",
            "org.nspasteboard.TransientType",
            "org.nspasteboard.AutoGeneratedType",
        ];
        let _pool = Pool::new();
        // SAFETY: `types` returns an NSArray of NSString, or null.
        unsafe {
            let board = send(class(c"NSPasteboard"), c"generalPasteboard", 0);
            items(send(board, c"types", 0))
                .into_iter()
                .any(|kind| MARKS.contains(&text(kind).as_str()))
        }
    }

    /// The app in front, by name and by its file's name.
    pub fn front_app() -> Vec<String> {
        let _pool = Pool::new();
        // SAFETY: an NSRunningApplication or null, whose properties are strings and a URL.
        unsafe {
            let app = send(crate::mac_windows::workspace(), c"frontmostApplication", 0);
            let path = text(send(send(app, c"bundleURL", 0), c"path", 0));
            let file = path.rsplit('/').next().unwrap_or_default();
            vec![
                text(send(app, c"localizedName", 0)),
                file.trim_end_matches(".app").to_string(),
            ]
        }
    }
}

/// Whether the app that copied asked clipboard tools not to keep it (password managers do).
pub fn clipboard_is_private() -> bool {
    #[cfg(target_os = "windows")]
    return windows_impl::clipboard_is_private();
    #[cfg(target_os = "macos")]
    return mac_pasteboard::is_private();
    #[cfg(all(unix, not(target_os = "macos")))]
    crate::wayland_clipboard::is_private()
}

/// Whether the app that copied asked for it not to leave this computer.
pub fn clipboard_stays_here() -> bool {
    #[cfg(target_os = "windows")]
    return windows_impl::clipboard_stays_here();
    #[cfg(not(target_os = "windows"))]
    false
}

/// The app that copied what is on the clipboard, by the names it may go by. Empty where
/// that can't be told.
pub fn clipboard_source() -> Vec<String> {
    #[cfg(target_os = "windows")]
    return windows_impl::clipboard_source();
    #[cfg(target_os = "macos")]
    return mac_pasteboard::front_app();
    #[cfg(all(unix, not(target_os = "macos")))]
    Vec::new()
}

/// What this computer is called, to tell it from others.
pub fn computer_name() -> String {
    #[cfg(target_os = "windows")]
    let name = std::env::var("COMPUTERNAME").ok();
    // "Sam's MacBook Pro", as in System Settings; the network's name is "Sams-MacBook-Pro".
    #[cfg(target_os = "macos")]
    let name = std::process::Command::new("/usr/sbin/scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .map(|out| String::from_utf8_lossy(&out.stdout).into_owned());
    #[cfg(all(unix, not(target_os = "macos")))]
    let name = std::fs::read_to_string("/etc/hostname").ok();
    name.map(|name| name.trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "Computer".into())
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use gpui::Window;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Graphics::Dwm::{
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        SW_HIDE, SW_SHOW, SetForegroundWindow, ShowWindow,
    };

    /// GPUI's display ids on Windows are monitor handles.
    pub fn display_under_pointer() -> Option<gpui::DisplayId> {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
        use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
        let mut point = POINT::default();
        // SAFETY: plain Win32 calls with a valid out pointer.
        unsafe {
            GetCursorPos(&mut point).ok()?;
            let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
            (!monitor.is_invalid()).then(|| gpui::DisplayId::new(monitor.0 as u64))
        }
    }

    pub fn capture_display(display: gpui::DisplayId) -> anyhow::Result<super::Picture> {
        use windows::Win32::Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap,
            CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits,
            GetMonitorInfoW, HMONITOR, MONITORINFO, ReleaseDC, SRCCOPY, SelectObject,
        };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = HMONITOR(u64::from(display) as *mut _);
        // SAFETY: an unknown monitor is reported, not followed.
        let known = unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool();
        anyhow::ensure!(known, "the display is gone");
        let area = info.rcMonitor;
        let (width, height) = (area.right - area.left, area.bottom - area.top);
        let mut pixels = vec![0u8; width as usize * height as usize * 4];
        // SAFETY: everything created here is freed here, and `pixels` has room for the rows
        // asked for: 32 bits a pixel need no padding.
        let copied = unsafe {
            let screen = GetDC(None);
            let memory = CreateCompatibleDC(Some(screen));
            let bitmap = CreateCompatibleBitmap(screen, width, height);
            let before = SelectObject(memory, bitmap.into());
            let drawn = BitBlt(
                memory,
                0,
                0,
                width,
                height,
                Some(screen),
                area.left,
                area.top,
                SRCCOPY,
            );
            SelectObject(memory, before);
            let mut header = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    // Negative: rows from the top.
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let rows = GetDIBits(
                memory,
                bitmap,
                0,
                height as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut header,
                DIB_RGB_COLORS,
            );
            let _ = DeleteObject(bitmap.into());
            let _ = DeleteDC(memory);
            ReleaseDC(None, screen);
            drawn.is_ok() && rows == height
        };
        anyhow::ensure!(copied, "Windows did not give a picture of the screen");
        // The fourth byte means nothing to GDI; to us it is how solid the pixel is.
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(super::Picture {
            pixels,
            width: width as u32,
            height: height as u32,
        })
    }

    fn hwnd(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }

    /// The window that was in front when Lamhix last showed (for layouts).
    static PREVIOUS: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

    pub fn set_visible(window: &Window, visible: bool) {
        let Some(hwnd) = hwnd(window) else { return };
        unsafe {
            if visible {
                let front = windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
                if front != hwnd {
                    remember_front_window();
                }
                let _ = ShowWindow(hwnd, SW_SHOW);
                // Allowed: we just received the hotkey, the user's latest input.
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    pub fn remember_front_window() {
        let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        if !front.0.is_null() {
            PREVIOUS.store(front.0 as isize, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub fn modifiers_held() -> bool {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
        };
        [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN]
            .iter()
            .any(|key| unsafe { GetAsyncKeyState(key.0 as i32) } < 0)
    }

    pub fn list_windows() -> Vec<lamhix_core::open_windows::OpenWindow> {
        use windows::Win32::Foundation::LPARAM;
        use windows::Win32::UI::WindowsAndMessaging::EnumWindows;
        use windows::core::BOOL;

        unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let found = unsafe { &mut *(lparam.0 as *mut Vec<HWND>) };
            found.push(hwnd);
            true.into()
        }

        let mut handles: Vec<HWND> = Vec::new();
        // EnumWindows walks top-level windows in z-order: front-most first.
        let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as isize)) };
        let own = std::process::id();
        handles
            .into_iter()
            .filter_map(|hwnd| switchable(hwnd, own))
            .collect()
    }

    /// The window as a switcher entry, if it is one a user would switch to.
    fn switchable(hwnd: HWND, own_pid: u32) -> Option<lamhix_core::open_windows::OpenWindow> {
        use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
        use windows::Win32::UI::WindowsAndMessaging::{
            GW_OWNER, GWL_EXSTYLE, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
            GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
        };
        unsafe {
            if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok() {
                return None;
            }
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
            if ex_style & WS_EX_TOOLWINDOW.0 != 0 {
                return None;
            }
            // Cloaked: on another virtual desktop, or a suspended Store app.
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut _ as *mut _,
                size_of::<u32>() as u32,
            );
            if cloaked != 0 {
                return None;
            }
            let length = GetWindowTextLengthW(hwnd);
            if length <= 0 {
                return None;
            }
            let mut buffer = vec![0u16; length as usize + 1];
            let copied = GetWindowTextW(hwnd, &mut buffer);
            let title = String::from_utf16_lossy(&buffer[..copied.max(0) as usize]);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == own_pid || title.trim().is_empty() {
                return None;
            }
            Some(lamhix_core::open_windows::OpenWindow {
                id: hwnd.0 as usize as u64,
                title,
                app: process_name(pid).unwrap_or_default(),
            })
        }
    }

    /// The executable's name without extension ("Code", "firefox").
    fn process_name(pid: u32) -> Option<String> {
        let path = program_of(pid)?;
        let stem = std::path::Path::new(&path)
            .file_stem()?
            .to_string_lossy()
            .into_owned();
        Some(match stem.as_str() {
            "ApplicationFrameHost" => "App".into(),
            _ => stem,
        })
    }

    /// The file a process runs.
    pub fn program_of(pid: u32) -> Option<String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        };
        use windows::core::PWSTR;
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buffer = [0u16; 1024];
            let mut size = buffer.len() as u32;
            let ok = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut size,
            );
            let _ = CloseHandle(process);
            ok.ok()?;
            Some(String::from_utf16_lossy(&buffer[..size as usize]))
        }
    }

    pub fn focus_window(id: u64) {
        use windows::Win32::UI::WindowsAndMessaging::{IsIconic, SW_RESTORE};
        let hwnd = HWND(id as usize as *mut _);
        unsafe {
            if IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let _ = SetForegroundWindow(hwnd);
        }
    }

    pub fn close_window(id: u64) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
        let hwnd = HWND(id as usize as *mut _);
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }

    /// The window that was in front when Lamhix last showed.
    pub fn previous_window() -> HWND {
        HWND(PREVIOUS.load(std::sync::atomic::Ordering::Relaxed) as *mut _)
    }

    pub fn display_scale((x, y): (i32, i32)) -> f32 {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
        use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
        let (mut across, mut down) = (96, 96);
        // SAFETY: fills two numbers.
        unsafe {
            let monitor = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down);
        }
        across as f32 / 96.
    }

    /// Also takes the frame away that a window without one still has room for, so that it
    /// covers the whole display it is on.
    pub fn let_mouse_through(window: &Window) {
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GWL_STYLE, GetWindowLongPtrW, HWND_TOPMOST, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SetWindowLongPtrW, SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE,
            WS_EX_TRANSPARENT, WS_POPUP, WS_VISIBLE,
        };
        let Some(hwnd) = hwnd(window) else { return };
        // SAFETY: flags and the place of a window of ours; the struct says how long it is.
        unsafe {
            let flags = WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE;
            let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | flags.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
            let shown = GetWindowLongPtrW(hwnd, GWL_STYLE) & WS_VISIBLE.0 as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP.0 as isize | shown);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            if GetMonitorInfoW(monitor, &mut info).as_bool() {
                let all = info.rcMonitor;
                let _ = SetWindowPos(
                    hwnd,
                    Some(HWND_TOPMOST),
                    all.left,
                    all.top,
                    all.right - all.left,
                    all.bottom - all.top,
                    SWP_NOACTIVATE | SWP_FRAMECHANGED,
                );
            }
        }
    }

    pub fn paste_keystroke() {
        control(windows::Win32::UI::Input::KeyboardAndMouse::VK_V);
    }

    pub fn copy_keystroke() {
        control(windows::Win32::UI::Input::KeyboardAndMouse::VK_C);
    }

    pub fn terminal_in_front() -> bool {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetClassNameW, GetForegroundWindow, GetWindowThreadProcessId,
        };
        let front = unsafe { GetForegroundWindow() };
        // The console window that cmd and PowerShell run in, and Windows Terminal.
        let mut class = [0u16; 64];
        let length = unsafe { GetClassNameW(front, &mut class) }.max(0) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        if ["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&class.as_str()) {
            return true;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
        let name = process_name(pid).unwrap_or_default().to_lowercase();
        [
            "mintty",
            "alacritty",
            "wezterm-gui",
            "kitty",
            "putty",
            "hyper",
            "tabby",
        ]
        .contains(&name.as_str())
    }

    pub fn system_languages() -> String {
        use windows::Win32::Globalization::{GetUserPreferredUILanguages, MUI_LANGUAGE_NAME};
        use windows::core::PWSTR;
        let (mut count, mut length) = (0u32, 512u32);
        let mut names = [0u16; 512];
        // SAFETY: a buffer with its length. Names end with a zero each, and the list with one.
        let read = unsafe {
            GetUserPreferredUILanguages(
                MUI_LANGUAGE_NAME,
                &mut count,
                Some(PWSTR(names.as_mut_ptr())),
                &mut length,
            )
        };
        if read.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&names[..(length as usize).min(names.len())]).replace('\0', " ")
    }

    pub fn keyboards_installed() -> String {
        use windows::Win32::Globalization::{
            GetLocaleInfoEx, LCIDToLocaleName, LOCALE_SENGLISHLANGUAGENAME,
        };
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};
        use windows::core::PCWSTR;
        let mut layouts = [HKL::default(); 32];
        let count = unsafe { GetKeyboardLayoutList(Some(&mut layouts)) }.max(0) as usize;
        let names: Vec<String> = layouts[..count.min(layouts.len())]
            .iter()
            .filter_map(|layout| {
                // The low word of a layout is its language.
                let language = layout.0 as usize as u32 & 0xFFFF;
                let (mut locale, mut name) = ([0u16; 85], [0u16; 128]);
                // SAFETY: buffers with their lengths; the locale name comes back
                // null-terminated.
                let length = unsafe {
                    if LCIDToLocaleName(language, Some(&mut locale), 0) == 0 {
                        return None;
                    }
                    GetLocaleInfoEx(
                        PCWSTR(locale.as_ptr()),
                        LOCALE_SENGLISHLANGUAGENAME,
                        Some(&mut name),
                    )
                };
                (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
            })
            .collect();
        names.join(" ")
    }

    /// The clipboard's formats and their bytes.
    #[derive(Default)]
    pub struct RawClipboard(Vec<(u32, Vec<u8>)>);

    /// Past this, putting it back isn't worth the wait and memory.
    const MAX_SAVED: usize = 128 << 20;

    /// The clipboard, open until dropped.
    struct Open;
    impl Open {
        /// Another app may be using it: worth a few tries.
        fn new() -> Option<Self> {
            use windows::Win32::System::DataExchange::OpenClipboard;
            for _ in 0..10 {
                if unsafe { OpenClipboard(None) }.is_ok() {
                    return Some(Self);
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            log::warn!("the clipboard is in use by another app");
            None
        }
    }
    impl Drop for Open {
        fn drop(&mut self) {
            let _ = unsafe { windows::Win32::System::DataExchange::CloseClipboard() };
        }
    }

    pub fn save_clipboard() -> RawClipboard {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::DataExchange::{EnumClipboardFormats, GetClipboardData};
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        let mut saved = Vec::new();
        let mut total = 0;
        let Some(_open) = Open::new() else {
            return RawClipboard::default();
        };
        let marks = private_marks();
        let mut format = 0;
        // SAFETY: the clipboard is open; each handle is memory for the formats kept here,
        // and is only read, within its size, while locked.
        unsafe {
            loop {
                format = EnumClipboardFormats(format);
                if format == 0 {
                    break;
                }
                // Handles to drawing objects (bitmap, metafiles, palette, an app's own),
                // which Windows makes again from the other formats.
                if matches!(format, 2 | 3 | 9 | 14 | 0x80..=0x8F | 0x200..=0x3FF) {
                    continue;
                }
                // May have no content, but must be there again: the copy is still a secret.
                if marks.contains(&format) {
                    saved.push((format, Vec::new()));
                    continue;
                }
                let Ok(handle) = GetClipboardData(format) else {
                    continue;
                };
                let memory = HGLOBAL(handle.0);
                let size = GlobalSize(memory);
                total += size;
                if total > MAX_SAVED {
                    log::info!("the clipboard is too big to put back");
                    return RawClipboard::default();
                }
                let data = GlobalLock(memory);
                if data.is_null() {
                    continue;
                }
                saved.push((
                    format,
                    std::slice::from_raw_parts(data as *const u8, size).to_vec(),
                ));
                let _ = GlobalUnlock(memory);
            }
        }
        RawClipboard(saved)
    }

    pub fn restore_clipboard(saved: RawClipboard) {
        use windows::Win32::System::DataExchange::{EmptyClipboard, RegisterClipboardFormatW};
        use windows::core::w;
        if saved.0.is_empty() {
            return;
        }
        let Some(_open) = Open::new() else { return };
        unsafe {
            let _ = EmptyClipboard();
            for (format, data) in &saved.0 {
                put(*format, data);
            }
            // It is in the Win+V history already.
            put(
                RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")),
                &0u32.to_le_bytes(),
            );
        }
    }

    /// Replace the clipboard with these formats of one thing.
    fn write_formats(formats: &[(u32, &[u8])]) {
        let Some(_open) = Open::new() else { return };
        unsafe {
            let _ = windows::Win32::System::DataExchange::EmptyClipboard();
            for (format, data) in formats {
                put(*format, data);
            }
        }
    }

    const CF_DIB: u32 = 8;
    const CF_HDROP: u32 = 15;

    pub fn write_image(png: &[u8], dib: &[u8]) {
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        let png_format = unsafe { RegisterClipboardFormatW(windows::core::w!("PNG")) };
        write_formats(&[(png_format, png), (CF_DIB, dib)]);
    }

    pub fn write_files(files: &[String]) {
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        // DROPFILES: where the names start, a drop point (none), and that they are UTF-16;
        // then the names, each ended by a zero, and one more zero.
        let mut drop: Vec<u8> = Vec::new();
        for field in [20u32, 0, 0, 0, 1] {
            drop.extend(field.to_le_bytes());
        }
        for file in files {
            drop.extend(file.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        drop.extend([0, 0]);
        // Copy them, not move.
        let effect = unsafe { RegisterClipboardFormatW(windows::core::w!("Preferred DropEffect")) };
        write_formats(&[(CF_HDROP, &drop), (effect, &1u32.to_le_bytes())]);
    }

    /// Put one format on the clipboard, which is open and emptied by us.
    unsafe fn put(format: u32, data: &[u8]) {
        use windows::Win32::Foundation::{GlobalFree, HANDLE};
        use windows::Win32::System::DataExchange::SetClipboardData;
        use windows::Win32::System::Memory::{
            GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
        };
        // SAFETY: the copy fits the memory just made for it, which belongs to the
        // clipboard once it takes it and is freed here if it doesn't.
        unsafe {
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE, data.len().max(1)) else {
                return;
            };
            let target = GlobalLock(memory);
            if !target.is_null() {
                std::ptr::copy_nonoverlapping(data.as_ptr(), target as *mut u8, data.len());
                let _ = GlobalUnlock(memory);
                if SetClipboardData(format, Some(HANDLE(memory.0))).is_ok() {
                    return;
                }
            }
            let _ = GlobalFree(Some(memory));
        }
    }

    /// Press Ctrl and a key.
    fn control(letter: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
            SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_RMENU,
        };
        let key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                    ..Default::default()
                },
            },
        };
        // Release Alt first, in case the hotkey's Alt is still held.
        let inputs = [
            key(VK_LMENU, true),
            key(VK_RMENU, true),
            key(VK_CONTROL, false),
            key(letter, false),
            key(letter, true),
            key(VK_CONTROL, true),
        ];
        unsafe {
            SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }

    pub fn clipboard_is_private() -> bool {
        use windows::Win32::System::DataExchange::{
            IsClipboardFormatAvailable, RegisterClipboardFormatW,
        };
        use windows::core::w;
        let has = |format| unsafe { IsClipboardFormatAvailable(format).is_ok() };
        if private_marks().into_iter().any(has) {
            return true;
        }
        // Set to 0 by browsers for passwords and private windows. Not known: then it is.
        let kept = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
        has(kept) && Open::new().is_none_or(|_open| unsafe { number(kept) } == Some(0))
    }

    /// Formats that are only there to say so: set by password managers and other apps for
    /// secrets.
    fn private_marks() -> [u32; 2] {
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        use windows::core::w;
        // SAFETY: names that end in a zero.
        unsafe {
            [
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing")),
                RegisterClipboardFormatW(w!("Clipboard Viewer Ignore")),
            ]
        }
    }

    /// The bytes of one format, copied; `None` when it isn't there or isn't memory.
    ///
    /// # Safety
    /// The clipboard is open, and the format is one that is kept in memory.
    unsafe fn bytes(format: u32) -> Option<Vec<u8>> {
        use windows::Win32::Foundation::HGLOBAL;
        use windows::Win32::System::DataExchange::GetClipboardData;
        use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
        // SAFETY: read within its size while locked.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(memory);
            let data = GlobalLock(memory);
            if data.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(data as *const u8, size).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        }
    }

    /// The number a format holds.
    ///
    /// # Safety
    /// As for [`bytes`].
    unsafe fn number(format: u32) -> Option<u32> {
        let bytes = unsafe { bytes(format) }?;
        Some(u32::from_le_bytes(*bytes.first_chunk()?))
    }

    /// Set to 0 by apps whose copies Windows shouldn't send to your other computers either.
    pub fn clipboard_stays_here() -> bool {
        use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
        use windows::core::w;
        // Not known: then it stays.
        let Some(_open) = Open::new() else {
            return true;
        };
        // SAFETY: the clipboard is open, and the format holds a number.
        unsafe { number(RegisterClipboardFormatW(w!("CanUploadToCloudClipboard"))) == Some(0) }
    }

    /// The program that owns the clipboard, or is in front when it didn't say.
    pub fn clipboard_source() -> Vec<String> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::DataExchange::GetClipboardOwner;
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };
        use windows::core::PWSTR;
        // SAFETY: plain questions; the buffer is as long as said and the handle is closed.
        let path = unsafe {
            let window = GetClipboardOwner().unwrap_or_else(|_| GetForegroundWindow());
            let mut pid = 0;
            GetWindowThreadProcessId(window, Some(&mut pid));
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
                return Vec::new();
            };
            let mut buffer = [0u16; 1024];
            let mut length = buffer.len() as u32;
            let read = QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_WIN32,
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            );
            let _ = CloseHandle(process);
            if read.is_err() {
                return Vec::new();
            }
            std::path::PathBuf::from(String::from_utf16_lossy(&buffer[..length as usize]))
        };
        path.file_stem()
            .map(|name| name.to_string_lossy().into_owned())
            .into_iter()
            .collect()
    }

    /// Windows 11 rounds normal windows but not borderless pop-ups; ask for it.
    /// A no-op on Windows 10.
    pub fn round_corners(window: &Window) {
        let Some(hwnd) = hwnd(window) else { return };
        let preference = DWMWCP_ROUND;
        unsafe {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &preference as *const _ as *const _,
                size_of_val(&preference) as u32,
            );
        }
    }
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn says_the_languages_of_the_system() {
        let languages = super::system_languages();
        println!("{languages:?} {:?}", super::keyboards_installed());
        assert!(languages.contains('-') && !languages.contains('\0'));
    }
}
