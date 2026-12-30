use std::collections::BTreeMap;

use gpui::{App, Global};

pub const DEFAULT_ENABLED: bool = true;

pub fn works() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    return !crate::native::on_wayland();
    #[cfg(any(target_os = "windows", target_os = "macos"))]
    true
}

#[derive(Default)]
struct Expander {
    #[cfg(target_os = "windows")]
    thread: Option<u32>,
    #[cfg(not(target_os = "windows"))]
    running: bool,
}
impl Global for Expander {}

pub fn init(cx: &mut App) {
    cx.set_global(Expander::default());
    apply(cx);
}

pub fn apply(cx: &mut App) {
    if !cx.has_global::<Expander>() {
        return;
    }
    let settings = crate::config::get(cx);
    let snippets: BTreeMap<String, String> = settings.snippets.clone();
    let enabled = settings.snippet_expansion.unwrap_or(DEFAULT_ENABLED)
        && !lamhix_core::snippets::keywords(&snippets).is_empty();
    #[cfg(target_os = "windows")]
    {
        windows_impl::set_snippets(snippets);
        let state = cx.global_mut::<Expander>();
        match (enabled, state.thread) {
            (true, None) => state.thread = windows_impl::start(),
            (false, Some(thread)) => {
                windows_impl::stop(thread);
                state.thread = None;
                log::info!("snippet keywords are off");
            }
            _ => {}
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        #[cfg(target_os = "macos")]
        use mac_impl as typing;

        #[cfg(not(target_os = "macos"))]
        use crate::x11_expander as typing;

        typing::set_snippets(snippets);
        let state = cx.global_mut::<Expander>();
        match (enabled && works(), state.running) {
            (true, false) => state.running = typing::start(),
            (false, true) => {
                typing::stop();
                state.running = false;
                log::info!("snippet keywords are off");
            }
            _ => {}
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use std::collections::BTreeMap;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicIsize, Ordering};

    use lamhix_core::snippets::{self, Expansion, Typed};
    use windows::Win32::Foundation::{HANDLE, HGLOBAL, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, GetKeyState, GetKeyboardLayout, INPUT, INPUT_0, INPUT_KEYBOARD,
        KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput, ToUnicodeEx,
        VIRTUAL_KEY, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
        VK_MENU, VK_PACKET, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_TAB,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GUITHREADINFO, GetForegroundWindow, GetGUIThreadInfo, GetMessageW,
        GetWindowThreadProcessId, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
        PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_SYSKEYDOWN,
        WM_XBUTTONDOWN,
    };

    static SNIPPETS: Mutex<(BTreeMap<String, String>, Vec<String>)> =
        Mutex::new((BTreeMap::new(), Vec::new()));
    static TYPED: Mutex<Typed> = Mutex::new(Typed::new());
    static FOCUS: AtomicIsize = AtomicIsize::new(0);

    const MARK: usize = 0x4C4D_4858;
    const CF_UNICODETEXT: u32 = 13;

    const MODIFIERS: [VIRTUAL_KEY; 9] = [
        VK_SHIFT,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_CONTROL,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_MENU,
        VK_LMENU,
        VK_RMENU,
    ];

    pub fn set_snippets(snippets: BTreeMap<String, String>) {
        let keywords = snippets::keywords(&snippets);
        *SNIPPETS.lock().unwrap() = (snippets, keywords);
    }

    fn held(key: VIRTUAL_KEY) -> bool {
        unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
    }

    fn forget() {
        if let Ok(mut typed) = TYPED.lock() {
            typed.reset();
        }
    }

    pub fn start() -> Option<u32> {
        let (id_tx, id_rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("snippet keywords".into())
            .spawn(move || unsafe {
                let module = GetModuleHandleW(None).ok().map(Into::into);
                let keys = match SetWindowsHookExW(WH_KEYBOARD_LL, Some(key_hook), module, 0) {
                    Ok(hook) => hook,
                    Err(err) => {
                        log::error!("could not watch for snippet keywords: {err}");
                        let _ = id_tx.send(None);
                        return;
                    }
                };
                let mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_hook), module, 0).ok();
                let _ = id_tx.send(Some(GetCurrentThreadId()));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {}
                let _ = UnhookWindowsHookEx(keys);
                if let Some(mouse) = mouse {
                    let _ = UnhookWindowsHookEx(mouse);
                }
            });
        if let Err(err) = spawned {
            log::error!("could not start watching for snippet keywords: {err}");
            return None;
        }
        let thread = id_rx.recv().ok().flatten()?;
        log::info!("snippet keywords are on");
        Some(thread)
    }

    pub fn stop(thread: u32) {
        unsafe {
            let _ = PostThreadMessageW(thread, WM_QUIT, WPARAM(0), LPARAM(0));
        }
        forget();
    }

    unsafe extern "system" fn mouse_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let click = [
            WM_LBUTTONDOWN,
            WM_RBUTTONDOWN,
            WM_MBUTTONDOWN,
            WM_XBUTTONDOWN,
        ]
        .contains(&(wparam.0 as u32));
        if code == HC_ACTION as i32 && click {
            forget();
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    unsafe extern "system" fn key_hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        let key_down = wparam.0 == WM_KEYDOWN as usize || wparam.0 == WM_SYSKEYDOWN as usize;
        if code == HC_ACTION as i32 && key_down {
            let info = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
            let ours = (info.flags & LLKHF_INJECTED).0 != 0 && info.dwExtraInfo == MARK;
            if !ours && on_key(info) {
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    fn on_key(info: &KBDLLHOOKSTRUCT) -> bool {
        let Ok(mut typed) = TYPED.lock() else {
            return false;
        };
        let foreground = unsafe { GetForegroundWindow() };
        let mut pid = 0;
        let thread = unsafe { GetWindowThreadProcessId(foreground, Some(&mut pid)) };
        let mut gui = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        let focus = match unsafe { GetGUIThreadInfo(thread, &mut gui) } {
            Ok(()) if !gui.hwndFocus.is_invalid() => gui.hwndFocus.0 as isize,
            _ => foreground.0 as isize,
        };
        if FOCUS.swap(focus, Ordering::Relaxed) != focus {
            typed.reset();
        }
        if pid == std::process::id() {
            typed.reset();
            return false;
        }
        let vk = VIRTUAL_KEY(info.vkCode as u16);
        if MODIFIERS.contains(&vk) || vk == VK_CAPITAL {
            return false;
        }
        if vk == VK_BACK {
            typed.backspace();
            return false;
        }
        let (ctrl, alt) = (held(VK_CONTROL), held(VK_MENU));
        if (ctrl != alt) || held(VK_LWIN) || held(VK_RWIN) {
            typed.reset();
            return false;
        }
        let Some(c) = character(info, thread) else {
            typed.reset();
            return false;
        };
        let Ok(snippets) = SNIPPETS.lock() else {
            return false;
        };
        let Some(expansion) = typed.push(c, &snippets.1) else {
            return false;
        };
        let Some(text) = snippets::by_keyword(&snippets.0, &expansion.keyword) else {
            return false;
        };
        let clipboard = text.contains("{clipboard}").then(read_clipboard).flatten();
        let text = snippets::expand(text, clipboard.as_deref());
        type_out(&expansion, &text, ctrl && alt);
        log::info!("expanded ;{}", expansion.keyword);
        true
    }

    fn character(info: &KBDLLHOOKSTRUCT, thread: u32) -> Option<char> {
        if info.vkCode == u32::from(VK_PACKET.0) {
            return char::from_u32(info.scanCode).filter(|c| !c.is_control());
        }
        let mut state = [0u8; 256];
        for key in MODIFIERS {
            if held(key) {
                state[key.0 as usize] = 0x80;
            }
        }
        if unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0 {
            state[VK_CAPITAL.0 as usize] = 1;
        }
        let mut out = [0u16; 8];
        let n = unsafe {
            let layout = GetKeyboardLayout(thread);
            ToUnicodeEx(
                info.vkCode,
                info.scanCode,
                &state,
                &mut out,
                4,
                Some(layout),
            )
        };
        if n != 1 {
            return None;
        }
        char::from_u32(out[0] as u32).filter(|c| !c.is_control())
    }

    fn read_clipboard() -> Option<String> {
        unsafe {
            OpenClipboard(None).ok()?;
            let text = GetClipboardData(CF_UNICODETEXT)
                .ok()
                .and_then(|data: HANDLE| {
                    let global = HGLOBAL(data.0);
                    let ptr = GlobalLock(global) as *const u16;
                    if ptr.is_null() {
                        return None;
                    }
                    let units = std::slice::from_raw_parts(ptr, GlobalSize(global) / 2);
                    let text = units.split(|&unit| unit == 0).next().unwrap_or_default();
                    let text = String::from_utf16_lossy(text);
                    let _ = GlobalUnlock(global);
                    Some(text)
                });
            let _ = CloseClipboard();
            text
        }
    }

    fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
        input(
            vk,
            0,
            if up {
                KEYEVENTF_KEYUP
            } else {
                KEYBD_EVENT_FLAGS(0)
            },
        )
    }

    fn input(vk: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    dwExtraInfo: MARK,
                    ..Default::default()
                },
            },
        }
    }

    fn type_out(expansion: &Expansion, text: &str, alt_gr: bool) {
        let erase = if expansion.then_space {
            expansion.erase
        } else {
            expansion.erase - 1
        };
        let mut inputs = Vec::with_capacity(erase * 2 + text.len() * 2 + 8);
        if alt_gr {
            for vk in [VK_LCONTROL, VK_RCONTROL, VK_LMENU, VK_RMENU] {
                inputs.push(key(vk, true));
            }
        }
        for _ in 0..erase {
            inputs.extend([key(VK_BACK, false), key(VK_BACK, true)]);
        }
        let mut units = [0u16; 2];
        let space = if expansion.then_space { " " } else { "" };
        for c in text.chars().chain(space.chars()) {
            match c {
                '\r' => {}
                '\n' => inputs.extend([
                    key(VK_SHIFT, false),
                    key(VK_RETURN, false),
                    key(VK_RETURN, true),
                    key(VK_SHIFT, true),
                ]),
                '\t' => inputs.extend([key(VK_TAB, false), key(VK_TAB, true)]),
                c => {
                    for &unit in c.encode_utf16(&mut units).iter() {
                        inputs.extend([
                            input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE),
                            input(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                        ]);
                    }
                }
            }
        }
        unsafe {
            SendInput(&inputs, size_of::<INPUT>() as i32);
        }
    }
}

