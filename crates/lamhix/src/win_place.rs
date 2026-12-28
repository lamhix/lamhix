//! Placing windows of other apps on Windows, and watching for the keys that let the mouse
//! do it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::time::Duration;

use anyhow::Context as _;
use lamhix_core::gesture::Held;
use lamhix_core::placement::{Now, Order, Placement, Rect, Step, near};
use lamhix_core::workspaces::Display;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_F11, VK_LBUTTON, VK_LWIN, VK_MBUTTON,
    VK_MENU, VK_RBUTTON, VK_RMENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GA_ROOT, GWL_STYLE, GetAncestor, GetClassNameW, GetCursorPos, GetMessageW,
    GetWindowLongPtrW, GetWindowThreadProcessId, HC_ACTION, HWND_TOP, IsIconic, IsWindow, IsZoomed,
    KBDLLHOOKSTRUCT, MSG, PostThreadMessageW, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, SetWindowsHookExW,
    ShowWindow, ShowWindowAsync, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT,
    WM_SYSKEYDOWN, WS_THICKFRAME, WindowFromPoint,
};

use crate::move_windows::{self, Look};
pub use crate::win_workspace::displays;
use crate::win_workspace::frames;

fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut _)
}

fn id(window: HWND) -> u64 {
    window.0 as usize as u64
}

fn scale(window: HWND) -> f32 {
    // SAFETY: 0 for a window that is gone.
    let dpi = unsafe { GetDpiForWindow(window) };
    if dpi == 0 { 1. } else { dpi as f32 / 96. }
}

/// How a window is now.
fn look(window: HWND) -> Option<Now> {
    let (_, frame) = frames(window)?;
    Some(Now {
        window: id(window),
        seen: frame,
        frame,
        // SAFETY: a plain question about a window.
        maximized: unsafe { IsZoomed(window) }.as_bool(),
        scale: scale(window),
    })
}

/// The window at a point of the screen, that of another app, with the displays.
pub fn under((x, y): (i32, i32)) -> Option<(Now, Vec<Display>)> {
    // SAFETY: plain questions; the buffer is as long as said.
    unsafe {
        let window = GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT);
        let mut pid = 0u32;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let mut class = [0u16; 64];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        // The desktop and the taskbars.
        let system = [
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
        ];
        if pid == 0 || pid == std::process::id() || system.contains(&class.as_str()) {
            return None;
        }
        Some((look(window)?, displays()))
    }
}

/// The window in front before Lamhix, with the displays.
pub fn in_front() -> Option<(Now, Vec<Display>)> {
    Some((look(crate::native::previous_window())?, displays()))
}

