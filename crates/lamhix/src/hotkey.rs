//! Global hotkeys: the one that shows the launcher (Alt+Space, on macOS Cmd+Space, unless
//! settings say otherwise), and the ones the user gave to single results (`[hotkeys]` in settings.toml).
//! Those can have two steps: "Alt+O then W" is Alt+O, let go, and W.
//!
//! On Windows, macOS and X11 Lamhix takes the keys itself. On Wayland only the desktop can,
//! so it is told to (`desktop_keys`); where that can't be done, users bind a key to
//! `lamhix toggle` in its settings.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::{Duration, Instant};

use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use gpui::{App, AppContext as _, Global, Keystroke, Subscription, Task};
use lamhix_core::preferences as prefs;
use lamhix_core::settings::HOTKEY as DEFAULT;
pub use lamhix_core::shortcuts::THEN;
use lamhix_core::shortcuts::{READY, READY_MOUSE};

#[cfg(target_os = "linux")]
use crate::desktop_keys::DesktopKeys;

/// How long after its first step a hotkey waits for the second.
const SECOND_STEP: Duration = Duration::from_secs(2);
/// A hotkey just recorded is often still held down, and would act by repeating: hotkeys
/// do nothing until none came for this long.
const SETTLE: Duration = Duration::from_millis(700);

/// A hotkey from settings.toml.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Keys {
    first: HotKey,
    second: Option<HotKey>,
}

impl Keys {
    fn parse(spec: &str) -> Result<Self, global_hotkey::hotkey::HotKeyParseError> {
        Ok(match spec.split_once(THEN) {
            Some((first, second)) => Self {
                first: first.parse()?,
                second: Some(second.parse()?),
            },
            None => Self {
                first: spec.parse()?,
                second: None,
            },
        })
    }

    /// Whether both can't be used: one is the other, or the start of the other.
    fn clash(&self, other: &Self) -> bool {
        self.first.id() == other.first.id()
            && match (self.second, other.second) {
                (Some(a), Some(b)) => a.id() == b.id(),
                _ => true,
            }
    }
}

/// What a hotkey does.
#[derive(Clone, Debug, PartialEq)]
enum Target {
    Launcher,
    /// Opens or runs the result with this id.
    Item(String),
    /// Waits for one of these second steps, each for a result.
    Steps(Vec<(HotKey, String)>),
}

/// The second steps being waited for. Registered only meanwhile, as they are often plain
/// letters.
struct Waiting {
    steps: Vec<(HotKey, String)>,
    /// Those of them that are registered; the others already were, for something else.
    registered: Vec<HotKey>,
    _timeout: Task<()>,
}

/// Who takes the keys.
enum Manager {
    System(GlobalHotKeyManager),
    /// With the hotkeys it is to have, which it gets by [`Manager::send`]. Those it refuses
    /// come back later, to [`refused`].
    #[cfg(target_os = "linux")]
    Desktop(DesktopKeys, RefCell<Vec<HotKey>>),
}

impl Manager {
    fn register(&self, hotkey: HotKey) -> Result<(), global_hotkey::Error> {
        match self {
            Self::System(manager) => manager.register(hotkey),
            #[cfg(target_os = "linux")]
            Self::Desktop(_, wanted) => {
                wanted.borrow_mut().push(hotkey);
                Ok(())
            }
        }
    }

    fn unregister(&self, hotkey: HotKey) {
        match self {
            Self::System(manager) => {
                let _ = manager.unregister(hotkey);
            }
            #[cfg(target_os = "linux")]
            Self::Desktop(_, wanted) => wanted.borrow_mut().retain(|it| it.id() != hotkey.id()),
        }
    }

    /// The hotkeys are the ones they should be now.
    fn send(&self) {
        #[cfg(target_os = "linux")]
        if let Self::Desktop(desktop, wanted) = self {
            desktop.set(wanted.borrow().clone());
        }
    }

    /// Whether no other app has it. Asked while none of ours are registered.
    fn free(&self, hotkey: HotKey) -> bool {
        match self {
            Self::System(manager) => match manager.register(hotkey) {
                Ok(()) => {
                    let _ = manager.unregister(hotkey);
                    true
                }
                Err(err) => {
                    log::info!("{hotkey} can't be registered: {err}");
                    false
                }
            },
            #[cfg(target_os = "linux")]
            Self::Desktop(desktop, _) => desktop.free(hotkey),
        }
    }
}