#[cfg(target_os = "macos")]
mod mac_impl {
    use std::collections::BTreeMap;
    use std::ffi::c_void;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};
    use std::time::Duration;

    use lamhix_core::snippets::{self, Expansion, Typed};

    type Ref = *mut c_void;
    type TapCallback = extern "C" fn(proxy: Ref, kind: u32, event: Ref, user: Ref) -> Ref;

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
        fn CGEventGetIntegerValueField(event: Ref, field: u32) -> i64;
        fn CGEventSetIntegerValueField(event: Ref, field: u32, value: i64);
        fn CGEventGetFlags(event: Ref) -> u64;
        fn CGEventSetFlags(event: Ref, flags: u64);
        fn CGEventKeyboardGetUnicodeString(event: Ref, max: usize, len: *mut usize, s: *mut u16);
        fn CGEventKeyboardSetUnicodeString(event: Ref, len: usize, s: *const u16);
        fn CGEventSourceCreate(state: i32) -> Ref;
        fn CGEventCreateKeyboardEvent(source: Ref, key: u16, down: bool) -> Ref;
        fn CGEventPost(tap: u32, event: Ref);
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

    const SESSION_TAP: u32 = 1;
    const HEAD_INSERT: u32 = 0;
    const TAP_DEFAULT: u32 = 0;
    const KEY_DOWN: u32 = 10;
    const LEFT_DOWN: u32 = 1;
    const RIGHT_DOWN: u32 = 3;
    const OTHER_DOWN: u32 = 25;
    const DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
    const FIELD_KEYCODE: u32 = 9;
    const FIELD_TARGET_PID: u32 = 40;
    const FIELD_USER_DATA: u32 = 42;
    const FLAG_SHIFT: u64 = 1 << 17;
    const FLAG_CONTROL: u64 = 1 << 18;
    const FLAG_COMMAND: u64 = 1 << 20;
    const KEY_RETURN: u16 = 36;
    const KEY_TAB: u16 = 48;
    const KEY_DELETE: u16 = 51;
    const PRIVATE_STATE: i32 = -1;
    const MARK: i64 = 0x4C4D_4858;

    static SNIPPETS: Mutex<(BTreeMap<String, String>, Vec<String>)> =
        Mutex::new((BTreeMap::new(), Vec::new()));
    static TYPED: Mutex<Typed> = Mutex::new(Typed::new());
    static TARGET: AtomicI64 = AtomicI64::new(0);
    static TAP: AtomicUsize = AtomicUsize::new(0);
    static RUN_LOOP: AtomicUsize = AtomicUsize::new(0);
    static STOP: AtomicBool = AtomicBool::new(false);

    pub fn set_snippets(snippets: BTreeMap<String, String>) {
        let keywords = snippets::keywords(&snippets);
        *SNIPPETS.lock().unwrap() = (snippets, keywords);
    }

    fn forget() {
        if let Ok(mut typed) = TYPED.lock() {
            typed.reset();
        }
    }

    pub fn start() -> bool {
        STOP.store(false, Ordering::Relaxed);
        let spawned = std::thread::Builder::new()
            .name("snippet keywords".into())
            .spawn(|| {
                let mask =
                    (1u64 << KEY_DOWN) | (1 << LEFT_DOWN) | (1 << RIGHT_DOWN) | (1 << OTHER_DOWN);
                let mut told = false;
                let tap = loop {
                    if STOP.load(Ordering::Relaxed) {
                        return;
                    }
                    let tap = unsafe {
                        CGEventTapCreate(
                            SESSION_TAP,
                            HEAD_INSERT,
                            TAP_DEFAULT,
                            mask,
                            on_event,
                            std::ptr::null_mut(),
                        )
                    };
                    if !tap.is_null() {
                        break tap;
                    }
                    if !told {
                        told = true;
                        log::warn!("snippet keywords need Accessibility for Lamhix");
                        crate::native::notify(
                            "Lamhix can't expand snippets yet".into(),
                            format!(
                                "{} Then ;name turns into the snippet in any app.",
                                crate::native::how_to_allow()
                            ),
                        );
                    }
                    std::thread::sleep(Duration::from_secs(5));
                };
                unsafe {
                    let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
                    let run_loop = CFRunLoopGetCurrent();
                    CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
                    TAP.store(tap as usize, Ordering::Relaxed);
                    RUN_LOOP.store(run_loop as usize, Ordering::Relaxed);
                    CGEventTapEnable(tap, true);
                    log::info!("snippet keywords are on");
                    if !STOP.load(Ordering::Relaxed) {
                        CFRunLoopRun();
                    }
                    CGEventTapEnable(tap, false);
                    TAP.store(0, Ordering::Relaxed);
                    RUN_LOOP.store(0, Ordering::Relaxed);
                    CFRelease(source);
                    CFRelease(tap);
                }
            });
        match spawned {
            Ok(_) => true,
            Err(err) => {
                log::error!("could not start watching for snippet keywords: {err}");
                false
            }
        }
    }

    pub fn stop() {
        STOP.store(true, Ordering::Relaxed);
        let run_loop = RUN_LOOP.load(Ordering::Relaxed);
        if run_loop != 0 {
            unsafe { CFRunLoopStop(run_loop as Ref) };
        }
        forget();
    }

    extern "C" fn on_event(_proxy: Ref, kind: u32, event: Ref, _user: Ref) -> Ref {
        match kind {
            DISABLED_BY_TIMEOUT | DISABLED_BY_USER_INPUT => {
                let tap = TAP.load(Ordering::Relaxed);
                if tap != 0 {
                    unsafe { CGEventTapEnable(tap as Ref, true) };
                }
                event
            }
            LEFT_DOWN | RIGHT_DOWN | OTHER_DOWN => {
                forget();
                event
            }
            KEY_DOWN => {
                if on_key(event) {
                    std::ptr::null_mut()
                } else {
                    event
                }
            }
            _ => event,
        }
    }

    fn on_key(event: Ref) -> bool {
        if unsafe { CGEventGetIntegerValueField(event, FIELD_USER_DATA) } == MARK {
            return false;
        }
        let Ok(mut typed) = TYPED.lock() else {
            return false;
        };
        let target = unsafe { CGEventGetIntegerValueField(event, FIELD_TARGET_PID) };
        if TARGET.swap(target, Ordering::Relaxed) != target {
            typed.reset();
        }
        if crate::native::launcher_visible() || target == i64::from(std::process::id()) {
            typed.reset();
            return false;
        }
        let key = unsafe { CGEventGetIntegerValueField(event, FIELD_KEYCODE) } as u16;
        if key == KEY_DELETE {
            typed.backspace();
            return false;
        }
        let flags = unsafe { CGEventGetFlags(event) };
        if flags & (FLAG_COMMAND | FLAG_CONTROL) != 0 {
            typed.reset();
            return false;
        }
        let Some(c) = character(event) else {
            typed.reset();
            return false;
        };
        let Ok(snippets) = SNIPPETS.lock() else {
            return false;
        };
        let Some(expansion) = typed.push(c, &snippets.1) else {
            return false;
        };
        let Some(text) = snippets::by_keyword(&snippets.0, &expansion.keyword) else {
            return false;
        };
        let clipboard = text.contains("{clipboard}").then(read_clipboard).flatten();
        let text = snippets::expand(text, clipboard.as_deref());
        type_out(&expansion, &text);
        log::info!("expanded ;{}", expansion.keyword);
        true
    }

    fn character(event: Ref) -> Option<char> {
        let mut buf = [0u16; 4];
        let mut len = 0usize;
        unsafe { CGEventKeyboardGetUnicodeString(event, buf.len(), &mut len, buf.as_mut_ptr()) };
        let mut chars = char::decode_utf16(buf[..len.min(buf.len())].iter().copied());
        let c = chars.next()?.ok()?;
        (chars.next().is_none() && !c.is_control()).then_some(c)
    }

    fn read_clipboard() -> Option<String> {
        let out = std::process::Command::new("pbpaste").output().ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    }

    fn post_key(source: Ref, key: u16, flags: u64, text: Option<&[u16]>) {
        for down in [true, false] {
            unsafe {
                let event = CGEventCreateKeyboardEvent(source, key, down);
                if event.is_null() {
                    return;
                }
                CGEventSetFlags(event, flags);
                if let Some(text) = text {
                    CGEventKeyboardSetUnicodeString(event, text.len(), text.as_ptr());
                }
                CGEventSetIntegerValueField(event, FIELD_USER_DATA, MARK);
                CGEventPost(SESSION_TAP, event);
                CFRelease(event);
            }
        }
    }

    fn type_out(expansion: &Expansion, text: &str) {
        let erase = if expansion.then_space {
            expansion.erase
        } else {
            expansion.erase - 1
        };
        let source = unsafe { CGEventSourceCreate(PRIVATE_STATE) };
        for _ in 0..erase {
            post_key(source, KEY_DELETE, 0, None);
        }
        let space = if expansion.then_space { " " } else { "" };
        let mut run: Vec<u16> = Vec::new();
        let flush = |run: &mut Vec<u16>| {
            for chunk in run.chunks(16) {
                post_key(source, 0, 0, Some(chunk));
            }
            run.clear();
        };
        for c in text.chars().chain(space.chars()) {
            match c {
                '\r' => {}
                '\n' => {
                    flush(&mut run);
                    post_key(source, KEY_RETURN, FLAG_SHIFT, None);
                }
                '\t' => {
                    flush(&mut run);
                    post_key(source, KEY_TAB, 0, None);
                }
                c => {
                    let mut units = [0u16; 2];
                    if run.len() + c.len_utf16() > 16 {
                        flush(&mut run);
                    }
                    run.extend_from_slice(c.encode_utf16(&mut units));
                }
            }
        }
        flush(&mut run);
        if !source.is_null() {
            unsafe { CFRelease(source) };
        }
    }
}
