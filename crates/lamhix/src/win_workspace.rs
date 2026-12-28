//! Other apps' windows on Windows, for workspaces: whose they are, where they are, and
//! moving them.

use lamhix_core::AppEntry;
use lamhix_core::placement::{Rect, display_of};
use lamhix_core::projects::Project;
use lamhix_core::workspaces::{self, Display, Goal, Seen};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO,
};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellWindows, IWebBrowser2, ShellWindows};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_NOTOPMOST,
    HWND_TOPMOST, IsIconic, IsZoomed, SW_MAXIMIZE, SW_SHOWNOACTIVATE, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos,
    ShowWindowAsync, WS_EX_TOPMOST,
};
use windows::core::{BOOL, GUID, Interface as _, PWSTR};

/// What Explorer's own windows are grouped under.
const EXPLORER: &str = "Microsoft.Windows.Explorer";

fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut _)
}

fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

/// Windows of other apps, front-most first.
pub fn seen(apps: &[AppEntry], projects: &[Project]) -> Vec<Seen> {
    let mut folders: Option<Vec<(u64, String)>> = None;
    crate::native::list_windows(apps)
        .into_iter()
        .filter_map(|window| {
            let handle = hwnd(window.id);
            let mut pid = 0u32;
            // SAFETY: a window that is gone has no process, which is 0.
            unsafe { GetWindowThreadProcessId(handle, Some(&mut pid)) };
            let program = crate::native::program_of(pid);
            let explorer = program
                .as_deref()
                .is_some_and(|p| p.to_lowercase().ends_with(r"\explorer.exe"));
            let app_id = if explorer {
                Some(EXPLORER.to_string())
            } else {
                window_app_id(handle).or_else(|| process_app_id(pid))
            };
            let app = workspaces::owner(app_id.as_deref(), program.as_deref(), apps);
            // The frame of a Store app says nothing about which one it is.
            if app.is_none() && (program.is_none() || window.app == "App") {
                return None;
            }
            let name = app.map_or(window.app, |app| app.name.clone());
            let folder = if explorer {
                folders
                    .get_or_insert_with(explorer_folders)
                    .iter()
                    .find(|(id, _)| *id == window.id)
                    .map(|(_, folder)| folder.clone())
            } else {
                workspaces::project_in(&name, &window.title, projects).map(|p| p.path.clone())
            };
            let (_, frame) = frames(handle)?;
            // SAFETY: plain questions about a window.
            let (minimized, maximized) =
                unsafe { (IsIconic(handle).as_bool(), IsZoomed(handle).as_bool()) };
            Some(Seen {
                id: window.id,
                title: window.title,
                program: if app.is_none() { program } else { None },
                app: name,
                folder,
                frame,
                maximized,
                minimized,
                tiled: false,
            })
        })
        .collect()
}

/// The id a window is grouped under in the taskbar, where its app set one.
pub fn window_app_id(window: HWND) -> Option<String> {
    // System.AppUserModel.ID.
    const APP_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid: 5,
    };
    // SAFETY: the store and the value free themselves.
    unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(window).ok()?;
        let value = store.GetValue(&APP_ID).ok()?.to_string();
        (!value.is_empty()).then_some(value)
    }
}

/// The id of a packaged app's process.
pub fn process_app_id(pid: u32) -> Option<String> {
    // SAFETY: the buffer is as long as said, and the handle is closed.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buffer = [0u16; 256];
        let mut length = buffer.len() as u32;
        let error =
            GetApplicationUserModelId(process, &mut length, Some(PWSTR(buffer.as_mut_ptr())));
        let _ = CloseHandle(process);
        // The length counts the zero at the end.
        (error.is_ok() && length > 1)
            .then(|| String::from_utf16_lossy(&buffer[..length as usize - 1]))
    }
}

