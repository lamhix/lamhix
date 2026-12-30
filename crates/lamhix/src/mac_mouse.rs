use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{OnceLock, mpsc};
use std::time::Duration;

use gpui::Window;
use lamhix_core::gesture::Held;

use crate::move_windows::{self, Look};
use crate::objc::{Id, send, send_rect, set_frame};

type Ref = *mut c_void;
type TapCallback = extern "C" fn(proxy: Ref, kind: u32, event: Ref, user: Ref) -> Ref;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events: u64,
        callback: TapCallback,
        user: Ref,
    ) -> Ref;
    fn CGEventTapEnable(tap: Ref, enable: bool);
    fn CGEventSourceFlagsState(state: i32) -> u64;
    fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    fn CGEventSourceCounterForEventType(state: i32, kind: u32) -> u32;
    fn CGEventCreate(source: *const c_void) -> Ref;
    fn CGEventGetLocation(event: Ref) -> Point;
}
#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFMachPortCreateRunLoopSource(alloc: *const c_void, port: Ref, order: isize) -> Ref;
    fn CFRunLoopGetCurrent() -> Ref;
    fn CFRunLoopAddSource(run_loop: Ref, source: Ref, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(run_loop: Ref);
    fn CFRelease(cf: *const c_void);
}

const KEY_DOWN: u32 = 10;
const FLAGS_CHANGED: u32 = 12;
const SESSION: i32 = 0;
const DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
const DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

static KEY: OnceLock<mpsc::Sender<()>> = OnceLock::new();
static TURN: AtomicUsize = AtomicUsize::new(0);
static TAP: AtomicUsize = AtomicUsize::new(0);
static RUN_LOOP: AtomicUsize = AtomicUsize::new(0);

pub fn watch() {
    if KEY.get().is_none() {
        let (tell, told) = mpsc::channel();
        let _ = KEY.set(tell);
        std::thread::spawn(move || {
            while told.recv().is_ok() {
                while told.try_recv().is_ok() {}
                let keys = keys_pressed();
                move_windows::follow(|| look(keys));
            }
        });
    }
    let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
    std::thread::spawn(move || tap(turn));
}

pub fn stop() {
    TURN.fetch_add(1, Ordering::Relaxed);
    let run_loop = RUN_LOOP.load(Ordering::Relaxed);
    if run_loop != 0 {
        // SAFETY: the loop of a thread that takes this down before it ends.
        unsafe { CFRunLoopStop(run_loop as Ref) };
    }
}

fn tap(turn: usize) {
    const SESSION_TAP: u32 = 1;
    const FIRST: u32 = 0;
    const LISTEN_ONLY: u32 = 1;
    let current = || TURN.load(Ordering::Relaxed) == turn;
    let mut told = false;
    let tap = loop {
        if !current() {
            return;
        }
        if move_windows::not_allowed().is_some() {
            if !std::mem::replace(&mut told, true) {
                log::warn!("placing windows with the mouse needs Accessibility for Lamhix");
            }
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        // SAFETY: the callback is a function that lives as long as the program.
        let tap = unsafe {
            CGEventTapCreate(
                SESSION_TAP,
                FIRST,
                LISTEN_ONLY,
                1 << FLAGS_CHANGED,
                on_event,
                std::ptr::null_mut(),
            )
        };
        if !tap.is_null() {
            break tap;
        }
        std::thread::sleep(Duration::from_secs(5));
    };
    // SAFETY: both are ours until they are released, after the loop has ended.
    unsafe {
        let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
        let run_loop = CFRunLoopGetCurrent();
        CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
        TAP.store(tap as usize, Ordering::Relaxed);
        RUN_LOOP.store(run_loop as usize, Ordering::Relaxed);
        CGEventTapEnable(tap, true);
        if current() {
            CFRunLoopRun();
        }
        CGEventTapEnable(tap, false);
        TAP.store(0, Ordering::Relaxed);
        RUN_LOOP.store(0, Ordering::Relaxed);
        CFRelease(source);
        CFRelease(tap);
    }
}

extern "C" fn on_event(_proxy: Ref, kind: u32, event: Ref, _user: Ref) -> Ref {
    if [DISABLED_BY_TIMEOUT, DISABLED_BY_USER_INPUT].contains(&kind) {
        let tap = TAP.load(Ordering::Relaxed);
        if tap != 0 {
            // SAFETY: there until its thread takes it down from here.
            unsafe { CGEventTapEnable(tap as Ref, true) };
        }
    } else if let Some(tell) = KEY.get() {
        let _ = tell.send(());
    }
    event
}

fn keys_pressed() -> u32 {
    // SAFETY: a plain question.
    unsafe { CGEventSourceCounterForEventType(SESSION, KEY_DOWN) }
}

fn look(keys: u32) -> Look {
    // SAFETY: plain questions; the event is released once it has told where the pointer is.
    unsafe {
        let flags = CGEventSourceFlagsState(SESSION);
        let down = |flag: u32| flags & 1 << flag != 0;
        let event = CGEventCreate(std::ptr::null());
        let at = if event.is_null() {
            Point { x: 0., y: 0. }
        } else {
            let at = CGEventGetLocation(event);
            CFRelease(event);
            at
        };
        Look {
            held: Held {
                shift: down(17),
                ctrl: down(18),
                alt: down(19),
                command: down(20),
            },
            at: (at.x as i32, at.y as i32),
            busy: (0..3).any(|button| CGEventSourceButtonState(SESSION, button))
                || keys_pressed() != keys,
        }
    }
}

pub fn let_mouse_through(window: &Window) {
    let Some(view) = crate::native::mac_view(window) else {
        return;
    };
    // SAFETY: the view of a window of ours, on the UI thread; null answers to everything.
    unsafe {
        let window = send(view, c"window", 0);
        send(window, c"setIgnoresMouseEvents:", 1);
        send(window, c"setCanHide:", 0);
        send(window, c"setHasShadow:", 0);
        send(window, c"orderFrontRegardless", 0);
    }
}

pub unsafe fn cover_display(view: Id) {
    const BARE_PANEL: usize = 1 << 7;
    // SAFETY: up to the caller; a window that is on no display is left alone.
    unsafe {
        let window = send(view, c"window", 0);
        let display = send(window, c"screen", 0);
        if display.is_null() {
            return;
        }
        send(window, c"setStyleMask:", BARE_PANEL);
        let whole = send_rect(display, c"frame");
        set_frame(window, whole);
        let is = send_rect(window, c"frame");
        log::info!("shadow over the display: {}, {is:?}", is == whole);
    }
}
