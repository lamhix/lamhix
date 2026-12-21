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
            // The window is a non-activating panel: it takes the keyboard while the app
            // you were in stays active, as with Spotlight, so focus and pastes go back there.
            window.activate_window();
        } else {
            cx.hide();
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let _ = (window, visible, cx);
}

/// One-time native touches after the window is created.
pub fn prepare(window: &Window) {
    #[cfg(target_os = "windows")]
    windows_impl::round_corners(window);
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// Open windows of other apps, front-most first. Empty where not supported yet.
pub fn list_windows() -> Vec<lamhix_core::open_windows::OpenWindow> {
    #[cfg(target_os = "windows")]
    return windows_impl::list_windows();
    #[cfg(not(target_os = "windows"))]
    Vec::new()
}

/// Bring a window from [`list_windows`] to the front, restoring it if minimised.
pub fn focus_window(id: u64) {
    #[cfg(target_os = "windows")]
    windows_impl::focus_window(id);
    #[cfg(not(target_os = "windows"))]
    let _ = id;
}

/// Ask a window to close (like clicking its close button).
pub fn close_window(id: u64) {
    #[cfg(target_os = "windows")]
    windows_impl::close_window(id);
    #[cfg(not(target_os = "windows"))]
    let _ = id;
}

/// Note the window in front now as the one [`place_previous_window`] moves (for a layout's
/// own hotkey, which doesn't show Lamhix).
pub fn remember_front_window() {
    #[cfg(target_os = "windows")]
    windows_impl::remember_front_window();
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

/// Move the window that was in front before Lamhix showed. Windows only for now.
pub fn place_previous_window(placement: lamhix_core::placement::Placement) {
    #[cfg(target_os = "windows")]
    windows_impl::place_previous_window(placement);
    #[cfg(not(target_os = "windows"))]
    log::warn!("window layouts are not available on this platform yet ({placement:?})");
}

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
    const FLAG_COMMAND: u64 = 1 << 20;
    /// Shift, Control, Option and Command.
    const FLAGS_ANY: u64 = (1 << 17) | (1 << 18) | (1 << 19) | FLAG_COMMAND;
    const HID_EVENT_TAP: u32 = 0;
    const HID_SYSTEM_STATE: i32 = 1;

    /// Whether Lamhix is allowed in Privacy & Security > Accessibility.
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
                "Allow Lamhix in System Settings > Privacy & Security > Accessibility. \
                 The text is on the clipboard: press Cmd+V."
                    .into(),
            );
            return;
        }
        unsafe {
            let source = CGEventSourceCreate(HID_SYSTEM_STATE);
            for down in [true, false] {
                let event = CGEventCreateKeyboardEvent(source, KEY_V, down);
                if event.is_null() {
                    log::warn!("could not paste: no key event");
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

    /// GPUI's display ids on macOS are CoreGraphics display ids.
    pub fn under_pointer() -> Option<gpui::DisplayId> {
        // SAFETY: a null source makes a fresh event whose location is the pointer, in
        // global display coordinates (top left of the main display is 0, 0); it is
        // released once read. The display list has room for the one display asked for.
        unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return None;
            }
            let point = CGEventGetLocation(event);
            CFRelease(event);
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

/// Press the paste shortcut in whatever app is in front (after Lamhix hides).
/// macOS needs Accessibility permission for this, Linux `xdotool` (X11) or `wtype`
/// (Wayland); without them the text is still on the clipboard.
pub fn paste_keystroke() {
    #[cfg(target_os = "windows")]
    windows_impl::paste_keystroke();
    #[cfg(target_os = "macos")]
    mac_keys::paste();
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let (program, args): (&str, &[&str]) = if wayland {
            ("wtype", &["-M", "ctrl", "v", "-m", "ctrl"])
        } else {
            ("xdotool", &["key", "--clearmodifiers", "ctrl+v"])
        };
        if let Err(err) = std::process::Command::new(program).args(args).spawn() {
            log::warn!("could not paste ({program} missing?): {err}");
        }
    }
}

/// Whether Lamhix may send key presses to other apps: macOS asks for Accessibility (for
/// pasting and snippet keywords); other systems need no permission.
pub fn accessibility_allowed() -> bool {
    #[cfg(target_os = "macos")]
    return mac_keys::trusted();
    #[cfg(not(target_os = "macos"))]
    true
}

/// Open System Settings at Privacy & Security > Accessibility (macOS only).
pub fn open_accessibility_settings() {
    #[cfg(target_os = "macos")]
    if let Err(err) = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .spawn()
    {
        log::warn!("could not open Accessibility settings: {err}");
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

/// Changes whenever the clipboard does, where the system offers that cheaply (Windows);
/// `None` means "unknown, read it and compare".
pub fn clipboard_token() -> Option<u32> {
    #[cfg(target_os = "windows")]
    return Some(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() });
    #[cfg(not(target_os = "windows"))]
    None
}

/// Whether the app that copied asked clipboard tools not to keep it (password managers do).
pub fn clipboard_is_private() -> bool {
    #[cfg(target_os = "windows")]
    return windows_impl::clipboard_is_private();
    #[cfg(not(target_os = "windows"))]
    false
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
            let path = String::from_utf16_lossy(&buffer[..size as usize]);
            let stem = std::path::Path::new(&path)
                .file_stem()?
                .to_string_lossy()
                .into_owned();
            Some(match stem.as_str() {
                "ApplicationFrameHost" => "App".into(),
                _ => stem,
            })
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

    pub fn place_previous_window(placement: lamhix_core::placement::Placement) {
        use lamhix_core::placement::{Placement, Rect, place};
        use windows::Win32::Foundation::{LPARAM, RECT};
        use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
        use windows::Win32::Graphics::Gdi::{
            EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST,
            MONITORINFO, MonitorFromWindow,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowRect, IsWindow, IsZoomed, SW_MAXIMIZE, SW_RESTORE, SWP_NOACTIVATE,
            SWP_NOZORDER, SetWindowPos,
        };
        use windows::core::BOOL;

        let hwnd = HWND(PREVIOUS.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
        if hwnd.0.is_null() || !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            log::warn!("no window to move");
            return;
        }
        let to_rect = |r: RECT| Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top);
        let work_area = |monitor: HMONITOR| -> Option<Rect> {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            unsafe { GetMonitorInfoW(monitor, &mut info) }
                .as_bool()
                .then(|| to_rect(info.rcWork))
        };

        unsafe {
            if placement == Placement::Maximize {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
            if IsZoomed(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_RESTORE);
            }
            let mut outer = RECT::default();
            if GetWindowRect(hwnd, &mut outer).is_err() {
                return;
            }
            // The visible frame; Windows 10/11 windows have an invisible resize border.
            let mut frame = outer;
            let _ = DwmGetWindowAttribute(
                hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS,
                &mut frame as *mut _ as *mut _,
                size_of::<RECT>() as u32,
            );
            let current = to_rect(frame);
            let Some(mut work) = work_area(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST))
            else {
                return;
            };

            if placement == Placement::NextDisplay {
                unsafe extern "system" fn collect(
                    monitor: HMONITOR,
                    _: HDC,
                    _: *mut RECT,
                    data: LPARAM,
                ) -> BOOL {
                    unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) }.push(monitor);
                    true.into()
                }
                let mut monitors: Vec<HMONITOR> = Vec::new();
                let _ = EnumDisplayMonitors(
                    None,
                    None,
                    Some(collect),
                    LPARAM(&mut monitors as *mut _ as isize),
                );
                let mut areas: Vec<Rect> = monitors.into_iter().filter_map(work_area).collect();
                areas.sort_by_key(|r| (r.x, r.y));
                if areas.len() < 2 {
                    return;
                }
                let here = areas.iter().position(|r| *r == work).unwrap_or(0);
                work = areas[(here + 1) % areas.len()];
            }

            let target = place(placement, work, current);
            // Grow by the invisible border so the visible frame lands on the target.
            let (left, top) = (frame.left - outer.left, frame.top - outer.top);
            let (right, bottom) = (outer.right - frame.right, outer.bottom - frame.bottom);
            let _ = SetWindowPos(
                hwnd,
                None,
                target.x - left,
                target.y - top,
                target.width + left + right,
                target.height + top + bottom,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            let _ = SetForegroundWindow(hwnd);
        }
    }

    pub fn paste_keystroke() {
        use windows::Win32::UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
            SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LMENU, VK_RMENU, VK_V,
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
            key(VK_V, false),
            key(VK_V, true),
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
        // Set by password managers and other apps for secrets.
        let formats = [
            w!("ExcludeClipboardContentFromMonitorProcessing"),
            w!("Clipboard Viewer Ignore"),
        ];
        formats.into_iter().any(|name| unsafe {
            let format = RegisterClipboardFormatW(name);
            format != 0 && IsClipboardFormatAvailable(format).is_ok()
        })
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
