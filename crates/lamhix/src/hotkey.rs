//! Global hotkeys: the one that shows the launcher (Alt+Space unless settings say
//! otherwise), and the ones the user gave to single results (`[hotkeys]` in settings.toml).
//!
//! Works on Windows, macOS and X11. Wayland has no global hotkey API for normal clients;
//! there users bind a compositor shortcut to `lamhix toggle`.

use std::collections::BTreeMap;
use std::time::Instant;

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, Global, Keystroke, Subscription};

const DEFAULT: &str = "Alt+Space";

/// What a hotkey does.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Launcher,
    /// Opens or runs the result with this id.
    Item(String),
}

/// Keeps the hotkeys registered for as long as the app runs.
struct Registration {
    manager: GlobalHotKeyManager,
    bound: Vec<(HotKey, Target)>,
    /// Results whose hotkey another app holds, or that isn't valid.
    failed: Vec<String>,
}
impl Global for Registration {}

pub fn init(cx: &mut App) {
    let manager = match GlobalHotKeyManager::new() {
        Ok(manager) => manager,
        Err(err) => {
            log::warn!("global hotkeys unavailable: {err}");
            return;
        }
    };

    // The callback runs on the hotkey backend's thread; forward to GPUI's foreground executor.
    let (tx, rx) = async_channel::unbounded::<(u32, Instant)>();
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = tx.try_send((event.id, Instant::now()));
        }
    }));
    cx.set_global(Registration {
        manager,
        bound: Vec::new(),
        failed: Vec::new(),
    });
    apply(cx);

    cx.spawn(async move |cx| {
        while let Ok((id, pressed_at)) = rx.recv().await {
            cx.update(|cx| {
                let target = cx
                    .global::<Registration>()
                    .bound
                    .iter()
                    .find(|(hotkey, _)| hotkey.id() == id)
                    .map(|(_, target)| target.clone());
                match target {
                    Some(Target::Launcher) => crate::launcher::toggle(pressed_at, cx),
                    Some(Target::Item(id)) => crate::launcher::run_hotkey(&id, pressed_at, cx),
                    None => {}
                }
            });
        }
    })
    .detach();
}

/// Let go of every hotkey while a new one is being recorded, so pressing one of them there
/// is recorded instead of acting. [`apply`] takes them back.
pub fn suspend(cx: &mut App) {
    if !cx.has_global::<Registration>() {
        return;
    }
    let registration = cx.global_mut::<Registration>();
    for (hotkey, _) in registration.bound.drain(..) {
        let _ = registration.manager.unregister(hotkey);
    }
}

/// Register the hotkeys in the settings, in place of the ones registered now.
pub fn apply(cx: &mut App) {
    suspend(cx);
    if !cx.has_global::<Registration>() {
        return;
    }
    let settings = crate::config::get(cx);
    let launcher = settings.hotkey.parse::<HotKey>().unwrap_or_else(|err| {
        log::error!(
            "hotkey \"{}\" is not valid ({err}); using {DEFAULT}",
            settings.hotkey
        );
        DEFAULT.parse().expect("the default hotkey parses")
    });
    let mut wanted = vec![(launcher, Target::Launcher)];
    let mut failed = Vec::new();
    for (id, spec) in &settings.hotkeys {
        match spec.parse::<HotKey>() {
            Ok(hotkey) if wanted.iter().all(|(other, _)| other.id() != hotkey.id()) => {
                wanted.push((hotkey, Target::Item(id.clone())));
            }
            Ok(_) => {
                log::warn!("hotkey {spec} is used twice; {id} doesn't get it");
                failed.push(id.clone());
            }
            Err(err) => {
                log::error!("hotkey \"{spec}\" for {id} is not valid: {err}");
                failed.push(id.clone());
            }
        }
    }
    let registration = cx.global_mut::<Registration>();
    for (hotkey, target) in wanted {
        match registration.manager.register(hotkey) {
            Ok(()) => {
                match &target {
                    Target::Launcher => log::info!("{hotkey} opens the launcher"),
                    Target::Item(id) => log::info!("{hotkey} is for {id}"),
                }
                registration.bound.push((hotkey, target));
            }
            Err(err) => {
                log::warn!("could not register {hotkey} (is another app using it?): {err}");
                if let Target::Item(id) = target {
                    failed.push(id);
                }
            }
        }
    }
    registration.failed = failed;
}

