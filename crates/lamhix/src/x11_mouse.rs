//! Placing windows with the mouse on X11: noticing that the keys are held, and the
//! shadow's window, which clicks go through.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Context as _;
use gpui::Window;
use lamhix_core::gesture::Held;
use lamhix_core::placement::Rect;
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    ClipOrdering, ConnectionExt as _, KeyButMask, Rectangle, Window as Id,
};
use x11rb::rust_connection::RustConnection;

use crate::move_windows::{self, Look};

/// Whether the keys are wanted.
static ON: AtomicBool = AtomicBool::new(false);
/// Whether the thread is there. It ends with the first key after they aren't.
static RUNS: AtomicBool = AtomicBool::new(false);

/// Follow the keys on a thread of its own.
pub fn watch() {
    ON.store(true, Ordering::Relaxed);
    if RUNS.swap(true, Ordering::Relaxed) {
        return;
    }
    let follow = || {
        if let Err(err) = follow_keys() {
            log::warn!("windows don't go with the mouse: {err:#}");
        }
        RUNS.store(false, Ordering::Relaxed);
    };
    let spawned = std::thread::Builder::new()
        .name("mouse".into())
        .spawn(follow);
    if let Err(err) = spawned {
        log::error!("could not follow the mouse: {err}");
        RUNS.store(false, Ordering::Relaxed);
    }
}

pub fn stop() {
    ON.store(false, Ordering::Relaxed);
}

fn follow_keys() -> anyhow::Result<()> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    x.extension_information(xinput::X11_EXTENSION_NAME)?
        .context("X has no XInput")?;
    x.xinput_xi_query_version(2, 2)?.reply()?;
    // The main keyboard, which all others act through.
    let events = xinput::EventMask {
        deviceid: 1,
        mask: vec![XIEventMask::RAW_KEY_PRESS],
    };
    x.xinput_xi_select_events(root, &[events])?.check()?;
    let mut modifiers = modifiers(&x)?;
    loop {
        let event = x.wait_for_event()?;
        if !ON.load(Ordering::Relaxed) {
            return Ok(());
        }
        match event {
            Event::XinputRawKeyPress(key) if has(&modifiers, key.detail as usize) => {
                // One that fails is as good as a key in between.
                let mut remapped = false;
                move_windows::follow(|| {
                    // A short press is up again by the next look, but its event is there.
                    let mut pressed = false;
                    while let Ok(Some(event)) = x.poll_for_event() {
                        match event {
                            Event::XinputRawKeyPress(key) => {
                                pressed |= !has(&modifiers, key.detail as usize);
                            }
                            Event::MappingNotify(_) => remapped = true,
                            _ => {}
                        }
                    }
                    let mut look = look(&x, root, &modifiers).unwrap_or(Look {
                        held: Held::default(),
                        at: (0, 0),
                        busy: true,
                    });
                    look.busy |= pressed;
                    look
                });
                if remapped {
                    modifiers = self::modifiers(&x)?;
                }
            }
            // Another keyboard layout.
            Event::MappingNotify(_) => modifiers = self::modifiers(&x)?,
            _ => {}
        }
    }
}

/// One bit for each key, as X tells which are down.
type Keys = [u8; 32];

fn has(keys: &Keys, key: usize) -> bool {
    keys.get(key / 8)
        .is_some_and(|byte| byte & 1 << (key % 8) != 0)
}

/// The keys that are Ctrl, Alt, Shift, Super or a lock.
fn modifiers(x: &RustConnection) -> anyhow::Result<Keys> {
    let mut keys = Keys::default();
    // Unused places are 0, which is no key.
    for key in x.get_modifier_mapping()?.reply()?.keycodes {
        keys[usize::from(key) / 8] |= 1 << (key % 8);
    }
    Ok(keys)
}

fn look(x: &RustConnection, root: Id, modifiers: &Keys) -> anyhow::Result<Look> {
    let pointer = x.query_pointer(root)?.reply()?;
    let down = |key: KeyButMask| pointer.mask.contains(key);
    let keys = x.query_keymap()?.reply()?.keys;
    let other = keys
        .iter()
        .zip(modifiers)
        .any(|(down, not)| down & !not != 0);
    let buttons = [
        KeyButMask::BUTTON1,
        KeyButMask::BUTTON2,
        KeyButMask::BUTTON3,
    ];
    Ok(Look {
        held: Held {
            ctrl: down(KeyButMask::CONTROL),
            alt: down(KeyButMask::MOD1),
            shift: down(KeyButMask::SHIFT),
            command: down(KeyButMask::MOD4),
        },
        at: (pointer.root_x.into(), pointer.root_y.into()),
        busy: buttons.into_iter().any(down) || other,
    })
}

/// Whether anything can be seen through: without a compositor (a bare window manager) what
/// isn't drawn is black.
pub fn see_through() -> bool {
    let ask = || -> anyhow::Result<bool> {
        let (x, screen) = x11rb::connect(None)?;
        let name = format!("_NET_WM_CM_S{screen}");
        let selection = x.intern_atom(false, name.as_bytes())?.reply()?.atom;
        Ok(x.get_selection_owner(selection)?.reply()?.owner != x11rb::NONE)
    };
    ask().unwrap_or(false)
}

/// Have clicks go to what is behind `window`, and leave only `parts` of it.
pub fn shape(window: &Window, parts: Option<Vec<Rect>>) {
    let Some(id) = crate::x11_keyboard::id(window) else {
        return;
    };
    let cut = || -> anyhow::Result<()> {
        let (x, _) = x11rb::connect(None)?;
        x.shape_rectangles(SO::SET, SK::INPUT, ClipOrdering::UNSORTED, id, 0, 0, &[])?
            .check()?;
        if let Some(parts) = &parts {
            let parts: Vec<Rectangle> = parts
                .iter()
                .map(|part| Rectangle {
                    x: part.x as i16,
                    y: part.y as i16,
                    width: part.width.max(0) as u16,
                    height: part.height.max(0) as u16,
                })
                .collect();
            x.shape_rectangles(
                SO::SET,
                SK::BOUNDING,
                ClipOrdering::UNSORTED,
                id,
                0,
                0,
                &parts,
            )?
            .check()?;
        }
        Ok(())
    };
    if let Err(err) = cut() {
        log::warn!("the shadow of a window: {err:#}");
    }
}
