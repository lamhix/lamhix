//! The welcome tour on a new install, and "What's new" after an update: screens shown in
//! the launcher window in place of the search, like settings. What to show, and what was
//! already seen, is worked out in `lamhix_core::welcome`.

use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, EventEmitter, FocusHandle,
    Focusable, FontWeight, Global, KeyBinding, Stateful, Subscription, Task, Window, actions, div,
    prelude::*, px, rgb, rgba,
};
use lamhix_core::gesture::{Held, KEYS};
use lamhix_core::preferences as prefs;
use lamhix_core::shortcuts::READY;
use lamhix_core::welcome::{self, Intro, Note, Seen};

use crate::hotkey::Recorded;
use crate::launcher::{keycap, link_text, mark};
use crate::permissions::{self, Permission};
use crate::settings_view::{hotkey_caps, press_the_keys};
use crate::theme;

actions!(welcome, [Next, Back, Skip]);

const CONTEXT: &str = "Welcome";
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", Next, Some(CONTEXT)),
        KeyBinding::new("right", Next, Some(CONTEXT)),
        KeyBinding::new("left", Back, Some(CONTEXT)),
        KeyBinding::new("escape", Skip, Some(CONTEXT)),
    ]);
}

/// A screen to show.
#[derive(Clone)]
pub enum Page {
    /// The tour, at this step.
    Tour(usize),
    News {
        version: String,
        notes: Vec<Note>,
    },
}

/// The screen waiting for the launcher to open.
#[derive(Default)]
struct Pending(Option<Page>);
impl Global for Pending {}

/// What to show this time, worked out before anything else writes to the data folder
/// (whether it was there already is part of the answer). Test copies (`LAMHIX_INSTANCE`)
/// show nothing unless `LAMHIX_WELCOME` is set.
pub fn startup(updated: bool) -> Intro {
    let test_copy = std::env::var_os("LAMHIX_INSTANCE").is_some_and(|i| !i.is_empty());
    if test_copy && std::env::var_os("LAMHIX_WELCOME").is_none() {
        return Intro::Nothing;
    }
    let Some(path) = welcome::path() else {
        return Intro::Nothing;
    };
    let existed = path.parent().is_some_and(|dir| dir.exists());
    let seen = welcome::load(&path);
    let (intro, record) = welcome::decide(seen.as_ref(), existed, VERSION, updated);
    if seen.as_ref() != Some(&record)
        && let Err(err) = welcome::save(&path, &record)
    {
        log::warn!("could not save {}: {err}", path.display());
    }
    log::info!("welcome: {intro:?}");
    intro
}

/// Have `intro` ready for the next time the launcher opens. "What's new" waits for the
/// release's notes from GitHub; a release with nothing new to tell (only fixes) shows
/// nothing, and without a connection the next start tries again.
pub fn init(intro: Intro, cx: &mut App) {
    cx.set_global(Pending::default());
    match intro {
        Intro::Tour => {
            permissions::hold(cfg!(target_os = "macos"));
            cx.global_mut::<Pending>().0 = Some(Page::Tour(0));
        }
        Intro::WhatsNew => {
            cx.spawn(async move |cx| {
                let fetched = cx
                    .background_spawn(async { crate::updater::release_notes(VERSION) })
                    .await;
                match fetched {
                    Ok(body) => {
                        let notes = body.as_deref().map(welcome::notes).unwrap_or_default();
                        log::info!("what's new in {VERSION}: {} notes", notes.len());
                        if notes.is_empty() {
                            record(|seen| seen.version = Some(VERSION.into()));
                        } else {
                            cx.update(|cx| {
                                cx.global_mut::<Pending>().0 = Some(Page::News {
                                    version: VERSION.into(),
                                    notes,
                                })
                            });
                        }
                    }
                    Err(err) => log::warn!("what's new: {err:#}"),
                }
            })
            .detach();
        }
        Intro::Nothing => {}
    }
}