/// Do what `order` says. Waits for the window, so never on the UI thread.
pub fn carry_out(order: &Order) -> anyhow::Result<()> {
    let window = match order.window {
        Some(window) => hwnd(window),
        None => crate::native::previous_window(),
    };
    // SAFETY: plain calls on a window, which fail once it is gone.
    unsafe {
        anyhow::ensure!(
            !window.0.is_null() && IsWindow(Some(window)).as_bool(),
            "No window was in front."
        );
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let mut now = look(window).context("The window is gone.")?;
        let displays = displays();
        // Its own size counts, not that of the screen it fills now.
        let moves = move_windows::moves(order);
        if now.maximized && moves {
            let _ = ShowWindow(window, SW_RESTORE);
            now.frame = look(window).context("The window is gone.")?.frame;
        }
        let step = move_windows::decide(order, &now, &displays);
        if step.is_err() && now.maximized && moves {
            let _ = ShowWindow(window, SW_MAXIMIZE);
        }
        match step? {
            Step::Put { to, maximized } => {
                let mut to = to;
                if maximized {
                    if order.placement != Placement::Maximize || !on_it(window, to, &displays) {
                        put(window, to, &displays)?;
                    }
                    let _ = ShowWindow(window, SW_MAXIMIZE);
                } else {
                    to = put(window, to, &displays)?;
                }
                let (_, frame) = frames(window).context("The window is gone.")?;
                move_windows::came_to(now.window, frame);
                // The test script reads this line.
                log::info!(
                    "window moved: {}, wanted {to:?}, is {frame:?}",
                    near(frame, to) || maximized
                );
            }
            Step::Minimize => {
                let _ = ShowWindowAsync(window, SW_MINIMIZE);
                log::info!("window minimized");
                return Ok(());
            }
            Step::MinimizeAll(display) => {
                let windows = crate::native::list_windows(&[]);
                let mut count = 0;
                for window in windows.iter().map(|window| hwnd(window.id)) {
                    let middle = frames(window)
                        .map(|(_, frame)| (frame.x + frame.width / 2, frame.y + frame.height / 2));
                    if middle.is_some_and(|(x, y)| display.contains(x, y))
                        && !IsIconic(window).as_bool()
                    {
                        let _ = ShowWindowAsync(window, SW_MINIMIZE);
                        count += 1;
                    }
                }
                log::info!("{count} windows minimized");
                return Ok(());
            }
            Step::FullScreen => {
                // Windows has none of its own: F11 is what nearly every app that has one takes.
                let _ = SetForegroundWindow(window);
                for _ in 0..100 {
                    if !crate::native::modifiers_held() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                press(VK_F11);
                log::info!("F11 pressed");
                return Ok(());
            }
            Step::Desktop(_) => anyhow::bail!("Windows lets no app do that."),
        }
        if order.window.is_none() {
            let _ = SetForegroundWindow(window);
        } else {
            // In sight, but the keyboard stays where it is.
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(window, Some(HWND_TOP), 0, 0, 0, 0, flags);
        }
    }
    Ok(())
}

/// Whether the window is on the display that `place` is on.
fn on_it(window: HWND, place: Rect, displays: &[Display]) -> bool {
    let whole: Vec<Rect> = displays.iter().map(|display| display.whole).collect();
    let on = |rect| lamhix_core::placement::display_of(rect, &whole);
    frames(window).is_some_and(|(_, frame)| on(frame) == on(place))
}

/// Give a window its place and size. Where it goes: one that can't be that small is kept on
/// the screen.
fn put(window: HWND, place: Rect, displays: &[Display]) -> anyhow::Result<Rect> {
    // SAFETY: plain calls on a window.
    let fixed = unsafe { GetWindowLongPtrW(window, GWL_STYLE) } as u32 & WS_THICKFRAME.0 == 0;
    let mut to = place;
    // Twice: on a display with another scale it changes its size by itself after the first.
    // Then it has the size it can have, and the same again for where that goes.
    for time in 0..4 {
        let (outer, frame) = frames(window).context("The window is gone.")?;
        let larger = frame.width > place.width || frame.height > place.height;
        if time > 1 && !larger {
            break;
        }
        if fixed || time > 1 {
            to = move_windows::kept_on(frame, place, displays);
        }
        // One that can't change its size goes to the middle of the place.
        if fixed {
            to.x += (place.width - frame.width).max(0) / 2;
            to.y += (place.height - frame.height).max(0) / 2;
        }
        if near(frame, to) {
            break;
        }
        // Grow by the invisible border, so what you see lands on the place.
        let moved = unsafe {
            SetWindowPos(
                window,
                None,
                to.x - (frame.x - outer.x),
                to.y - (frame.y - outer.y),
                to.width + (outer.width - frame.width),
                to.height + (outer.height - frame.height),
                SWP_NOZORDER | SWP_NOACTIVATE,
            )
        };
        moved.map_err(|err| {
            log::warn!("SetWindowPos: {err}");
            anyhow::anyhow!("It runs as administrator, and Windows lets only such apps move it.")
        })?;
    }
    Ok(to)
}

fn press(key: VIRTUAL_KEY) {
    let input = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let keys = [input(KEYBD_EVENT_FLAGS(0)), input(KEYEVENTF_KEYUP)];
    // SAFETY: a list of inputs, each as long as said.
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

const BETWEEN: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);

/// Win or Alt let go of with nothing pressed between opens the Start menu or a menu of the
/// app. A key that no program knows is something between.
pub fn keep_menus_closed() {
    press(BETWEEN);
}

// ---- the mouse ---------------------------------------------------------------------------

/// Tells the thread that follows the mouse that Ctrl, Alt, Shift or Win went down.
static KEY_DOWN: OnceLock<mpsc::Sender<()>> = OnceLock::new();
/// How many other keys were pressed so far.
static OTHERS: AtomicU32 = AtomicU32::new(0);
/// The thread with the hook, 0 while there is none.
static HOOK: AtomicU32 = AtomicU32::new(0);
static STARTING: Mutex<()> = Mutex::new(());

/// Follow the keys on threads of their own.
pub fn watch() {
    let _one = STARTING.lock().unwrap_or_else(|err| err.into_inner());
    if KEY_DOWN.get().is_none() {
        let (tell, told) = mpsc::channel();
        let _ = KEY_DOWN.set(tell);
        let follow = move || {
            while told.recv().is_ok() {
                let others = OTHERS.load(Ordering::Relaxed);
                // Its state is known only after the hook.
                std::thread::sleep(Duration::from_millis(10));
                while told.try_recv().is_ok() {}
                move_windows::follow(|| look_at_keys(others));
            }
        };
        let spawned = std::thread::Builder::new()
            .name("mouse".into())
            .spawn(follow);
        if let Err(err) = spawned {
            log::error!("could not follow the mouse: {err}");
        }
    }
    if HOOK.load(Ordering::Relaxed) != 0 {
        return;
    }
    let (tell, told) = mpsc::channel();
    let hook = move || unsafe {
        // SAFETY: the hook runs inside this loop, which WM_QUIT from `stop` ends.
        let module = GetModuleHandleW(None).ok().map(Into::into);
        let hook = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0) {
            Ok(hook) => hook,
            Err(err) => {
                log::error!("could not watch for the keys of the mouse: {err}");
                return;
            }
        };
        let _ = tell.send(GetCurrentThreadId());
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
        let _ = UnhookWindowsHookEx(hook);
    };
    let spawned = std::thread::Builder::new()
        .name("mouse keys".into())
        .spawn(hook);
    if spawned.is_ok()
        && let Ok(thread) = told.recv()
    {
        HOOK.store(thread, Ordering::Relaxed);
    }
}