/// Keeps the hotkeys registered for as long as the app runs.
struct Registration {
    manager: Manager,
    bound: Vec<(HotKey, Target)>,
    /// Results whose hotkey another app holds, or that isn't valid.
    failed: Vec<String>,
    /// Whether another app holds the launcher's.
    launcher_failed: bool,
    /// Whether macOS gives the launcher's to Spotlight, and whether that was said.
    spotlight: bool,
    spotlight_told: bool,
    waiting: Option<Waiting>,
    /// Until when hotkeys do nothing, after one was recorded.
    quiet_until: Option<Instant>,
}
impl Global for Registration {}

impl Registration {
    /// Unregister all of them, still to be sent.
    fn let_go(&mut self) {
        self.stop_waiting();
        for (hotkey, _) in self.bound.drain(..) {
            self.manager.unregister(hotkey);
        }
    }

    /// Another app has `hotkey`.
    fn fail(&mut self, hotkey: &HotKey, target: Target) {
        match target {
            Target::Launcher => {
                self.launcher_failed = true;
                tell_taken(hotkey);
            }
            Target::Item(id) => self.failed.push(id),
            Target::Steps(steps) => self.failed.extend(steps.into_iter().map(|(_, id)| id)),
        }
    }

    fn stop_waiting(&mut self) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        for hotkey in waiting.registered {
            self.manager.unregister(hotkey);
        }
        self.manager.send();
    }
}

pub fn init(cx: &mut App) {
    // The callback runs on the hotkey backend's thread; forward to GPUI's foreground executor.
    let (tx, rx) = async_channel::unbounded::<(u32, Instant)>();
    let Some(manager) = manager(&tx, cx) else {
        return;
    };
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            let _ = tx.try_send((event.id, Instant::now()));
        }
    }));
    cx.set_global(Registration {
        manager,
        bound: Vec::new(),
        failed: Vec::new(),
        launcher_failed: false,
        spotlight: false,
        spotlight_told: false,
        waiting: None,
        quiet_until: None,
    });
    apply(cx);

    cx.spawn(async move |cx| {
        while let Ok((id, pressed_at)) = rx.recv().await {
            cx.update(|cx| pressed(id, pressed_at, cx));
        }
    })
    .detach();
}

#[cfg(target_os = "linux")]
fn manager(pressed: &async_channel::Sender<(u32, Instant)>, cx: &mut App) -> Option<Manager> {
    if crate::native::on_wayland() {
        let (tx, rx) = async_channel::unbounded();
        let Some(desktop) = DesktopKeys::new(pressed.clone(), tx) else {
            log::info!("no hotkeys on this desktop: bind a key to `lamhix toggle` in its settings");
            return None;
        };
        cx.spawn(async move |cx| {
            while let Ok(hotkeys) = rx.recv().await {
                cx.update(|cx| refused(&hotkeys, cx));
            }
        })
        .detach();
        cx.on_app_quit(|cx| {
            if let Some(Manager::Desktop(desktop, _)) =
                cx.try_global::<Registration>().map(|it| &it.manager)
            {
                desktop.end();
            }
            async {}
        })
        .detach();
        return Some(Manager::Desktop(desktop, RefCell::default()));
    }
    system_manager()
}
#[cfg(not(target_os = "linux"))]
fn manager(_: &async_channel::Sender<(u32, Instant)>, _: &mut App) -> Option<Manager> {
    system_manager()
}

fn system_manager() -> Option<Manager> {
    match GlobalHotKeyManager::new() {
        Ok(manager) => Some(Manager::System(manager)),
        Err(err) => {
            log::warn!("global hotkeys unavailable: {err}");
            None
        }
    }
}