/// The screen to show now that the launcher opens, if one is waiting.
pub fn take(cx: &mut App) -> Option<Page> {
    cx.default_global::<Pending>().0.take()
}

/// Keep `page` for the next open (the launcher hid while it showed).
pub fn put_back(page: Page, cx: &mut App) {
    cx.default_global::<Pending>().0 = Some(page);
}

/// Not to be shown again by itself. The Welcome Tour command still opens it.
pub fn tour_seen() {
    permissions::hold(false);
    record(|seen| seen.tour = true);
}

/// The user went to allow `permission`, with the tour waiting behind: show it again once
/// that is done, so the next one can be allowed.
pub fn come_back(permission: Permission, cx: &mut App) {
    const PATIENCE: usize = 10 * 60;
    cx.spawn(async move |cx| {
        for _ in 0..PATIENCE {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let answered = permission.is_a_question() && !permissions::is_asking();
            let allowed = !permission.is_a_question() && permissions::is_allowed(permission);
            let done = cx.update(|cx| {
                if crate::launcher::is_visible(cx) {
                    return true;
                }
                let done = answered || allowed;
                if done {
                    crate::launcher::show(Instant::now(), cx);
                }
                done
            });
            if done {
                return;
            }
        }
    })
    .detach();
}

/// The hotkeys Lamhix comes with, the first time the tour shows them. Not at an update: nobody
/// would know why a key does something else now.
fn give_ready_keys(cx: &mut App) {
    let seen = welcome::path().and_then(|path| welcome::load(&path));
    if !seen.unwrap_or_default().ready_keys {
        crate::hotkey::give_ready(cx);
        record(|seen| seen.ready_keys = true);
    }
}

/// Change the saved record.
fn record(change: impl FnOnce(&mut Seen)) {
    let Some(path) = welcome::path() else { return };
    let mut seen = welcome::load(&path).unwrap_or_default();
    change(&mut seen);
    if let Err(err) = welcome::save(&path, &seen) {
        log::warn!("could not save {}: {err}", path.display());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// macOS only: everything it asks the user to allow. First, as macOS starts Lamhix again
    /// for some of it.
    Access,
    Hotkey,
    /// Hotkeys for what is used most.
    Keys,
    /// Apps, files and answers.
    Find,
    /// The clipboard history and snippets.
    Keep,
    /// Windows, converting files and undo.
    Work,
    /// The AI, extensions and settings.
    Yours,
}

fn steps() -> Vec<Step> {
    let mut steps = Vec::new();
    if cfg!(target_os = "macos") {
        steps.push(Step::Access);
    }
    steps.push(Step::Hotkey);
    if crate::hotkey::supported() {
        steps.push(Step::Keys);
    }
    steps.extend([Step::Find, Step::Keep, Step::Work, Step::Yours]);
    steps
}

/// The key of the actions menu.
const ACTIONS_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd+K"
} else {
    "Ctrl+K"
};

/// The key that takes back the last change.
const UNDO_KEY: &str = if cfg!(target_os = "macos") {
    "Cmd+Z"
} else {
    "Ctrl+Z"
};

pub fn tour_len() -> usize {
    steps().len()
}

fn hotkey_note(hotkey: &str, cx: &App) -> String {
    if crate::hotkey::spotlight_has_it(cx) {
        return "These keys still open Spotlight. In System Settings > Keyboard, press \
                Keyboard Shortcuts…, then Spotlight, and turn off Show Spotlight search. Or \
                pick other keys here."
            .into();
    }
    if crate::hotkey::launcher_failed(cx) {
        return format!("{hotkey} is taken by another app or your desktop. Pick another one.");
    }
    if !crate::hotkey::supported() {
        return "This desktop gives apps no hotkeys: bind `lamhix toggle` to a key in its settings."
            .into();
    }
    HOTKEY_NOTE.into()
}

const HOTKEY_NOTE: &str = if cfg!(target_os = "macos") {
    "Press it to try: Lamhix closes, and opens again. You can pick another one."
} else if cfg!(target_os = "windows") {
    "If another app (PowerToys Run, for one) already uses it, pick another one."
} else {
    "If your desktop already uses it, pick another one."
};