/// The folder each Explorer window shows (of its first tab, where there are several).
fn explorer_folders() -> Vec<(u64, String)> {
    let mut folders = Vec::new();
    // SAFETY: COM is set up on this thread by GPUI; everything frees itself.
    unsafe {
        let Ok(windows) = CoCreateInstance::<_, IShellWindows>(&ShellWindows, None, CLSCTX_ALL)
        else {
            return folders;
        };
        for i in 0..windows.Count().unwrap_or_default() {
            let Ok(window) = windows
                .Item(&VARIANT::from(i))
                .and_then(|window| window.cast::<IWebBrowser2>())
            else {
                continue;
            };
            if let (Ok(handle), Ok(url)) = (window.HWND(), window.LocationURL())
                && let Some(folder) = workspaces::path_of_url(&url.to_string())
            {
                folders.push((handle.0 as u64, folder));
            }
        }
    }
    folders
}

/// Every display, from left to right.
pub fn displays() -> Vec<Display> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        data: LPARAM,
    ) -> BOOL {
        // SAFETY: `data` is the list below, which outlives the call.
        unsafe { &mut *(data.0 as *mut Vec<HMONITOR>) }.push(monitor);
        true.into()
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: as said above.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect),
            LPARAM(&mut monitors as *mut _ as isize),
        )
    };
    let mut displays: Vec<Display> = monitors
        .into_iter()
        .filter_map(|monitor| {
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            // SAFETY: the size is set.
            unsafe { GetMonitorInfoW(monitor, &mut info) }
                .as_bool()
                .then(|| Display {
                    whole: rect(info.rcMonitor),
                    work: rect(info.rcWork),
                })
        })
        .collect();
    displays.sort_by_key(|display| (display.whole.x, display.whole.y));
    displays
}

/// A window with its invisible resize border, and what you see of it.
pub fn frames(window: HWND) -> Option<(Rect, Rect)> {
    let mut outer = RECT::default();
    // SAFETY: both fill a RECT, or fail for a window that is gone.
    unsafe {
        GetWindowRect(window, &mut outer).ok()?;
        let mut frame = outer;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut _ as *mut _,
            size_of::<RECT>() as u32,
        );
        Some((rect(outer), rect(frame)))
    }
}

/// Bring a window one step nearer to its place; true once it is there. The window may be
/// busy, so nothing here waits for it: the next look tells what came of it.
pub fn settle(id: u64, goal: &Goal) -> bool {
    let window = hwnd(id);
    let Some((outer, frame)) = frames(window) else {
        return false;
    };
    // SAFETY: plain calls on a window, which fail once it is gone.
    unsafe {
        let zoomed = IsZoomed(window).as_bool();
        if IsIconic(window).as_bool() || (zoomed && !goal.maximized) {
            let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
            return false;
        }
        if goal.maximized {
            let displays: Vec<Rect> = displays().iter().map(|display| display.whole).collect();
            let there = display_of(frame, &displays) == display_of(goal.frame, &displays);
            if there {
                if !zoomed {
                    let _ = ShowWindowAsync(window, SW_MAXIMIZE);
                }
                return zoomed;
            }
            if zoomed {
                let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE);
                return false;
            }
        }
        let near = |a: i32, b: i32| (a - b).abs() <= 2;
        let to = goal.frame;
        if near(frame.x, to.x)
            && near(frame.y, to.y)
            && near(frame.width, to.width)
            && near(frame.height, to.height)
        {
            return true;
        }
        // Grow by the invisible border, so what you see lands on the goal.
        let _ = SetWindowPos(
            window,
            None,
            to.x - (frame.x - outer.x),
            to.y - (frame.y - outer.y),
            to.width + (outer.width - frame.width),
            to.height + (outer.height - frame.height),
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
    false
}

/// Put windows above all others, the last one front-most and in use.
pub fn raise(ids: &[u64]) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    for id in ids {
        let window = hwnd(*id);
        // SAFETY: plain calls on a window, which fail once it is gone.
        unsafe {
            if GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 {
                continue;
            }
            // Only the app in front may put a window on top, but any may keep one there,
            // and one that was stays above the others afterwards.
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
            let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
        }
    }
    if let Some(last) = ids.last() {
        // SAFETY: as above.
        let _ = unsafe { SetForegroundWindow(hwnd(*last)) };
    }
}