/// Something else on this desktop uses these already.
#[cfg(target_os = "linux")]
fn refused(hotkeys: &[HotKey], cx: &mut App) {
    let registration = cx.global_mut::<Registration>();
    for refused in hotkeys {
        registration.manager.unregister(*refused);
        let at = |(hotkey, _): &(HotKey, Target)| hotkey.id() == refused.id();
        if let Some(at) = registration.bound.iter().position(at) {
            let (hotkey, target) = registration.bound.remove(at);
            registration.fail(&hotkey, target);
        }
    }
    cx.refresh_windows();
}

/// Runs a hotkey of which the desktop says that it was pressed (`lamhix hotkey <id>`).
pub fn run(id: u32, pressed_at: Instant, cx: &mut App) {
    if cx.has_global::<Registration>() {
        pressed(id, pressed_at, cx);
    }
}

fn pressed(id: u32, pressed_at: Instant, cx: &mut App) {
    let registration = cx.global_mut::<Registration>();
    if registration.quiet_until.is_some_and(|end| pressed_at < end) {
        registration.quiet_until = Some(pressed_at + SETTLE);
        return;
    }
    let second = registration.waiting.as_ref().and_then(|waiting| {
        let step = waiting.steps.iter().find(|(hotkey, _)| hotkey.id() == id);
        step.map(|(_, item)| Target::Item(item.clone()))
    });
    registration.stop_waiting();
    let target = second.or_else(|| {
        let bound = registration.bound.iter();
        let mut bound = bound.filter(|(hotkey, _)| hotkey.id() == id);
        bound.next().map(|(_, target)| target.clone())
    });
    match target {
        Some(Target::Launcher) => crate::launcher::toggle(pressed_at, cx),
        Some(Target::Item(id)) => crate::launcher::run_hotkey(&id, pressed_at, cx),
        Some(Target::Steps(steps)) => wait_for(id, steps, cx),
        None => {}
    }
}

/// The first step `first` was pressed: take the next key if it is one of `steps`.
fn wait_for(first: u32, steps: Vec<(HotKey, String)>, cx: &mut App) {
    let timeout = cx.spawn(async move |cx| {
        cx.background_executor().timer(SECOND_STEP).await;
        cx.update(|cx| cx.global_mut::<Registration>().stop_waiting());
    });
    let registration = cx.global_mut::<Registration>();
    let mut held = registration.bound.iter().map(|(hotkey, _)| hotkey);
    let held = held.find(|hotkey| hotkey.id() == first).map(|h| h.mods);
    // Someone quick still holds the first step's Alt.
    let quick: Vec<(HotKey, String)> = steps
        .iter()
        .filter(|(step, _)| step.mods.is_empty())
        .map(|(step, item)| (HotKey::new(held, step.key), item.clone()))
        .filter(|(step, _)| step.id() != first && steps.iter().all(|(s, _)| s.id() != step.id()))
        .collect();
    let steps: Vec<_> = steps.into_iter().chain(quick).collect();
    let registered = steps
        .iter()
        .map(|(step, _)| *step)
        .filter(|step| registration.manager.register(*step).is_ok())
        .collect();
    registration.manager.send();
    log::debug!("waiting for the second step");
    registration.waiting = Some(Waiting {
        steps,
        registered,
        _timeout: timeout,
    });
}

/// Let go of every hotkey while a new one is being recorded, so pressing one of them there
/// is recorded instead of acting. [`apply`] takes them back.
pub fn suspend(cx: &mut App) {
    if cx.has_global::<Registration>() {
        let registration = cx.global_mut::<Registration>();
        registration.let_go();
        registration.manager.send();
    }
}