fn snippets_text() -> &'static str {
    if !crate::expander::works() {
        return "For text you type often, type ; here and pick one: Lamhix pastes it where you were typing.";
    }
    "For text you type often, type ; and a snippet's name in any app (;sig), or ; here and pick one."
}

/// What the launcher does when the user acts on the screen.
pub enum Event {
    /// Finished, skipped or read: back to searching.
    Done,
    /// Type `query` into the search to try it, with the tour paused at `step`.
    Try { query: String, step: usize },
    /// Open settings at a section, with the tour paused at `step`.
    Settings { at: &'static str, step: usize },
    /// Have macOS ask for this, and come back to the same step.
    Allow(Permission),
}

/// Waiting for the keys of a new hotkey.
struct Recording {
    /// The result it is for; `None` for the one that opens Lamhix.
    id: Option<&'static str>,
    /// The first step, when the second is next.
    first: Option<String>,
    _keys: Subscription,
}

pub struct WelcomeView {
    focus: FocusHandle,
    page: Page,
    /// Which of `permissions::ALL` are, which can change while the tour waits.
    allowed: [bool; permissions::ALL.len()],
    recording: Option<Recording>,
    /// The keys for the mouse are being chosen.
    choosing: bool,
    /// Why the keys just pressed can't be used.
    problem: Option<String>,
    _watch: Option<Task<()>>,
}

impl EventEmitter<Event> for WelcomeView {}

impl Focusable for WelcomeView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl WelcomeView {
    pub fn new(page: Page, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        if matches!(page, Page::Tour(_)) {
            permissions::prepare();
            give_ready_keys(cx);
        }
        // Show a permission as granted as soon as it is, and the hotkey as Lamhix's.
        let watch = cfg!(target_os = "macos").then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    let allowed = cx
                        .background_executor()
                        .spawn(async { permissions::allowed() })
                        .await;
                    let alive = this.update(cx, |this, cx| {
                        if this.allowed != allowed {
                            this.allowed = allowed;
                            cx.notify();
                        }
                        if this.recording.is_none() && crate::hotkey::spotlight_has_it(cx) {
                            crate::hotkey::look_for_spotlight(cx);
                        }
                    });
                    if alive.is_err() {
                        break;
                    }
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                }
            })
        });
        Self {
            focus,
            page,
            // The one that asks other processes is looked at in the background.
            allowed: permissions::ALL.map(|permission| {
                !permission.is_a_question() && permissions::is_allowed(permission)
            }),
            recording: None,
            choosing: false,
            problem: None,
            _watch: watch,
        }
    }

    pub fn page(&self) -> Page {
        self.page.clone()
    }

    /// Take the next key press as the hotkey of `id` (`None`: the one that opens Lamhix).
    fn record(&mut self, id: Option<&'static str>, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let keys = crate::hotkey::record(id.map(Into::into), None, cx, move |pressed, cx| {
            this.update(cx, |this, cx| this.hotkey_pressed(pressed, cx))
                .ok();
        });
        self.problem = None;
        self.choosing = false;
        self.recording = Some(Recording {
            id,
            first: None,
            _keys: keys,
        });
        cx.notify();
    }

    /// Stop listening for a new hotkey and take the current ones back.
    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.problem = None;
        self.choosing = false;
        if self.recording.take().is_some() {
            crate::hotkey::apply(cx);
            cx.notify();
        }
    }

    fn hotkey_pressed(&mut self, pressed: Recorded, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        cx.notify();
        let spec = match pressed {
            Recorded::Cancel => return self.stop_recording(cx),
            Recorded::First(spec) => {
                recording.first = Some(spec);
                self.problem = None;
                return;
            }
            Recorded::Problem(problem) => {
                self.problem = Some(problem);
                return;
            }
            Recorded::Spec(spec) => spec,
        };
        let id = recording.id;
        let saved = crate::config::change(cx, |doc| match id {
            Some(id) => prefs::set_entry(doc, "hotkeys", None, id, &spec),
            None => prefs::set_str(doc, "hotkey", &spec),
        });
        self.stop_recording(cx);
        match saved {
            Ok(()) => log::info!("hotkey for {} set to {spec}", id.unwrap_or("Lamhix")),
            Err(err) => self.problem = Some(format!("Could not save: {err:#}")),
        }
    }

    fn next(&mut self, _: &Next, _: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        // What isn't allowed by now, macOS may ask about when it comes up.
        permissions::hold(false);
        match &mut self.page {
            Page::Tour(step) if *step + 1 < tour_len() => {
                *step += 1;
                cx.notify();
            }
            _ => self.finish(cx),
        }
    }

    fn back(&mut self, _: &Back, _: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        if let Page::Tour(step) = &mut self.page
            && *step > 0
        {
            *step -= 1;
            cx.notify();
        }
    }

    fn skip(&mut self, _: &Skip, _: &mut Window, cx: &mut Context<Self>) {
        self.finish(cx);
    }

    /// Done with it, for good: it does not come back on its own.
    fn finish(&mut self, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        match &self.page {
            Page::Tour(step) => {
                log::info!("welcome tour done at step {}", step + 1);
                tour_seen();
            }
            Page::News { version, .. } => {
                log::info!("what's new in {version} read");
                let version = version.clone();
                record(move |seen| seen.version = Some(version));
            }
        }
        cx.emit(Event::Done);
    }

    fn render_step(&self, step: usize, cx: &mut Context<Self>) -> Div {
        let hotkey = crate::config::get(cx).hotkey.clone();
        match steps()[step] {
            Step::Hotkey => page(
                "Welcome to Lamhix",
                "One box for your apps, files, windows, clipboard, sums and more. Open it \
                 from anywhere with:",
            )
            .child(self.keys_control(None, Some(&hotkey), cx))
            .child(self.keys_hint(&hotkey_note(&hotkey, cx)))
            .when(crate::hotkey::spotlight_has_it(cx), |page| {
                let open = button("open-keyboard", "Open Keyboard settings", false);
                page.child(div().flex().child(open.on_click(|_, _, _| {
                    crate::native::open_settings_page(crate::native::KEYBOARD_SETTINGS)
                })))
            })
            // The Windows and Linux installers turn it on; an app dragged into Applications
            // has none.
            .when(cfg!(target_os = "macos"), |page| {
                page.child(self.login_row(cx))
            }),
            Step::Keys => page(
                "One key for what you use most",
                "They are ready, in any app. Change the ones you like, now or later.",
            )
            .child(self.keys_list(cx))
            .child(self.keys_hint(&format!(
                "Any app, folder or command can have one too: {ACTIONS_KEY} on it, then Set hotkey."
            ))),
            Step::Access => page(
                "Allow what Lamhix needs, once",
                "macOS asks before an app may do these. Allow them now, and it won't interrupt \
                 you later.",
            )
            .child(self.permission_list(cx)),
            Step::Find => page(
                "Find it, or get the answer",
                "Type part of a name and press Enter. A letter and a space look in one place, and \
                 answers show as you type. It understands you with the wrong keyboard on, too. \
                 Click one to try it:",
            )
            .child(self.chips(
                step,
                &[
                    ("f ", "files"),
                    ("b ", "bookmarks"),
                    ("bluetooth", "system settings"),
                    ("yt rust", "search YouTube"),
                    ("128 * 7", "maths"),
                    ("100 usd to eur", "currencies"),
                    ("time in tokyo", "time"),
                    ("tr hello", "translate"),
                    (":fire", "emoji"),
                    ("срщьу", "finds Chrome"),
                ],
                cx,
            )),
            Step::Keep => page(
                "Never lose what you copied",
                &format!(
                    "The text, images and files you copy stay on this computer, to find and paste \
                     again. {}",
                    snippets_text()
                ),
            )
            .child(self.chips(
                step,
                &[
                    ("clip ", "what you copied"),
                    (";", "your snippets"),
                    ("copy text from screen", "drag over it"),
                    ("fix layout", "text typed on the wrong keyboard"),
                ],
                cx,
            ))
            .child(self.settings_button(
                "add-snippet",
                "Add a snippet",
                "snippets",
                step,
                cx,
            )),
            Step::Work => page(
                "Leave the work to it",
                &format!(
                    "Put a window in its place, or turn files into another kind. {UNDO_KEY} \
                     takes back what you just did."
                ),
            )
            .child(self.chips(
                step,
                &[
                    ("left half", "move a window"),
                    ("w ", "switch windows"),
                    ("ws ", "open your windows together"),
                    ("convert files", "to JPG, MP4, PDF…"),
                    ("timer 25m tea", "timers"),
                    ("kill ", "end a program"),
                    ("dark mode", "light or dark"),
                ],
                cx,
            )),
            Step::Yours => page(
                "Make it yours",
                &format!(
                    "Ask an AI in the same box, or say when something should happen, once you \
                     choose who answers. {ACTIONS_KEY} on a result shows what else you can do \
                     with it, and extensions add more. Type \u{201c}welcome tour\u{201d} to see \
                     this again."
                ),
            )
            .child(self.chips(
                step,
                &[
                    ("ai why is the sky blue?", "ask"),
                    ("schedule call Sam tomorrow at 9", "at a time"),
                    ("extensions", "add more"),
                    ("scripts", "your own commands"),
                    ("settings", "colours, hotkeys and the rest"),
                ],
                cx,
            ))
            .child(self.settings_button(
                "choose-ai",
                "Choose who answers",
                "ai",
                step,
                cx,
            )),
        }
    }

    /// A button that opens settings at a section, with the tour waiting at `step`.
    fn settings_button(
        &self,
        id: &'static str,
        label: &'static str,
        at: &'static str,
        step: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        div().flex().child(
            button(id, label, false)
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Event::Settings { at, step }))),
        )
    }

    /// The hotkey of `id` and a button to set it, or what is being pressed.
    fn keys_control(
        &self,
        id: Option<&'static str>,
        keys: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Div {
        let row = div().flex_none().flex().items_center().gap_3();
        if let Some(recording) = self.recording.as_ref().filter(|r| r.id == id) {
            let cancel = button("cancel-keys", "Cancel", false)
                .on_click(cx.listener(|this, _, _, cx| this.stop_recording(cx)));
            return row
                .child(press_the_keys(recording.first.as_deref()))
                .child(cancel);
        }
        let label = if keys.is_some() {
            "Change"
        } else {
            "Set a hotkey"
        };
        row.children(keys.map(hotkey_caps)).child(
            button(id.unwrap_or("change-hotkey"), label, false)
                .on_click(cx.listener(move |this, _, _, cx| this.record(id, cx))),
        )
    }

    /// Whether Lamhix starts with the computer, with a switch.
    fn login_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let on = crate::autostart::is_enabled();
        div()
            .id("start-at-login")
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(t.border))
            .cursor_pointer()
            .hover(|row| row.bg(rgba(t.hover)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.problem = crate::autostart::set_enabled(!on)
                    .err()
                    .map(|err| format!("Could not change it: {err:#}"));
                cx.notify();
            }))
            .child(
                div()
                    .min_w_0()
                    .child(div().text_color(rgb(t.text)).child("Start at login"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child("Lamhix is ready as soon as your Mac is."),
                    ),
            )
            .child(crate::settings_view::switch(on))
    }

    /// The keys that move windows with the mouse, as those of a hotkey are shown. They are
    /// held, not pressed: to change them, each is a button that turns it on or off.
    fn mouse_keys(&self, cx: &mut Context<Self>) -> Div {
        let t = theme::get();
        let held = Held::parse(&crate::config::get(cx).mouse_keys).unwrap_or_default();
        let on = held.names();
        if !self.choosing {
            let label = if on.is_empty() {
                "Set the keys"
            } else {
                "Change"
            };
            let keys = Some(on.join("+")).filter(|keys| !keys.is_empty());
            let change = button("change-mouse-keys", label, false);
            return div()
                .flex_none()
                .flex()
                .items_center()
                .gap_3()
                .children(keys.as_deref().map(hotkey_caps))
                .child(change.on_click(cx.listener(|this, _, _, cx| {
                    this.choosing = true;
                    cx.notify();
                })));
        }
        let done = button("mouse-keys-done", "Done", true);
        div()
            .flex_none()
            .flex()
            .gap_2()
            .children(KEYS.into_iter().map(|(key, label)| {
                button(key, label, on.contains(&key))
                    .when(!on.contains(&key), |key| key.text_color(rgb(t.muted)))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let saved = crate::config::change(cx, |doc| {
                            prefs::toggle_held(doc, "mouse_keys", key)
                        });
                        this.problem = match saved {
                            Ok(()) => crate::move_windows::not_allowed(),
                            Err(err) => Some(format!("Could not save: {err:#}")),
                        };
                        cx.notify();
                    }))
            }))
            .child(done.on_click(cx.listener(|this, _, _, cx| {
                this.choosing = false;
                cx.notify();
            })))
    }

    /// The commands that are best with a hotkey, each with its own, and the keys for the mouse.
    fn keys_list(&self, cx: &mut Context<Self>) -> Div {
        let t = theme::get();
        let hotkeys = crate::config::get(cx).hotkeys.clone();
        let row = |title: String, what: &'static str| {
            div()
                .h(px(40.))
                .flex()
                .items_center()
                .justify_between()
                .gap_4()
                .border_b_1()
                .border_color(rgba(t.divider))
                .child(
                    div()
                        .min_w_0()
                        .child(div().text_color(rgb(t.text)).child(title))
                        .child(div().text_xs().text_color(rgb(t.muted)).child(what)),
                )
        };
        div()
            .flex()
            .flex_col()
            .children(READY.iter().map(|(id, _)| {
                let keys = hotkeys.get(*id).map(String::as_str);
                row(crate::launcher::item_title(id, cx), what_it_does(id)).child(self.keys_control(
                    Some(id),
                    keys,
                    cx,
                ))
            }))
            .when(crate::move_windows::mouse_works(), |list| {
                let what = match self.choosing {
                    true => "Click the keys to hold",
                    false => "Hold these over a window, and move it to a side of the screen",
                };
                list.child(
                    row("Move windows with the mouse".into(), what).child(self.mouse_keys(cx)),
                )
            })
    }

    /// Each permission, with a button that leads to it until it is there.
    fn permission_list(&self, cx: &mut Context<Self>) -> Div {
        let t = theme::get();
        let rows = permissions::ALL.into_iter().zip(self.allowed);
        let restart = rows
            .clone()
            .any(|(permission, allowed)| !allowed && permission.needs_restart());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(rows.enumerate().map(|(ix, (permission, allowed))| {
                let (what_for, name) = permission.text();
                div()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .w(px(16.))
                            .text_color(rgb(if allowed { t.fast } else { t.faint }))
                            .child(if allowed { "✓" } else { "○" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().text_color(rgb(t.text)).child(what_for))
                            .child(div().text_xs().text_color(rgb(t.muted)).child(name)),
                    )
                    .child(if allowed {
                        div()
                            .text_color(rgb(t.muted))
                            .child("Allowed")
                            .into_any_element()
                    } else {
                        button(PERMISSION_BUTTONS[ix], "Allow", false)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(Event::Allow(permission));
                            }))
                            .into_any_element()
                    })
            }))
            .when(restart, |list| {
                list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(hint(
                            "On in System Settings and not ticked here? Lamhix has to start again.",
                        ))
                        .child(
                            button("restart", "Start again", false)
                                .on_click(|_, _, cx| crate::updater::restart(cx)),
                        ),
                )
            })
    }

    /// Under a hotkey: why the keys pressed can't be used, what to press, or `text`.
    fn keys_hint(&self, text: &str) -> Div {
        match (&self.problem, &self.recording) {
            (Some(problem), _) => hint(problem).text_color(rgb(theme::get().warn)),
            (None, Some(_)) => hint(
                "Press them together, like Ctrl+Alt+V. If nothing happens, another app already \
                 uses them. Esc cancels.",
            ),
            (None, None) => hint(text),
        }
    }

    /// Examples to try: a click types one into the search.
    fn chips(&self, step: usize, chips: &[(&str, &str)], cx: &mut Context<Self>) -> Div {
        let t = theme::get();
        div()
            .flex()
            .flex_wrap()
            .gap_2()
            .children(chips.iter().enumerate().map(|(ix, (query, label))| {
                let shown = query_text(query);
                let query = query.to_string();
                div()
                    .id(("try", ix))
                    .px_3()
                    .py_1p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(rgba(t.border))
                    .bg(rgba(t.keycap))
                    .cursor_pointer()
                    .hover(|chip| chip.bg(rgba(t.hover)))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        cx.emit(Event::Try {
                            query: query.clone(),
                            step,
                        })
                    }))
                    .child(div().text_color(rgb(t.text)).child(shown))
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(label.to_string()),
                    )
            }))
    }

    fn render_news(&self, version: &str, notes: &[Note]) -> Div {
        let t = theme::get();
        page(&format!("What's new in Lamhix {version}"), "").child(
            div()
                .id("notes")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap_3()
                .children(notes.iter().map(|note| {
                    div()
                        .w_full()
                        .flex()
                        .gap_3()
                        .child(div().text_color(rgb(t.accent)).child("•"))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(px(21.))
                                .text_color(rgb(t.muted))
                                .children(note.lead.clone().map(|lead| {
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(rgb(t.text))
                                        .child(lead)
                                }))
                                .child(note.text.clone()),
                        )
                })),
        )
    }
}