/// Whether the hotkey of the result `id` could not be registered.
pub fn failed(id: &str, cx: &App) -> bool {
    cx.try_global::<Registration>()
        .is_some_and(|registration| registration.failed.iter().any(|failed| failed == id))
}

/// Why `spec` can't be the hotkey of `id` (`None`: the launcher itself), if it can't. Asked
/// while recording, when none of ours are registered.
pub fn problem(spec: &str, id: Option<&str>, cx: &App) -> Option<String> {
    let settings = crate::config::get(cx);
    match conflict(spec, id, &settings.hotkey, &settings.hotkeys) {
        Some(Conflict::Invalid) => Some(format!("{spec} can't be used as a hotkey.")),
        Some(Conflict::Everyday) => {
            Some(format!("{spec} is needed in every app. Try another one."))
        }
        Some(Conflict::Launcher) => Some(format!("{spec} already opens Lamhix.")),
        Some(Conflict::Item(other)) => {
            let title = crate::launcher::item_title(&other, cx);
            Some(format!("{spec} is already for {title}."))
        }
        // Another app may hold it: the only way to know is to try.
        None => {
            let manager = &cx.try_global::<Registration>()?.manager;
            let hotkey = spec.parse::<HotKey>().ok()?;
            match manager.register(hotkey) {
                Ok(()) => {
                    let _ = manager.unregister(hotkey);
                    None
                }
                Err(err) => {
                    log::info!("{spec} can't be registered: {err}");
                    Some(format!("Another app already uses {spec}. Try another one."))
                }
            }
        }
    }
}

#[derive(Debug, PartialEq)]
enum Conflict {
    Invalid,
    /// Copy, paste and the like: taking them would break every app.
    Everyday,
    Launcher,
    Item(String),
}

fn conflict(
    spec: &str,
    id: Option<&str>,
    launcher: &str,
    hotkeys: &BTreeMap<String, String>,
) -> Option<Conflict> {
    let Ok(wanted) = spec.parse::<HotKey>() else {
        return Some(Conflict::Invalid);
    };
    let same = |other: &str| {
        other
            .parse::<HotKey>()
            .is_ok_and(|other| other.id() == wanted.id())
    };
    let primary = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    if ["A", "C", "S", "V", "X", "Z"]
        .iter()
        .any(|key| same(&format!("{primary}+{key}")))
    {
        return Some(Conflict::Everyday);
    }
    if id.is_some() && same(launcher) {
        return Some(Conflict::Launcher);
    }
    hotkeys
        .iter()
        .find(|(other, spec)| Some(other.as_str()) != id && same(spec))
        .map(|(other, _)| Conflict::Item(other.clone()))
}

/// What a key press while recording means.
pub enum Recorded {
    /// Esc: keep what was set before.
    Cancel,
    /// A combination, as settings.toml writes it.
    Spec(String),
}

/// Take the next key presses for a new hotkey, before anything else in the window sees
/// them. Records until the subscription is dropped; call [`apply`] then.
pub fn record(
    cx: &mut App,
    mut on_press: impl FnMut(Recorded, &mut App) + 'static,
) -> Subscription {
    suspend(cx);
    cx.intercept_keystrokes(move |event, _, cx| {
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        log::debug!("hotkey key: {keystroke:?}");
        if keystroke.key == "escape" && !keystroke.modifiers.modified() {
            on_press(Recorded::Cancel, cx);
        } else if let Some(spec) = spec(keystroke) {
            on_press(Recorded::Spec(spec), cx);
        }
    })
}

