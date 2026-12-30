use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use gpui::Window;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, XIEventMask};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ConnectionExt, EventMask, GrabMode, InputFocus, MapState,
    PropMode,
};
use x11rb::wrapper::ConnectionExt as _;

static BEFORE: Mutex<Option<u32>> = Mutex::new(None);

static FOLLOW: AtomicBool = AtomicBool::new(false);

pub fn give_next(window: u32) {
    *BEFORE.lock().unwrap_or_else(|err| err.into_inner()) = Some(window);
}

pub fn give_to_pointed() {
    FOLLOW.store(true, Ordering::Relaxed);
}

pub fn take(window: &Window) {
    if let Some(ours) = id(window) {
        std::thread::spawn(move || {
            if let Err(err) = take_for(ours) {
                log::warn!("could not take the keyboard: {err:#}");
            }
        });
    }
}

pub fn give_back(window: &Window) {
    let before = BEFORE.lock().unwrap_or_else(|err| err.into_inner()).take();
    let Some(ours) = id(window) else { return };
    if !FOLLOW.swap(false, Ordering::Relaxed)
        && let Err(err) = hold_pointer(ours)
    {
        log::info!("could not hold the pointer: {err:#}");
    }
    if let Some(before) = before
        && let Err(err) = give_to(before, ours)
    {
        log::info!("could not give the keyboard back: {err:#}");
    }
    if let Err(err) = tell_the_time() {
        log::info!("could not tell the window manager the time: {err:#}");
    }
}

fn tell_the_time() -> anyhow::Result<()> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    let closed = x.intern_atom(false, b"_LAMHIX_CLOSED")?.reply()?.atom;
    x.change_property32(PropMode::REPLACE, root, closed, AtomEnum::CARDINAL, &[1])?
        .check()?;
    Ok(())
}

pub fn still_ours(window: &Window) -> bool {
    let focus = || -> anyhow::Result<u32> {
        let (x, _) = x11rb::connect(None)?;
        Ok(x.get_input_focus()?.reply()?.focus)
    };
    id(window).is_some_and(|ours| focus().is_ok_and(|focus| focus == ours))
}

pub fn press_outside(window: &Window) -> Option<impl Future<Output = bool> + use<>> {
    let ours = id(window)?;
    let (pressed, outside) = async_channel::bounded(1);
    std::thread::spawn(move || match wait_for_press(ours) {
        Ok(true) => {
            let _ = pressed.try_send(());
        }
        Ok(false) => {}
        Err(err) => log::info!("could not look for clicks outside: {err:#}"),
    });
    Some(async move { outside.recv().await.is_ok() })
}

fn wait_for_press(ours: u32) -> anyhow::Result<bool> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    let closing = ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY);
    x.change_window_attributes(ours, &closing)?.check()?;
    x.xinput_xi_query_version(2, 2)?.reply()?;
    let events = xinput::EventMask {
        deviceid: 1,
        mask: vec![XIEventMask::RAW_BUTTON_PRESS],
    };
    x.xinput_xi_select_events(root, &[events])?.check()?;
    loop {
        match x.wait_for_event()? {
            Event::XinputRawButtonPress(press) if (1..=3).contains(&press.detail) => {
                let (size, at) = (x.get_geometry(ours)?, x.query_pointer(ours)?);
                let (size, at) = (size.reply()?, at.reply()?);
                let inside = (0..i32::from(size.width)).contains(&at.win_x.into())
                    && (0..i32::from(size.height)).contains(&at.win_y.into());
                if !inside {
                    return Ok(true);
                }
            }
            Event::DestroyNotify(gone) if gone.window == ours => return Ok(false),
            _ => {}
        }
    }
}

pub fn id(window: &Window) -> Option<u32> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(handle.window.get()),
        _ => None,
    }
}

fn take_for(ours: u32) -> anyhow::Result<()> {
    let (x, _) = x11rb::connect(None)?;
    for _ in 0..50 {
        if x.get_window_attributes(ours)?.reply()?.map_state == MapState::VIEWABLE {
            let before = x.get_input_focus()?.reply()?.focus;
            *BEFORE.lock().unwrap_or_else(|err| err.into_inner()) =
                (before > 1 && before != ours).then_some(before);
            x.set_input_focus(InputFocus::POINTER_ROOT, ours, x11rb::CURRENT_TIME)?
                .check()?;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    anyhow::bail!("the window did not appear")
}

fn hold_pointer(ours: u32) -> anyhow::Result<()> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    let (free, none) = (GrabMode::ASYNC, x11rb::NONE);
    let now = x11rb::CURRENT_TIME;
    x.grab_pointer(
        false,
        root,
        EventMask::NO_EVENT,
        free,
        free,
        none,
        none,
        now,
    )?
    .reply()?;
    std::thread::spawn(move || {
        let there = || -> anyhow::Result<bool> {
            Ok(x.get_window_attributes(ours)?.reply()?.map_state == MapState::VIEWABLE)
        };
        for _ in 0..50 {
            if !there().unwrap_or(false) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = x.ungrab_pointer(now).map(|sent| sent.check());
    });
    Ok(())
}

fn give_to(before: u32, ours: u32) -> anyhow::Result<()> {
    let (x, _) = x11rb::connect(None)?;
    if x.get_input_focus()?.reply()?.focus == ours {
        x.set_input_focus(InputFocus::PARENT, before, x11rb::CURRENT_TIME)?
            .check()?;
        x.flush()?;
    }
    Ok(())
}