/// Register the hotkeys in the settings, in place of the ones registered now.
pub fn apply(cx: &mut App) {
    if !cx.has_global::<Registration>() {
        return;
    }
    cx.global_mut::<Registration>().let_go();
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
        let keys = match Keys::parse(spec) {
            Ok(keys) => keys,
            Err(err) => {
                log::error!("hotkey \"{spec}\" for {id} is not valid: {err}");
                failed.push(id.clone());
                continue;
            }
        };
        let same = wanted
            .iter_mut()
            .find(|(other, _)| other.id() == keys.first.id());
        match (same, keys.second) {
            (None, None) => wanted.push((keys.first, Target::Item(id.clone()))),
            (None, Some(second)) => {
                wanted.push((keys.first, Target::Steps(vec![(second, id.clone())])));
            }
            (Some((_, Target::Steps(steps))), Some(second))
                if steps.iter().all(|(other, _)| other.id() != second.id()) =>
            {
                steps.push((second, id.clone()));
            }
            _ => {
                log::warn!("hotkey {spec} is used twice; {id} doesn't get it");
                failed.push(id.clone());
            }
        }
    }
    let registration = cx.global_mut::<Registration>();
    registration.failed = failed;
    registration.launcher_failed = false;
    for (hotkey, target) in wanted {
        match registration.manager.register(hotkey) {
            Ok(()) => {
                match &target {
                    Target::Launcher => log::info!("{hotkey} opens the launcher"),
                    Target::Item(id) => log::info!("{hotkey} is for {id}"),
                    Target::Steps(steps) => {
                        for (step, id) in steps {
                            log::info!("{hotkey}{THEN}{step} is for {id}");
                        }
                    }
                }
                registration.bound.push((hotkey, target));
            }
            Err(err) => {
                log::warn!("could not register {hotkey} (is another app using it?): {err}");
                registration.fail(&hotkey, target);
            }
        }
    }
    registration.manager.send();
    look_for_spotlight(cx);
}

/// See whether Spotlight still has the launcher's keys, and take them once it let go.
pub fn look_for_spotlight(cx: &mut App) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let asked = cx.background_spawn(async { lamhix_core::spotlight::has_cmd_space() });
    cx.spawn(async move |cx| {
        let has = asked.await;
        cx.update(|cx| {
            if !cx.has_global::<Registration>() {
                return;
            }
            let registration = cx.global_mut::<Registration>();
            // A new one is being recorded.
            if registration.bound.is_empty() {
                return;
            }
            let cmd_space = "Cmd+Space".parse::<HotKey>().map(|keys| keys.id()).ok();
            let mut bound = registration.bound.iter();
            let has = has
                && bound.any(|(hotkey, target)| {
                    *target == Target::Launcher && Some(hotkey.id()) == cmd_space
                });
            let changed = std::mem::replace(&mut registration.spotlight, has) != has;
            let tell = has && !std::mem::replace(&mut registration.spotlight_told, has);
            if changed {
                log::info!("Spotlight has the launcher's hotkey: {has}");
                cx.refresh_windows();
            }
            if changed && !has {
                apply(cx);
            }
            if tell {
                crate::native::notify(
                    "Cmd + Space still opens Spotlight".into(),
                    "Turn that off in System Settings > Keyboard > Keyboard Shortcuts > \
                     Spotlight, and it opens Lamhix."
                        .into(),
                );
            }
        });
    })
    .detach();
}

/// Whether Spotlight has the hotkey that opens Lamhix.
pub fn spotlight_has_it(cx: &App) -> bool {
    cx.try_global::<Registration>()
        .is_some_and(|registration| registration.spotlight)
}

/// Whether hotkeys work here at all: some Wayland desktops take them from their own
/// settings only.
pub fn supported() -> bool {
    #[cfg(target_os = "linux")]
    if crate::native::on_wayland() {
        return crate::desktop_keys::supported();
    }
    true
}

/// Whether another app has the hotkey that opens Lamhix.
pub fn launcher_failed(cx: &App) -> bool {
    cx.try_global::<Registration>()
        .is_some_and(|registration| registration.launcher_failed)
}

/// Without its hotkey Lamhix seems not to run at all, so say why nothing happens: dwm, for
/// one, keeps Alt+Space for itself.
fn tell_taken(hotkey: &HotKey) {
    let keys = hotkey.to_string().replace('+', " + ");
    crate::native::notify(
        format!("Another app uses {keys}"),
        "Open Lamhix from your apps and pick another hotkey in its settings.".into(),
    );
}

/// Whether the hotkey of the result `id` could not be registered.
pub fn failed(id: &str, cx: &App) -> bool {
    cx.try_global::<Registration>()
        .is_some_and(|registration| registration.failed.iter().any(|failed| failed == id))
}

