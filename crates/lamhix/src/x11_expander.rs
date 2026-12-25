//! Snippet keywords typed in any app on X11: `;sig` turns into the snippet's text.
//!
//! X tells of every key press without holding it up, so the keyword is typed out before it
//! is noticed: it is erased again and the snippet typed in its place, with xdotool, which
//! pasting needs too. Wayland tells no app what is typed in others.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::{Mutex, mpsc};

use anyhow::Context as _;
use lamhix_core::snippets::{self, Expansion, Typed};
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xkb::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ClientMessageEvent, ConnectionExt as _, CreateWindowAux, EventMask, WindowClass,
};
use x11rb::xcb_ffi::XCBConnection;
use xkbcommon::xkb;

const BACKSPACE: u32 = 0xff08;
const CTRL: u16 = 1 << 2;
const ALT: u16 = 1 << 3;
const SUPER: u16 = 1 << 6;

/// The snippets and their keywords (lowercased names).
static SNIPPETS: Mutex<(BTreeMap<String, String>, Vec<String>)> =
    Mutex::new((BTreeMap::new(), Vec::new()));
/// The window that a message goes to when the watching has to end.
static ENDS: Mutex<Option<u32>> = Mutex::new(None);

pub fn set_snippets(snippets: BTreeMap<String, String>) {
    let keywords = snippets::keywords(&snippets);
    *SNIPPETS.lock().unwrap_or_else(|err| err.into_inner()) = (snippets, keywords);
}

/// Watch typing on a thread of its own; false where that can't be.
pub fn start() -> bool {
    let (tell, connected) = mpsc::channel();
    let spawned = std::thread::Builder::new()
        .name("snippet keywords".into())
        .spawn(move || {
            let mut watcher = match Watcher::connect() {
                Ok(watcher) => watcher,
                Err(err) => {
                    log::warn!("snippet keywords in other apps are off: {err:#}");
                    return;
                }
            };
            let _ = tell.send(watcher.window);
            log::info!("snippet keywords are on");
            if let Err(err) = watcher.watch() {
                log::warn!("snippet keywords in other apps have stopped: {err:#}");
            }
        });
    let window = spawned.ok().and_then(|_| connected.recv().ok());
    *ENDS.lock().unwrap_or_else(|err| err.into_inner()) = window;
    window.is_some()
}

pub fn stop() {
    let window = ENDS.lock().unwrap_or_else(|err| err.into_inner()).take();
    let tell = |window| -> anyhow::Result<()> {
        let (x, _) = x11rb::connect(None)?;
        let event = ClientMessageEvent::new(8, window, AtomEnum::STRING, [0u8; 20]);
        x.send_event(false, window, EventMask::NO_EVENT, event)?;
        Ok(x.flush()?)
    };
    if let Some(window) = window
        && let Err(err) = tell(window)
    {
        log::warn!("could not stop watching for snippet keywords: {err:#}");
    }
}

struct Watcher {
    x: XCBConnection,
    /// Never shown: it only receives the message to end.
    window: u32,
    device: i32,
    keymap: xkb::Keymap,
    typed: Typed,
    /// The window typed in; another one starts over.
    target: u32,
    /// Whether that is Lamhix itself, whose search box lists snippets already.
    ours: bool,
}

impl Watcher {
    fn connect() -> anyhow::Result<Self> {
        let (x, screen) = XCBConnection::connect(None)?;
        let root = x.setup().roots[screen].root;
        x.extension_information(xinput::X11_EXTENSION_NAME)?
            .context("X has no XInput")?;
        x.xinput_xi_query_version(2, 2)?.reply()?;
        // The main keyboard and mouse, which all others act through.
        let events = xinput::EventMask {
            deviceid: 1,
            mask: vec![XIEventMask::RAW_KEY_PRESS | XIEventMask::RAW_BUTTON_PRESS],
        };
        x.xinput_xi_select_events(root, &[events])?.check()?;
        let xkb = x.xkb_use_extension(1, 0)?.reply()?;
        anyhow::ensure!(xkb.supported, "X has no XKB");
        let window = x.generate_id()?;
        let class = WindowClass::INPUT_ONLY;
        x.create_window(
            0,
            window,
            root,
            0,
            0,
            1,
            1,
            0,
            class,
            0,
            &CreateWindowAux::new(),
        )?
        .check()?;
        let device = xkb::x11::get_core_keyboard_device_id(&x);
        anyhow::ensure!(device >= 0, "X has no keyboard");
        let keymap = keymap(&x, device);
        Ok(Self {
            x,
            window,
            device,
            keymap,
            typed: Typed::new(),
            target: 0,
            ours: false,
        })
    }

