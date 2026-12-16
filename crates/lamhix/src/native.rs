//! Things GPUI doesn't expose yet, done on the native window directly.
//!
//! The big one is hiding a window without destroying it: re-showing an existing window
//! skips window creation, swap chain setup and the first layout, which is most of the
//! hotkey-to-pixels time. Where this isn't implemented, callers fall back to closing and
//! reopening the window.

use gpui::Window;

/// Whether [`set_visible`] works on this platform.
pub const CAN_HIDE: bool = cfg!(target_os = "windows");

/// Hide or show `window` without destroying it. Showing also brings it to the front.
pub fn set_visible(window: &Window, visible: bool) {
    #[cfg(target_os = "windows")]
    windows_impl::set_visible(window, visible);
    #[cfg(not(target_os = "windows"))]
    let _ = (window, visible);
}

/// One-time native touches after the window is created.
pub fn prepare(window: &Window) {
    #[cfg(target_os = "windows")]
    windows_impl::round_corners(window);
    #[cfg(not(target_os = "windows"))]
    let _ = window;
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

    fn hwnd(window: &Window) -> Option<HWND> {
        match HasWindowHandle::window_handle(window).ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(HWND(handle.hwnd.get() as *mut _)),
            _ => None,
        }
    }

    pub fn set_visible(window: &Window, visible: bool) {
        let Some(hwnd) = hwnd(window) else { return };
        unsafe {
            if visible {
                let _ = ShowWindow(hwnd, SW_SHOW);
                // Allowed: we just received the hotkey, the user's latest input.
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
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