/// Why `spec` can't be the hotkey of `id` (`None`: the launcher itself), if it can't. Asked
/// while recording, when none of ours are registered.
fn problem(spec: &str, id: Option<&str>, cx: &App) -> Option<String> {
    let settings = crate::config::get(cx);
    match conflict(spec, id, &settings.hotkey, &settings.hotkeys) {
        Some(Conflict::Invalid) => Some(format!("{spec} can't be used as a hotkey.")),
        Some(Conflict::Everyday) => {
            Some(format!("{spec} is needed in every app. Try another one."))
        }
        Some(Conflict::Launcher) => Some(format!("{spec} already opens Lamhix.")),
        Some(Conflict::Item(other)) => {
            let title = crate::launcher::item_title(&other, cx);
            let taken = settings.hotkeys.get(&other).map_or(spec, String::as_str);
            Some(format!("{taken} is already for {title}."))
        }
        // Another app may hold it: the only way to know is to try.
        None => {
            let manager = &cx.try_global::<Registration>()?.manager;
            let first = spec.split(THEN).next().unwrap_or(spec);
            (!manager.free(Keys::parse(spec).ok()?.first))
                .then(|| format!("Another app already uses {first}. Try another one."))
        }
    }
}

/// Whether `spec` can be the hotkey of `id` (`None`: the launcher) in the settings `doc`:
/// which other result has it there, or why it can't be used.
pub fn check(
    spec: &str,
    id: Option<&str>,
    doc: &prefs::Document,
    cx: &App,
) -> Result<Option<String>, String> {
    let launcher = prefs::get_str(doc, "hotkey").unwrap_or_else(|| DEFAULT.into());
    let hotkeys = prefs::entries(doc, "hotkeys").into_iter().collect();
    match conflict(spec, id, &launcher, &hotkeys) {
        Some(Conflict::Invalid) => Err(format!("{spec} can't be used as a hotkey.")),
        Some(Conflict::Everyday) => Err(format!("{spec} is needed in every app.")),
        Some(Conflict::Launcher) => Err(format!("{spec} already opens Lamhix.")),
        Some(Conflict::Item(other)) => Ok(Some(other)),
        None if is_ours(spec, cx) => Ok(None),
        // Another app may hold it: the only way to know is to try.
        None => {
            let first = spec.split(THEN).next().unwrap_or(spec);
            let free = cx.try_global::<Registration>().is_none_or(|registration| {
                Keys::parse(spec).is_ok_and(|keys| registration.manager.free(keys.first))
            });
            match free {
                true => Ok(None),
                false => Err(format!("Another app already uses {first}.")),
            }
        }
    }
}