fn open_page(url: &str) {
    if let Err(err) = lamhix_core::open_target(url) {
        log::warn!("could not open {url}: {err:#}");
    }
}

const PERMISSION_BUTTONS: [&str; permissions::ALL.len()] =
    ["allow-control", "allow-screen", "allow-files", "allow-apps"];

/// What a command of [`READY`] is for, in a few words.
fn what_it_does(id: &str) -> &'static str {
    match id {
        "mode:clipboard" => "Everything you copied, to paste again",
        "cmd:screentext" => "Drag over a picture, a video or an error message",
        "cmd:aiscreen" => "Drag over anything on the screen, and ask the AI about it",
        "cmd:fixlayout" => "Select what you typed on the wrong keyboard, then press it",
        _ => "",
    }
}

/// How an example reads on its chip: a trailing space would be invisible.
fn query_text(query: &str) -> String {
    match query.strip_suffix(' ') {
        Some(word) => format!("{word} ␣"),
        None => query.to_string(),
    }
}

/// A step: its title and what it says.
fn page(title: &str, text: &str) -> Div {
    let t = theme::get();
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(t.text))
                .child(title.to_string()),
        )
        .when(!text.is_empty(), |page| {
            page.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(21.))
                    .text_color(rgb(t.muted))
                    .child(text.to_string()),
            )
        })
}

