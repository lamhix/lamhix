//! Pressing Ctrl+V, or a terminal's Ctrl+Shift+V, in the app in front on Wayland, where each
//! desktop has its own way for an app to press keys: sway and Hyprland let any bring a
//! keyboard, KDE those whose menu entry asks for it, and GNOME those that the user allows,
//! once.

use std::io::Write as _;
use std::os::fd::AsFd as _;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::{Duration, Instant};

use ashpd::desktop::PersistMode;
use ashpd::desktop::remote_desktop::{DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use lamhix_core::linux_apps::PasteKeys;
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_keyboard::KeymapFormat;
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_misc::zwp_virtual_keyboard_v1::client::{
    zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
    zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
};
use wayland_protocols_plasma::fake_input::client::org_kde_kwin_fake_input::OrgKdeKwinFakeInput;

/// The numbers of the keys on every keyboard: some apps go by them, not by the letter.
const CTRL: u32 = 29;
const SHIFT: u32 = 42;
const V: u32 = 47;
const C: u32 = 46;

/// Ctrl+C.
const COPY: &[(u32, u32)] = &[(CTRL, 1), (C, 1), (C, 0), (CTRL, 0)];

/// Which keys go down (1) and up (0), one after the other.
fn presses(in_terminal: bool) -> &'static [(u32, u32)] {
    match in_terminal {
        true => &[(CTRL, 1), (SHIFT, 1), (V, 1), (V, 0), (SHIFT, 0), (CTRL, 0)],
        false => &[(CTRL, 1), (V, 1), (V, 0), (CTRL, 0)],
    }
}

/// A keyboard with only those, and the other modifiers, which are never pressed: without
/// them GTK takes Ctrl+V for a plain V. X11 counts keys from 8.
const KEYMAP: &str = r#"xkb_keymap {
    xkb_keycodes "lamhix" { minimum = 8; maximum = 255; 
        <CTRL> = 37; <V> = 55; <C> = 54; <SHIFT> = 50; <ALT> = 64; <SUPER> = 133; };
    xkb_types "lamhix" { include "complete" };
    xkb_compatibility "lamhix" { include "complete" };
    xkb_symbols "lamhix" {
        key <CTRL> { [ Control_L ] };
        key <V> { [ v, V ] };
        key <C> { [ c, C ] };
        key <SHIFT> { [ Shift_L ] };
        key <ALT> { [ Alt_L ] };
        key <SUPER> { [ Super_L ] };
        modifier_map Control { <CTRL> };
        modifier_map Shift { <SHIFT> };
        modifier_map Mod1 { <ALT> };
        modifier_map Mod4 { <SUPER> };
    };
};"#;

/// How the last paste went, from the moment it is asked for.
static LAST: AtomicU8 = AtomicU8::new(DONE);
const DONE: u8 = 0;
const UNDER_WAY: u8 = 1;
const FAILED: u8 = 2;

/// Whether the keys of the last paste were pressed; `None` while that isn't known. The first
/// time, GNOME waits for the user's answer.
pub fn pasted() -> Option<bool> {
    match LAST.load(Ordering::Relaxed) {
        UNDER_WAY => None,
        last => Some(last == DONE),
    }
}

/// Returns at once: a thread does it.
pub fn paste() {
    LAST.store(UNDER_WAY, Ordering::Relaxed);
    std::thread::spawn(|| {
        let keys = crate::linux_windows::paste_keys();
        log::info!("pasting with {keys:?}");
        let pressed = press(presses(keys != PasteKeys::CtrlV));
        if let Err(err) = &pressed {
            log::warn!("could not paste: {err:#}");
        }
        LAST.store(
            if pressed.is_ok() { DONE } else { FAILED },
            Ordering::Relaxed,
        );
    });
}

/// Copy what is selected in the app in front. Where the desktop would ask the user first,
/// it isn't done: that question is for pasting.
pub fn copy() {
    std::thread::spawn(|| {
        if let Err(err) = press(COPY) {
            log::info!("could not copy: {err:#}");
        }
    });
}