/// Whether Lamhix holds these keys now, for something that lets go of them.
fn is_ours(spec: &str, cx: &App) -> bool {
    let settings = crate::config::get(cx);
    let mut set = settings.hotkeys.values().chain([&settings.hotkey]);
    Keys::parse(spec).is_ok_and(|keys| {
        set.any(|theirs| Keys::parse(theirs).is_ok_and(|one| one.first.id() == keys.first.id()))
    })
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
    let Ok(wanted) = Keys::parse(spec) else {
        return Some(Conflict::Invalid);
    };
    let same = |other: &str| Keys::parse(other).is_ok_and(|other| other.clash(&wanted));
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

/// Give the main commands the hotkeys Lamhix comes with, except those that have one and keys
/// that open something else, here or in another app; and the mouse the keys to move windows.
pub fn give_ready(cx: &mut App) {
    suspend(cx);
    let settings = crate::config::get(cx);
    let ready: Vec<(&str, &str)> = READY
        .iter()
        .copied()
        .filter(|(id, _)| supported() && !settings.hotkeys.contains_key(*id))
        .filter(|(id, spec)| match problem(spec, Some(id), cx) {
            Some(problem) => {
                log::info!("no ready hotkey for {id}: {problem}");
                false
            }
            None => true,
        })
        .collect();
    let mouse = settings.mouse_keys.is_empty() && crate::move_windows::mouse_works();
    let given = crate::config::change_quietly(cx, |doc| {
        for (id, spec) in ready {
            prefs::set_entry(doc, "hotkeys", None, id, spec);
        }
        if mouse {
            prefs::set_str(doc, "mouse_keys", READY_MOUSE);
        }
    });
    if let Err(err) = given {
        log::warn!("no ready hotkeys: {err:#}");
    }
    apply(cx);
}

/// What a key press while recording means.
pub enum Recorded {
    /// Esc: keep what was set before.
    Cancel,
    /// The hotkey, as settings.toml writes it. It can be used.
    Spec(String),
    /// The first step of a hotkey in two; the key after it is next.
    First(String),
    /// Why the keys can't be used. Still recording, after the first step if there is one.
    Problem(String),
}

type OnPress = Rc<dyn Fn(Recorded, &mut App)>;

/// What [`record`] has so far.
struct Recorder {
    /// The result it is for; `None` for the launcher's own, which has one step.
    id: Option<String>,
    /// The first step, when the next key is the second.
    first: Option<String>,
    on_press: OnPress,
}

impl Recorder {
    /// `spec` is all of it: hand it over if it can be used.
    fn finish(this: &RefCell<Self>, spec: String, cx: &mut App) {
        let recorder = this.borrow();
        let recorded = match problem(&spec, recorder.id.as_deref(), cx) {
            Some(problem) => Recorded::Problem(problem),
            None => Recorded::Spec(spec),
        };
        let on_press = recorder.on_press.clone();
        drop(recorder);
        if matches!(recorded, Recorded::Spec(_)) && cx.has_global::<Registration>() {
            cx.global_mut::<Registration>().quiet_until = Some(Instant::now() + SETTLE);
        }
        on_press(recorded, cx);
    }

    fn press(this: &RefCell<Self>, keystroke: &Keystroke, cx: &mut App) {
        let (first, id, on_press) = {
            let recorder = this.borrow();
            let id = recorder.id.clone();
            (recorder.first.clone(), id, recorder.on_press.clone())
        };
        let plain = !keystroke.modifiers.modified();
        if keystroke.key == "escape" && plain {
            on_press(Recorded::Cancel, cx);
            return;
        }
        if let Some(first) = first {
            if let Some(second) = second_step(keystroke, &first) {
                Self::finish(this, format!("{first}{THEN}{second}"), cx);
            }
            return;
        }
        let Some(spec) = spec(keystroke) else { return };
        let settings = crate::config::get(cx);
        if id.is_some() && starts_others(&spec, id.as_deref(), &settings.hotkey, &settings.hotkeys)
        {
            this.borrow_mut().first = Some(spec.clone());
            on_press(Recorded::First(spec), cx);
        } else {
            Self::finish(this, spec, cx);
        }
    }
}

/// Whether `spec` is already the first step of other hotkeys, so that it can only be the
/// first step of this one too.
fn starts_others(
    spec: &str,
    id: Option<&str>,
    launcher: &str,
    hotkeys: &BTreeMap<String, String>,
) -> bool {
    matches!(
        conflict(spec, id, launcher, hotkeys),
        Some(Conflict::Item(other)) if hotkeys[&other].contains(THEN)
    )
}

/// The key after `first`: any key will do, as it is only waited for a moment. `None` for
/// `first` itself, which repeats while it is held down.
fn second_step(keystroke: &Keystroke, first: &str) -> Option<String> {
    let spec = key_spec(keystroke)?;
    let (step, first) = (spec.parse::<HotKey>().ok()?, first.parse::<HotKey>().ok()?);
    if step.id() == first.id() {
        return None;
    }
    if step.mods != first.mods {
        return Some(spec);
    }
    // The first step's Alt was still held; without it works as well (`wait_for`).
    spec.rsplit('+').next().map(Into::into)
}

/// Take the next key press as a new hotkey, before anything else in the window sees it.
/// `id` is the result it is for (`None`: the launcher itself). With `first`, the hotkey it
/// has, the next key becomes its second step. Records until the subscription is dropped;
/// call [`apply`] then.
pub fn record(
    id: Option<String>,
    first: Option<String>,
    cx: &mut App,
    on_press: impl Fn(Recorded, &mut App) + 'static,
) -> Subscription {
    suspend(cx);
    let recorder = Rc::new(RefCell::new(Recorder {
        id,
        first,
        on_press: Rc::new(on_press),
    }));
    cx.intercept_keystrokes(move |event, _, cx| {
        cx.stop_propagation();
        log::debug!("hotkey key: {:?}", event.keystroke);
        Recorder::press(&recorder, &event.keystroke, cx);
    })
}

/// A key press as a hotkey for settings.toml ("Ctrl+Shift+K"); `None` for modifier keys
/// alone and keys a global hotkey can't use.
fn spec(keystroke: &Keystroke) -> Option<String> {
    let m = &keystroke.modifiers;
    // A plain or shifted letter would fire while typing anywhere; function keys are fine.
    let function_key = keystroke.key.len() > 1 && keystroke.key.starts_with('f');
    if !function_key && !(m.control || m.alt || m.platform) {
        return None;
    }
    key_spec(keystroke)
}

/// Any key press as settings.toml writes it.
fn key_spec(keystroke: &Keystroke) -> Option<String> {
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
    fn those_from_the_start_can_all_be_used() {
        let mut hotkeys: BTreeMap<String, String> = lamhix_core::placement::ready_hotkeys()
            .into_iter()
            .map(|(id, spec)| (id.to_string(), spec))
            .collect();
        for (id, spec) in READY {
            assert_eq!(conflict(spec, Some(id), DEFAULT, &hotkeys), None, "{spec}");
            hotkeys.insert(id.to_string(), spec.to_string());
        }
        assert!(lamhix_core::gesture::Held::parse(READY_MOUSE).is_some());
    }

    #[test]
    fn ready_hotkeys_are_hotkeys() {
        let ready = lamhix_core::placement::ready_hotkeys();
        assert_eq!(ready.len(), 19);
        let mut keys: Vec<(u32, Option<u32>)> = ready
            .iter()
            .map(|(id, spec)| {
                let keys = Keys::parse(spec).unwrap_or_else(|err| panic!("{id} {spec}: {err}"));
                (keys.first.id(), keys.second.map(|second| second.id()))
            })
            .collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), ready.len(), "one is used twice");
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
        let cmd = Modifiers {
            platform: true,
            ..Default::default()
        };
        if cfg!(target_os = "macos") {
            assert_eq!(spec(&key("space", cmd)).as_deref(), Some(DEFAULT));
        }
        let parse = |spec: &str| spec.parse::<HotKey>().map(|keys| keys.id()).unwrap();
        assert_eq!(parse("Cmd+Space"), parse("Super+Space"));
        assert_ne!(parse("Cmd+Space"), parse("Alt+Space"));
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

    #[test]
    fn two_steps() {
        let hotkeys = BTreeMap::from([
            ("steam".to_string(), "Alt+O then W".to_string()),
            ("brave".to_string(), "Alt+B".to_string()),
        ]);
        let check = |spec: &str, id: &str| conflict(spec, Some(id), "Alt+Space", &hotkeys);
        // The first step can be shared, but not be a hotkey itself.
        assert_eq!(check("Alt+O then E", "x"), None);
        assert_eq!(check("Alt+O", "x"), Some(Conflict::Item("steam".into())));
        assert_eq!(check("Alt+O", "steam"), None);
        let steam = Some(Conflict::Item("steam".into()));
        assert_eq!(check("Alt+O then W", "x"), steam);
        let brave = Some(Conflict::Item("brave".into()));
        assert_eq!(check("Alt+B then W", "x"), brave);
        assert_eq!(check("Alt+Space then W", "x"), Some(Conflict::Launcher));

        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        // Pressing it for another result: only a second step can follow.
        let starts = |spec: &str, id: &str| starts_others(spec, Some(id), "Alt+Space", &hotkeys);
        assert!(starts("Alt+O", "x"));
        assert!(!starts("Alt+O", "steam"));
        assert!(!starts("Alt+B", "x"));
        assert!(!starts("Alt+N", "x"));

        let second = |k: &str, modifiers| second_step(&key(k, modifiers), "Alt+O");
        assert_eq!(second("w", Modifiers::default()).as_deref(), Some("W"));
        assert_eq!(second("w", alt).as_deref(), Some("W"), "Alt still held");
        assert_eq!(second("o", Modifiers::default()).as_deref(), Some("O"));
        assert_eq!(second("o", alt), None, "still held down");
        assert_eq!(second("shift", Modifiers::default()), None);
    }
}