    fn watch(&mut self) -> anyhow::Result<()> {
        loop {
            match self.x.wait_for_event()? {
                Event::XinputRawKeyPress(key) => self.key(key.detail)?,
                // A click moves the caret.
                Event::XinputRawButtonPress(_) => self.typed.reset(),
                Event::MappingNotify(_) => self.keymap = keymap(&self.x, self.device),
                Event::ClientMessage(message) if message.window == self.window => {
                    log::info!("snippet keywords are off");
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    fn key(&mut self, code: u32) -> anyhow::Result<()> {
        let target = self.x.get_input_focus()?.reply()?.focus;
        if target != self.target {
            self.typed.reset();
            self.target = target;
            self.ours = self.is_ours(target);
        }
        if self.ours {
            return Ok(());
        }
        let state = xkb::x11::state_new_from_device(&self.keymap, &self.x, self.device);
        if state.key_get_one_sym(code.into()).raw() == BACKSPACE {
            self.typed.backspace();
            return Ok(());
        }
        // Shortcuts, not typing.
        let root = self.x.setup().roots[0].root;
        let held = u16::from(self.x.query_pointer(root)?.reply()?.mask);
        if held & (CTRL | ALT | SUPER) != 0 {
            self.typed.reset();
            return Ok(());
        }
        let text = state.key_get_utf8(code.into());
        let mut chars = text.chars();
        let c = match (chars.next(), chars.next()) {
            (Some(c), None) if !c.is_control() => c,
            // Shift and the like type nothing by themselves.
            (None, _) => {
                if !is_modifier(state.key_get_one_sym(code.into()).raw()) {
                    self.typed.reset();
                }
                return Ok(());
            }
            _ => {
                self.typed.reset();
                return Ok(());
            }
        };
        let found = {
            let snippets = SNIPPETS.lock().unwrap_or_else(|err| err.into_inner());
            self.typed.push(c, &snippets.1).and_then(|expansion| {
                let text = snippets::by_keyword(&snippets.0, &expansion.keyword)?.to_string();
                Some((expansion, text))
            })
        };
        if let Some((expansion, text)) = found {
            let clipboard = text.contains("{clipboard}").then(clipboard).flatten();
            let text = snippets::expand(&text, clipboard.as_deref());
            type_out(&expansion, &text)?;
            log::info!("expanded ;{}", expansion.keyword);
            // What was typed out just now comes back here too.
            self.x.get_input_focus()?.reply()?;
            while self.x.poll_for_event()?.is_some() {}
        }
        Ok(())
    }

    fn is_ours(&self, window: u32) -> bool {
        let class = || -> anyhow::Result<Vec<u8>> {
            let (class, text) = (AtomEnum::WM_CLASS, AtomEnum::STRING);
            let class = self.x.get_property(false, window, class, text, 0, 64)?;
            Ok(class.reply()?.value)
        };
        class().is_ok_and(|class| class.split(|byte| *byte == 0).any(|name| name == b"lamhix"))
    }
}

fn keymap(x: &XCBConnection, device: i32) -> xkb::Keymap {
    let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
    xkb::x11::keymap_new_from_device(&context, x, device, xkb::KEYMAP_COMPILE_NO_FLAGS)
}

/// Shift, Ctrl, Caps Lock and so on, and those that switch layouts and levels.
fn is_modifier(key: u32) -> bool {
    matches!(key, 0xffe1..=0xffee | 0xfe01..=0xfe13 | 0xff7e | 0xff7f)
}

fn clipboard() -> Option<String> {
    let tools: [(&str, &[&str]); 2] = [
        ("xclip", &["-o", "-selection", "clipboard"]),
        ("xsel", &["-o", "-b"]),
    ];
    tools.iter().find_map(|(tool, arguments)| {
        let output = Command::new(tool).args(*arguments).output().ok()?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        output.status.success().then_some(text)
    })
}

fn xdotool(arguments: &[&str], input: &str) -> anyhow::Result<()> {
    let mut xdotool = Command::new("xdotool")
        .args(arguments)
        .stdin(Stdio::piped())
        .spawn()
        .context("xdotool is missing")?;
    if let Some(mut stdin) = xdotool.stdin.take() {
        stdin.write_all(input.as_bytes())?;
    }
    anyhow::ensure!(xdotool.wait()?.success(), "xdotool failed");
    Ok(())
}

/// Erase the keyword, with the space that ended it, and type the snippet.
fn type_out(expansion: &Expansion, text: &str) -> anyhow::Result<()> {
    let erase = expansion.erase + usize::from(expansion.then_space);
    let mut keys = vec!["key", "--clearmodifiers", "--delay", "4"];
    keys.extend(std::iter::repeat_n("BackSpace", erase));
    xdotool(&keys, "")?;
    let space = if expansion.then_space { " " } else { "" };
    let text = text.replace('\r', "") + space;
    for (ix, line) in text.split('\n').enumerate() {
        if ix > 0 {
            // Enter alone would send a message in many apps.
            xdotool(&["key", "--clearmodifiers", "shift+Return"], "")?;
        }
        if !line.is_empty() {
            // Read rather than given: others can see what a program is started with.
            let typing = ["type", "--clearmodifiers", "--delay", "4", "--file", "-"];
            xdotool(&typing, line)?;
        }
    }
    Ok(())
}