fn hint(text: &str) -> Div {
    div()
        .text_xs()
        .line_height(px(18.))
        .text_color(rgb(theme::get().faint))
        .child(text.to_string())
}

fn button(id: &'static str, text: &str, primary: bool) -> Stateful<Div> {
    let t = theme::get();
    div()
        .id(ElementId::Name(id.into()))
        .h(px(30.))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(8.))
        .border_1()
        .cursor_pointer()
        .when(primary, |button| {
            button
                .bg(rgba(t.selected))
                .border_color(rgba(t.selected_border))
                .text_color(rgb(t.accent))
        })
        .when(!primary, |button| {
            button
                .border_color(rgba(t.border))
                .text_color(rgb(t.text))
                .hover(|button| button.bg(rgba(t.hover)))
        })
        .child(link_text(
            text.to_string(),
            if primary { t.accent } else { t.text },
        ))
}

impl Render for WelcomeView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let (eyebrow, body, footer): (String, AnyElement, AnyElement) = match self.page.clone() {
            Page::Tour(step) => {
                let last = step + 1 == tour_len();
                let dots = div().flex().gap_1p5().children((0..tour_len()).map(|ix| {
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .when(ix == step, |dot| dot.bg(rgb(t.accent)))
                        .when(ix != step, |dot| dot.bg(rgba(t.border)))
                }));
                let footer = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(dots)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(step > 0, |row| {
                                row.child(button("tour-back", "Back", false).on_click(
                                    cx.listener(|this, _, window, cx| this.back(&Back, window, cx)),
                                ))
                            })
                            .child(
                                button(
                                    "tour-next",
                                    if last { "Start using Lamhix" } else { "Next" },
                                    true,
                                )
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.next(&Next, window, cx)),
                                )
                                .child(keycap("enter")),
                            ),
                    );
                (
                    format!("Welcome tour · {} of {}", step + 1, tour_len()),
                    self.render_step(step, cx).into_any_element(),
                    footer.into_any_element(),
                )
            }
            Page::News { version, notes } => {
                let page_url = lamhix_core::update::page_url(&version);
                let footer = div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                button("docs", "See how it works ↗", false)
                                    .on_click(|_, _, _| open_page(welcome::DOCS)),
                            )
                            .child(
                                button("full-notes", "Full release notes ↗", false)
                                    .on_click(move |_, _, _| open_page(&page_url)),
                            ),
                    )
                    .child(
                        button("news-done", "Got it", true)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.next(&Next, window, cx)),
                            )
                            .child(keycap("enter")),
                    );
                (
                    "Lamhix was updated".to_string(),
                    self.render_news(&version, &notes).into_any_element(),
                    footer.into_any_element(),
                )
            }
        };
        let skip_label = match self.page {
            Page::Tour(_) => "Skip tour",
            Page::News { .. } => "Close",
        };
        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::next))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::skip))
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(60.))
                    .px_4()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(mark(26.))
                    .child(div().flex_1().text_color(rgb(t.muted)).child(eyebrow))
                    .child(
                        div()
                            .id("skip")
                            .px_2()
                            .py_1()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .rounded(px(6.))
                            .cursor_pointer()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .hover(|skip| skip.bg(rgba(t.hover)))
                            .on_click(
                                cx.listener(|this, _, window, cx| this.skip(&Skip, window, cx)),
                            )
                            .child(skip_label)
                            .child(keycap("esc")),
                    ),
            )
            .child(div().h(px(1.)).bg(rgba(t.divider)))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(36.))
                    .pt(px(26.))
                    .pb_4()
                    .flex()
                    .flex_col()
                    .child(body),
            )
            .child(
                div()
                    .h(px(52.))
                    .px_4()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .border_t_1()
                    .border_color(rgba(t.divider))
                    .bg(rgba(t.footer))
                    .child(footer),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tour_is_short_and_asks_for_the_permission_only_on_a_mac() {
        let steps = steps();
        let first = [Step::Hotkey, Step::Access][usize::from(cfg!(target_os = "macos"))];
        assert_eq!(steps.first(), Some(&first));
        assert_eq!(steps.last(), Some(&Step::Yours));
        assert!(steps.len() <= 6 + usize::from(cfg!(target_os = "macos")));
        assert_eq!(steps.contains(&Step::Access), cfg!(target_os = "macos"));
    }

    #[test]
    fn every_suggested_hotkey_says_what_it_is_for() {
        assert!(READY.iter().all(|(id, _)| !what_it_does(id).is_empty()));
    }

    #[test]
    fn a_trailing_space_shows_on_the_chip() {
        assert_eq!(query_text("clip "), "clip ␣");
        assert_eq!(query_text("128 * 7"), "128 * 7");
    }
}