/// A key press as a hotkey for settings.toml ("Ctrl+Shift+K"); `None` for modifier keys
/// alone and keys a global hotkey can't use.
fn spec(keystroke: &Keystroke) -> Option<String> {
    let key = keystroke.key.as_str();
    let main = match key {
        "space" => "Space".to_string(),
        "enter" => "Enter".to_string(),
        "backspace" => "Backspace".to_string(),
        "tab" => "Tab".to_string(),
        "up" => "ArrowUp".to_string(),
        "down" => "ArrowDown".to_string(),
        "left" => "ArrowLeft".to_string(),
        "right" => "ArrowRight".to_string(),
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => k.to_uppercase(),
        k if k.starts_with('f') && k[1..].parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)) => {
            k.to_uppercase()
        }
        _ => return None,
    };
    let m = &keystroke.modifiers;
    // A plain or shifted letter would fire while typing anywhere; function keys are fine.
    let function_key = main.len() > 1 && main.starts_with('F');
    if !function_key && !(m.control || m.alt || m.platform) {
        return None;
    }
    let mut parts = Vec::new();
    if m.control {
        parts.push("Ctrl");
    }
    if m.alt {
        // The key's own name on each keyboard; the hotkey parser takes both.
        parts.push(if cfg!(target_os = "macos") {
            "Option"
        } else {
            "Alt"
        });
    }
    if m.shift {
        parts.push("Shift");
    }
    if m.platform {
        parts.push(if cfg!(target_os = "macos") {
            "Cmd"
        } else {
            "Super"
        });
    }
    parts.push(&main);
    Some(parts.join("+"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Modifiers;

    fn key(key: &str, modifiers: Modifiers) -> Keystroke {
        Keystroke {
            modifiers,
            key: key.into(),
            key_char: None,
        }
    }

    #[test]
    fn key_presses_become_hotkeys() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let ctrl_shift = Modifiers {
            control: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            spec(&key("space", alt)).as_deref(),
            Some(if cfg!(target_os = "macos") {
                "Option+Space"
            } else {
                "Alt+Space"
            })
        );
        assert_eq!(spec(&key("k", ctrl_shift)).as_deref(), Some("Ctrl+Shift+K"));
        assert_eq!(
            spec(&key("f9", Modifiers::default())).as_deref(),
            Some("F9")
        );
        assert_eq!(spec(&key("f9", shift)).as_deref(), Some("Shift+F9"));
        // These would fire while typing.
        assert_eq!(spec(&key("k", Modifiers::default())), None);
        assert_eq!(spec(&key("f", shift)), None);
        assert_eq!(spec(&key("space", shift)), None);
        assert_eq!(spec(&key("alt", alt)), None);
    }

    #[test]
    fn one_hotkey_does_one_thing() {
        let hotkeys = BTreeMap::from([("cmd:lock".to_string(), "Ctrl+Alt+L".to_string())]);
        let check = |spec: &str, id| conflict(spec, id, "Alt+Space", &hotkeys);
        assert_eq!(check("Ctrl+Alt+K", Some("steam")), None);
        // Written another way, still the same keys.
        assert_eq!(
            check("Alt+Ctrl+L", Some("steam")),
            Some(Conflict::Item("cmd:lock".into()))
        );
        assert_eq!(check("Ctrl+Alt+L", Some("cmd:lock")), None);
        assert_eq!(
            check("Ctrl+Alt+L", None),
            Some(Conflict::Item("cmd:lock".into()))
        );
        assert_eq!(check("Alt+Space", Some("steam")), Some(Conflict::Launcher));
        assert_eq!(check("Alt+Space", None), None);
        let copy = if cfg!(target_os = "macos") {
            "Cmd+C"
        } else {
            "Ctrl+C"
        };
        assert_eq!(check(copy, Some("steam")), Some(Conflict::Everyday));
        assert_eq!(check("Nope+", None), Some(Conflict::Invalid));
    }
}
