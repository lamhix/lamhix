//! Snippet keywords typed in any app: `;sig` turns into the snippet's text.
//!
//! Windows: a low-level keyboard hook, on its own thread, turns key presses into
//! characters and hands them to [`Typed`](lamhix_core::snippets::Typed), which keeps the
//! last few dozen in memory to notice a keyword. Right there, the key that ends the keyword
//! is swallowed and the keyword's erasing and the snippet are sent in its place with
//! `SendInput`: nothing the user types next can slip in between, and the clipboard is left
//! alone. A mouse hook forgets the typing on every click (the caret moved). Both
//! hooks exist only while the option is on and there are snippets. Other systems: not yet.

use std::collections::BTreeMap;

use gpui::{App, Global};

/// On by default only where it works.
pub const DEFAULT_ENABLED: bool = cfg!(target_os = "windows");

#[derive(Default)]
struct Expander {
    /// The hooks' thread, while it runs.
    #[cfg(target_os = "windows")]
    thread: Option<u32>,
}
impl Global for Expander {}

pub fn init(cx: &mut App) {
    cx.set_global(Expander::default());
    apply(cx);
}

/// Start or stop watching to match the settings (at start and after they change).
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
    if enabled {
        let _ = snippets;
        log::info!("snippet keywords in other apps are not available on this system yet");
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
    use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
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

    /// The snippets and their keywords (lowercased names), set by [`super::apply`].
    static SNIPPETS: Mutex<(BTreeMap<String, String>, Vec<String>)> =
        Mutex::new((BTreeMap::new(), Vec::new()));
    static TYPED: Mutex<Typed> = Mutex::new(Typed::new());
    /// The control typed in; another one starts over.
    static FOCUS: AtomicIsize = AtomicIsize::new(0);

    /// Tags the keys we send, to tell them from the user's.
    const MARK: usize = 0x4C4D_4858; // "LMHX"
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

    /// Install the hooks on a thread of their own; its id, to stop it.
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
                // The hooks run inside this loop; WM_QUIT from `stop` ends it.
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
            // Our own typing comes back through here; other injected keys (on-screen
            // keyboards, remote desktop) count as typing.
            let ours = (info.flags & LLKHF_INJECTED).0 != 0 && info.dwExtraInfo == MARK;
            if !ours && on_key(info) {
                return LRESULT(1);
            }
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    /// Follow one key press; true to swallow it (the key that ends a keyword).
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
        // Lamhix's own search box lists snippets already.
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
        // Shortcuts, not typing (AltGr, which types characters, is Ctrl+Alt).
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
        // Swallowed either way: the space that ended it, or the keyword's last character
        // (keys sent from inside the hook reach the app before the key being pressed).
        true
    }

    /// The character a key types in the app in front, with its keyboard layout.
    fn character(info: &KBDLLHOOKSTRUCT, thread: u32) -> Option<char> {
        // Text sent as characters (on-screen keyboards, some input methods).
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
        // Flag 4: leave the keyboard state alone, so dead keys (é) still work.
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
                    let len = (0..).take_while(|&i| *ptr.add(i) != 0).count();
                    let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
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

    /// Erase the keyword and type `text`, in place of the key being pressed (which the
    /// hook swallows, so the keyword's last character never arrives). New lines are
    /// Shift+Enter, a new line in chat apps too rather than "send". `alt_gr`: the last key
    /// was typed with AltGr, let go of it first so Backspace isn't Ctrl+Alt+Backspace.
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