pub fn stop() {
    let thread = HOOK.swap(0, Ordering::Relaxed);
    if thread != 0 {
        // SAFETY: a message without pointers.
        let _ = unsafe { PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0)) };
    }
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let down = [WM_KEYDOWN, WM_SYSKEYDOWN].contains(&(wparam.0 as u32));
    if code == HC_ACTION as i32
        && down
        && let Some(tell) = KEY_DOWN.get()
    {
        // SAFETY: what this hook is given with HC_ACTION.
        let key = unsafe { *(lparam.0 as *const KBDLLHOOKSTRUCT) }.vkCode as u16;
        // Shift, Ctrl and Alt, of either side or not told; then Win.
        if matches!(key, 0x10..=0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
            let _ = tell.send(());
        } else if key != BETWEEN.0 {
            OTHERS.fetch_add(1, Ordering::Relaxed);
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

/// `others`: how many other keys were pressed when this began.
fn look_at_keys(others: u32) -> Look {
    // SAFETY: plain questions about the keys and the pointer.
    let down = |key: VIRTUAL_KEY| unsafe { GetAsyncKeyState(key.0 as i32) } < 0;
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    Look {
        held: Held {
            ctrl: down(VK_CONTROL),
            alt: down(VK_MENU),
            shift: down(VK_SHIFT),
            command: down(VK_LWIN) || down(VK_RWIN),
        },
        at: (at.x, at.y),
        // AltGr is Ctrl and Alt too, and types letters.
        busy: [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].into_iter().any(down)
            || OTHERS.load(Ordering::Relaxed) != others
            || down(VK_CONTROL) && down(VK_RMENU),
    }
}