struct Desktop;
delegate_noop!(Desktop: ignore OrgKdeKwinFakeInput);
delegate_noop!(Desktop: ignore WlSeat);
delegate_noop!(Desktop: ignore ZwpVirtualKeyboardManagerV1);
delegate_noop!(Desktop: ignore ZwpVirtualKeyboardV1);
impl Dispatch<WlRegistry, GlobalListContents> for Desktop {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: <WlRegistry as wayland_client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

fn press(presses: &[(u32, u32)]) -> anyhow::Result<()> {
    let connection = Connection::connect_to_env()?;
    let (globals, mut queue) = registry_queue_init::<Desktop>(&connection)?;
    let handle = queue.handle();
    if let Ok(manager) = globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(&handle, 1..=1, ()) {
        let seat: WlSeat = globals.bind(&handle, 1..=1, ())?;
        let keyboard = manager.create_virtual_keyboard(&seat, &handle, ());
        let (file, size) = keymap()?;
        keyboard.keymap(KeymapFormat::XkbV1.into(), file.as_fd(), size);
        let start = Instant::now();
        let mut held = 0;
        for &(key, down) in presses {
            // Apps see another keyboard come, press and go: time for each of them.
            queue.roundtrip(&mut Desktop)?;
            std::thread::sleep(Duration::from_millis(15));
            keyboard.key(start.elapsed().as_millis() as u32, key, down);
            // As X11 counts the modifiers held.
            let modifier = match key {
                CTRL => 4,
                SHIFT => 1,
                _ => continue,
            };
            held = if down == 1 {
                held | modifier
            } else {
                held & !modifier
            };
            keyboard.modifiers(held, 0, 0, 0);
        }
        queue.roundtrip(&mut Desktop)?;
        std::thread::sleep(Duration::from_millis(50));
        keyboard.destroy();
        queue.roundtrip(&mut Desktop)?;
        return Ok(());
    }
    // From version 4 on it has keys.
    if let Ok(keyboard) = globals.bind::<OrgKdeKwinFakeInput, _, _>(&handle, 4..=4, ()) {
        keyboard.authenticate("Lamhix".into(), "to paste what you picked".into());
        for &(key, down) in presses {
            keyboard.keyboard_key(key, down);
        }
        queue.roundtrip(&mut Desktop)?;
        return Ok(());
    }
    futures_lite::future::block_on(press_as_remote(presses))
}

/// [`KEYMAP`] as desktops take it: a file, with a zero at its end.
fn keymap() -> anyhow::Result<(std::fs::File, u32)> {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from);
    let folder = folder.unwrap_or_else(std::env::temp_dir);
    let path = folder.join(format!("lamhix-keymap-{}", std::process::id()));
    let mut file = std::fs::File::options()
        .read(true)
        .write(true)
        .create_new(true)
        .open(&path)?;
    // It lives on for as long as somebody has it open.
    std::fs::remove_file(&path)?;
    file.write_all(KEYMAP.as_bytes())?;
    file.write_all(&[0])?;
    Ok((file, KEYMAP.len() as u32 + 1))
}

/// The user said no: not to be asked with every paste.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// As an app that controls the computer from afar does. The desktop asks the user the first
/// time and gives a token, with which it doesn't ask again.
async fn press_as_remote(presses: &[(u32, u32)]) -> anyhow::Result<()> {
    let copies = presses == COPY;
    if REFUSED.load(Ordering::Relaxed) {
        if !copies {
            tell_copied();
        }
        anyhow::bail!("the user did not allow it");
    }
    let file = lamhix_core::data_dir().map(|folder| folder.join("paste-token"));
    let token = file
        .as_ref()
        .and_then(|file| std::fs::read_to_string(file).ok());

    if copies && token.is_none() {
        anyhow::bail!("the desktop would ask first");
    }

    let portal = RemoteDesktop::new().await?;
    if portal.version() < 2 {
        tell_copied();
        anyhow::bail!("this desktop would ask each time");
    }
    if token.is_none() {
        crate::native::notify(
            "Let Lamhix paste for you".into(),
            "Your desktop asks whether Lamhix may press keys. Turn on Allow Remote Interaction, \
             then Share. It asks only once."
                .into(),
        );
    }
    let session = portal.create_session(Default::default()).await?;
    let options = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(token.as_deref());
    portal.select_devices(&session, options).await?.response()?;
    let asked = Instant::now();
    let started = portal.start(&session, None, Default::default()).await?;
    let started = match started.response() {
        Ok(started) => started,
        Err(err) => {
            REFUSED.store(true, Ordering::Relaxed);
            tell_copied();
            return Err(err.into());
        }
    };
    if let (Some(file), Some(token)) = (file, started.restore_token()) {
        std::fs::write(file, token)?;
    }
    if asked.elapsed() > Duration::from_secs(1) {
        // The question is still going away.
        std::thread::sleep(Duration::from_millis(400));
    }
    for &(key, down) in presses {
        // By what they mean here, whatever the keyboard.
        let key = match key {
            CTRL => 0xFFE3,
            SHIFT => 0xFFE1,
            C => 0x63,
            _ => 0x76,
        };
        let state = match down {
            1 => KeyState::Pressed,
            _ => KeyState::Released,
        };
        portal
            .notify_keyboard_keysym(&session, key, state, Default::default())
            .await?;
    }
    session.close().await?;
    Ok(())
}

fn tell_copied() {
    crate::native::notify("Copied".into(), "Press Ctrl + V to paste it.".into());
}
