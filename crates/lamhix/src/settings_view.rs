use std::cell::Cell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, KeyBinding, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, ScrollHandle, SharedString, Subscription, Task, Window, actions, canvas,
    div, img, prelude::*, px, relative, rgb, rgba,
};
use lamhix_core::ai::{Access, Choice, Model, Provider, commands, effort_name, sign_in::USAGE_URL};
use lamhix_core::commands::{AI_WRITE, ASK_SCREEN, SELECTED_TEXT};
use lamhix_core::find_setting::{self, Texts};
use lamhix_core::items::Glyph;
use lamhix_core::placement::{self, Area};
use lamhix_core::preferences::{self as prefs, Document, Field, Kind, Section};
use lamhix_core::shortcuts;

use crate::ai::Ready;
use crate::grid_view::{Event as GridEvent, GridView};
use crate::hotkey::Recorded;
use crate::launcher::{back_arrow, keycap, link_text};
use crate::text_input::{InputEdited, TextInput, primary};
use crate::theme;

actions!(
    settings,
    [
        Up,
        Down,
        Activate,
        Back,
        NextSection,
        PrevSection,
        Remove,
        UndoHere,
        Search
    ]
);

const CONTEXT: &str = "Settings";
const SIDEBAR_WIDTH: f32 = 196.;
const SEARCH_KEY: &str = if cfg!(target_os = "macos") {
    "⌘F"
} else {
    "Ctrl F"
};

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", Up, Some(CONTEXT)),
        KeyBinding::new("down", Down, Some(CONTEXT)),
        KeyBinding::new("enter", Activate, Some(CONTEXT)),
        KeyBinding::new("escape", Back, Some(CONTEXT)),
        KeyBinding::new("right", NextSection, Some(CONTEXT)),
        KeyBinding::new("tab", NextSection, Some(CONTEXT)),
        KeyBinding::new("left", PrevSection, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PrevSection, Some(CONTEXT)),
        KeyBinding::new("delete", Remove, Some(CONTEXT)),
        KeyBinding::new("backspace", Remove, Some(CONTEXT)),
        KeyBinding::new(crate::text_input::UNDO_KEY, UndoHere, Some(CONTEXT)),
        KeyBinding::new(primary!("f"), Search, Some(CONTEXT)),
    ]);
}

pub struct Close(pub Option<&'static str>);

#[derive(Clone)]
enum Row {
    Field(&'static Field),
    Add,
    Entry(String, String),
    Shortcut(Shortcut),
    Heading(&'static str),
    Fold(&'static str, usize),
    Label(&'static str),
    HotkeysFor(&'static str),
    ReadyHotkeys(bool),
    OpenFile,
    ClearClipboard,
    RemoveFfmpeg,
    Device(crate::devices::Paired),
    ShowCode(Option<crate::devices::Code>),
    TypeCode,
    NotFrom(String),
    Scripts,
    Store,
    Installed,
    AiAccess(Provider, Option<Ready>),
    AiModel(Provider),
    AiEffort(Provider),
    AiUsage,
    AiCommand(Shortcut),
}

impl Row {
    fn is(&self, other: &Row) -> bool {
        match (self, other) {
            (Row::Field(a), Row::Field(b)) => a.key == b.key,
            (Row::Entry(a, _), Row::Entry(b, _)) => a == b,
            (Row::Shortcut(a), Row::Shortcut(b)) => a.id == b.id,
            (Row::AiCommand(a), Row::AiCommand(b)) => a.id == b.id,
            (Row::Heading(a), Row::Heading(b)) => a == b,
            (Row::Fold(a, _), Row::Fold(b, _)) => a == b,
            (Row::Label(a), Row::Label(b)) => a == b,
            (Row::Device(a), Row::Device(b)) => a.id == b.id,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }
}

impl Row {
    fn is_title(&self) -> bool {
        matches!(self, Row::Heading(_) | Row::Label(_))
    }

    fn begins_group(&self) -> bool {
        matches!(self, Row::Heading(_) | Row::Fold(..))
    }
}

struct Found {
    section: Section,
    row: Row,
    texts: Texts,
}

#[derive(Clone)]
struct Shortcut {
    id: String,
    title: String,
    gone: bool,
    hotkey: Option<String>,
    name: Option<String>,
    who: Option<String>,
    place: Option<Glyph>,
}

const WHO: &str = "Who answers it";
const USUAL: &str = "Same as for questions";
const APPS: &str = "Apps and commands";
const AI: &str = "AI";
const PLACES: &str = "Window places";

struct Raising {
    level: u32,
    by_mouse: bool,
}

struct Recording {
    id: Option<String>,
    first: Option<String>,
    _keys: Subscription,
}

struct Picker {
    key: &'static str,
    entry: Option<String>,
    label: &'static str,
    options: Vec<(String, String)>,
    several: bool,
    selected: usize,
    scroll: ScrollHandle,
}

struct Editor {
    table: &'static str,
    old: Option<String>,
    name: Entity<TextInput>,
    text: Entity<TextInput>,
    grid: Option<(Entity<GridView>, Subscription)>,
    error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum LineFor {
    Code,
    NotFrom,
    AiKey(Provider),
    ShortName(String, String),
}

struct LineEditor {
    what: LineFor,
    input: Entity<TextInput>,
    error: Option<String>,
    busy: Option<(Option<crate::devices::Joining>, Task<()>)>,
}

pub struct SettingsView {
    focus: FocusHandle,
    section: Section,
    selected: usize,
    unfolded: Vec<&'static str>,
    opened: u64,
    path: Option<PathBuf>,
    doc: Result<Document, String>,
    picker: Option<Picker>,
    recording: Option<Recording>,
    raising: Option<Raising>,
    line_at: Rc<Cell<Bounds<Pixels>>>,
    editor: Option<Editor>,
    line: Option<LineEditor>,
    armed: Option<String>,
    notice: Option<SharedString>,
    scroll: ScrollHandle,
    search: Entity<TextInput>,
    searched: bool,
    found: usize,
    found_scroll: ScrollHandle,
    _search: [Subscription; 2],
    ai: Option<(Provider, Ready)>,
    ai_lookup: Option<Task<()>>,
    signing_in: Option<(crate::ai::SigningIn, Task<()>)>,
    ai_models: Vec<Model>,
    scale: f32,
    _installing: Subscription,
    _devices: Subscription,
    _config: Subscription,
}

impl EventEmitter<Close> for SettingsView {}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn to_one_line(text: &str) -> String {
    text.replace('\n', "\\n")
}

fn from_one_line(text: &str) -> String {
    text.replace("\\n", "\n")
}

fn new_input(placeholder: &str, value: &str, cx: &mut Context<SettingsView>) -> Entity<TextInput> {
    let placeholder = placeholder.to_string();
    cx.new(|cx| {
        let mut input = TextInput::new(
            placeholder,
            || {
                let t = theme::get();
                [
                    rgb(t.faint).into(),
                    rgb(t.accent).into(),
                    rgba(t.selection).into(),
                ]
            },
            cx,
        );
        input.set_text(value, cx);
        input
    })
}

fn check_box(on: bool) -> impl IntoElement {
    let t = theme::get();
    div()
        .size(px(16.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(rgb(if on { t.accent } else { t.faint }))
        .when(on, |tick| {
            tick.bg(rgb(t.accent))
                .text_size(px(11.))
                .text_color(rgb(t.panel_solid))
                .child("✓")
        })
}

impl SettingsView {
    pub fn new(at: Option<&'static str>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::hotkey::look_for_spotlight(cx);
        let path = crate::config::path(cx);
        let doc = match &path {
            Some(path) => prefs::load(path),
            None => Err("there is no settings folder on this system".to_string()),
        };
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let search = new_input("Search settings", "", cx);
        let edited = cx.subscribe(&search, |this, _, _: &InputEdited, cx| {
            this.search_edited(cx);
        });
        let entered = cx.on_focus(&search.focus_handle(cx), window, |this, window, cx| {
            this.close_open(window, cx);
        });
        let mut this = Self {
            focus,
            section: Section::General,
            selected: 0,
            unfolded: vec![APPS],
            path,
            doc,
            picker: None,
            recording: None,
            raising: None,
            line_at: Rc::default(),
            editor: None,
            line: None,
            armed: None,
            notice: None,
            scroll: ScrollHandle::new(),
            search,
            searched: false,
            found: 0,
            found_scroll: ScrollHandle::new(),
            _search: [edited, entered],
            ai: None,
            ai_lookup: None,
            signing_in: None,
            ai_models: Vec::new(),
            scale: window.scale_factor(),
            opened: lamhix_core::now_secs(),
            _installing: cx.observe_global::<crate::ai::Installing>(|this, cx| this.look_up_ai(cx)),
            _devices: cx.observe_global::<crate::devices::Devices>(|_, cx| cx.notify()),
            _config: cx.observe_global::<crate::config::Config>(|this, cx| {
                this.read_again();
                this.look_up_ai(cx);
                cx.notify();
            }),
        };
        if at == Some("snippets") {
            this.section = Section::Snippets;
        } else if at == Some("devices") {
            this.section = Section::Computers;
        } else if at == Some("ai") {
            this.section = Section::Ai;
        } else if at == Some("windows") {
            this.section = Section::Windows;
        } else if at == Some("place") {
            this.section = Section::Windows;
            this.open_editor(None, String::new(), window, cx);
            let place = crate::move_windows::place_in_front(cx);
            cx.spawn(async move |this, cx| {
                let Some(area) = place.await else { return };
                this.update(cx, |this, cx| {
                    let Some(editor) = &this.editor else { return };
                    editor
                        .text
                        .update(cx, |text, cx| text.set_text(&area.to_text(), cx));
                    if let Some((grid, _)) = &editor.grid {
                        grid.update(cx, |grid, cx| grid.mark(area, cx));
                    }
                })
                .ok();
            })
            .detach();
        }
        this.selected = this.first_row(cx);
        this.look_up_ai(cx);
        this
    }

    fn rows(&self, cx: &App) -> Vec<Row> {
        let mut folded = false;
        let mut rows = self.rows_of(self.section, cx);
        rows.retain(|row| {
            if row.begins_group() {
                folded = matches!(row, Row::Fold(title, _) if !self.unfolded.contains(title));
                return true;
            }
            !folded
        });
        rows
    }

    fn first_row(&self, cx: &App) -> usize {
        let mut rows = self.rows(cx).into_iter();
        rows.position(|row| !row.is_title()).unwrap_or(0)
    }

    fn unfold(&mut self, title: &'static str) {
        if !self.unfolded.contains(&title) {
            self.unfolded.push(title);
        }
    }

    fn rows_of(&self, section: Section, cx: &App) -> Vec<Row> {
        let Ok(doc) = &self.doc else {
            return vec![Row::OpenFile];
        };
        let named = |keys: &[&str]| -> Vec<Row> {
            let fields = prefs::fields(section).filter(|field| keys.contains(&field.key));
            fields.map(Row::Field).collect()
        };
        let entries = |table: &str| {
            let entries = prefs::entries(doc, table).into_iter();
            entries.map(|(name, text)| Row::Entry(name, text))
        };
        match section {
            Section::General => {
                let mut rows = vec![Row::Heading("Starting and updating")];
                rows.extend(named(&["@autostart", "auto_update"]));
                rows.push(Row::Heading("Searching"));
                rows.extend(named(&["search_engine", "translate_to"]));
                rows.extend([Row::Heading("Advanced"), Row::OpenFile]);
                rows.extend(crate::convert::ffmpeg::own().map(|_| Row::RemoveFfmpeg));
                rows
            }
            Section::Appearance => {
                let mut rows = vec![Row::Heading("Colours")];
                rows.extend(named(&["theme", "accent"]));
                if crate::launcher::can_choose_level() {
                    rows.push(Row::Heading("Position"));
                    rows.extend(named(&["open_at"]));
                }
                rows
            }
            Section::Hotkeys => self.hotkey_rows(doc, cx),
            Section::Windows => {
                let mut rows = vec![Row::Heading("Moving windows")];
                if crate::move_windows::mouse_works() {
                    rows.extend(named(&["mouse_keys"]));
                }
                rows.extend(named(&["window_gap", "cycle_sizes"]));
                rows.push(Row::HotkeysFor(PLACES));
                rows.extend([Row::Heading("Places of your own"), Row::Add]);
                rows.extend(entries("places"));
                rows
            }
            Section::Clipboard => {
                let mut rows = vec![Row::Heading("History")];
                rows.extend(named(&["clipboard_history"]));
                rows.push(Row::ClearClipboard);
                rows
            }
            Section::Snippets => {
                let mut rows = vec![Row::Heading("In other apps")];
                rows.extend(named(&["snippet_expansion"]));
                rows.extend([Row::Heading("Your snippets"), Row::Add]);
                rows.extend(entries("snippets"));
                rows
            }
            Section::Aliases => {
                let mut rows = vec![Row::Heading("Your quicklinks"), Row::Add];
                rows.extend(entries("aliases"));
                rows
            }
            Section::Ai => {
                let mut rows = vec![Row::Heading("Connection")];
                rows.extend(named(&["ai"]));
                if let Some(provider) = self.provider() {
                    let ready = self.ai.as_ref().filter(|(of, _)| *of == provider);
                    let ready = ready.map(|(_, ready)| ready.clone());
                    let usable = matches!(ready, Some(Ready::Yes(_)));
                    rows.push(Row::AiAccess(provider, ready));
                    if usable {
                        rows.extend((provider == Provider::ChatGpt).then_some(Row::AiUsage));
                        rows.extend([Row::Heading("Models"), Row::AiModel(provider)]);
                        if !self.efforts(provider).is_empty() {
                            rows.push(Row::AiEffort(provider));
                        }
                    }
                }
                rows.push(Row::Heading("Questions"));
                rows.extend(named(&["ai_web", "keep_chats"]));
                if self.provider().is_some() {
                    rows.push(Row::HotkeysFor(AI));
                    rows.push(Row::Heading("Commands on the text you select"));
                    let theirs = &crate::config::get(cx).ai_commands;
                    let ours = commands::all(&Default::default()).into_iter();
                    let ours = ours.filter(|one| !theirs.contains_key(&one.name));
                    let ours = ours.map(|one| format!("{}{}", commands::ID, one.name));
                    rows.extend(ours.map(|id| Row::AiCommand(self.shortcut(&id, cx))));
                    rows.push(Row::Add);
                }
                rows.extend(entries("ai_commands"));
                rows
            }
            Section::Extensions => {
                vec![
                    Row::Heading("Get more"),
                    Row::Store,
                    Row::Heading("On this computer"),
                    Row::Installed,
                    Row::Scripts,
                ]
            }
            Section::Computers => {
                let devices = crate::devices::paired(cx);
                let mut rows = Vec::new();
                if !devices.is_empty() {
                    rows.push(Row::Heading("Connected with this one"));
                    rows.extend(devices.into_iter().map(Row::Device));
                    rows.push(Row::Heading("What they share"));
                    rows.extend(named(&["share_copies"]));
                    let apps = prefs::get_str(doc, "share_not_from").unwrap_or_default();
                    rows.push(Row::NotFrom(apps));
                    rows.extend(named(&["keep_alike"]));
                }
                rows.push(Row::Heading("Connect"));
                rows.push(Row::ShowCode(crate::devices::code(cx)));
                rows.push(Row::TypeCode);
                rows
            }
        }
    }

    fn hotkey_rows(&self, doc: &Document, cx: &App) -> Vec<Row> {
        let is_set =
            |row: &Row| matches!(row, Row::Shortcut(s) if s.hotkey.is_some() || s.name.is_some());
        let mut rows = vec![Row::Heading("Lamhix itself")];
        rows.extend(prefs::fields(Section::Hotkeys).map(Row::Field));
        rows.push(Row::Heading("Everything else"));
        let mut fold = |title: &'static str, inside: Vec<Row>| {
            let set = inside.iter().filter(|row| is_set(row)).count();
            rows.push(Row::Fold(title, set));
            rows.extend(inside);
        };
        fold(APPS, self.shortcuts(cx));

        let theirs = &crate::config::get(cx).ai_commands;
        let mut ids: Vec<String> = AI_OWN.map(String::from).into();
        let known = commands::all(theirs).into_iter();
        ids.extend(known.map(|one| format!("{}{}", commands::ID, one.name)));
        for (id, _) in self.with_keys(doc) {
            if id.starts_with(commands::ID) && !ids.contains(&id) {
                ids.push(id);
            }
        }
        let ai = ids.iter().map(|id| Row::Shortcut(self.shortcut(id, cx)));
        let ai: Vec<Row> = ai.collect();
        if self.provider().is_some() || ai.iter().any(is_set) {
            fold(AI, ai);
        }

        let none_left = prefs::add_ready_hotkeys(&mut doc.clone()) == 0;
        let mut places = vec![
            Row::ReadyHotkeys(none_left),
            Row::Shortcut(self.shortcut(GRID, cx)),
        ];
        let mut own: Vec<String> = prefs::entries(doc, "places")
            .into_iter()
            .map(|(name, _)| format!("{}{name}", placement::OWN))
            .collect();
        let kept = self.with_keys(doc).into_iter().map(|(id, _)| id);
        let gone = kept.filter(|id| id.starts_with(placement::OWN) && !own.contains(id));
        let gone: Vec<String> = gone.collect();
        own.extend(gone);
        if !own.is_empty() {
            places.push(Row::Label("Your own"));
            places.extend(own.iter().map(|id| Row::Shortcut(self.shortcut(id, cx))));
        }
        for group in placement::GROUPS {
            let positions = group.positions.iter();
            let mut positions = positions
                .filter(|it| placement::is_possible(it.placement))
                .peekable();
            if positions.peek().is_some() {
                places.push(Row::Label(group.title));
            }
            places.extend(positions.map(|it| Row::Shortcut(self.shortcut(it.command, cx))));
        }
        fold(PLACES, places);
        rows
    }

    fn with_keys(&self, doc: &Document) -> Vec<(String, String)> {
        let mut set = prefs::entries(doc, "hotkeys");
        set.extend(prefs::entries(doc, "short_names"));
        set.sort_unstable();
        set.dedup_by(|a, b| a.0 == b.0);
        set
    }

    fn provider(&self) -> Option<Provider> {
        Provider::by_id(&prefs::get_str(self.doc.as_ref().ok()?, "ai")?)
    }

    fn look_up_ai(&mut self, cx: &mut Context<Self>) {
        let shows = self.section == Section::Ai || self.is_searching(cx);
        let Some(provider) = self.provider().filter(|_| shows) else {
            return;
        };
        if self.ai.as_ref().is_some_and(|(of, _)| *of != provider) {
            self.signing_in = None;
            self.ai_models.clear();
        }
        let ready = crate::ai::ready(provider, cx);
        self.ai_lookup = Some(cx.spawn(async move |this, cx| {
            let ready = ready.await;
            let usable = matches!(ready, Ready::Yes(_));
            let models = this.update(cx, |this, cx| {
                this.keep_selected(cx, |this| this.ai = Some((provider, ready)));
                cx.notify();
                usable.then(|| crate::ai::models(provider, cx))
            });
            let Ok(Some(models)) = models else { return };
            let models = models.await.unwrap_or_default();
            this.update(cx, |this, cx| {
                this.keep_selected(cx, |this| this.ai_models = models);
                cx.notify();
            })
            .ok();
        }));
    }

    fn sign_in(&mut self, provider: Provider, cx: &mut Context<Self>) {
        self.notice = None;
        if self.signing_in.take().is_none() {
            let (signing_in, done) = crate::ai::sign_in(provider, cx);
            let task = cx.spawn(async move |this, cx| {
                let done = done.await;
                this.update(cx, |this, cx| {
                    this.signing_in = None;
                    this.notice = done.err().map(Into::into);
                    this.look_up_ai(cx);
                    cx.notify();
                })
                .ok();
            });
            self.signing_in = Some((signing_in, task));
        }
        cx.notify();
    }

    fn install_claude_code(&mut self, cx: &mut Context<Self>) {
        self.notice = None;
        let done = crate::ai::install_claude_code(cx);
        cx.spawn(async move |this, cx| {
            let done = done.await;
            this.update(cx, |this, cx| {
                this.notice = done.err().map(Into::into);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_ai_access(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let gone = match provider.access() {
            Access::SignIn => crate::ai::sign_out(cx),
            _ => {
                let removed = crate::ai::set_key(provider, String::new(), cx);
                cx.background_spawn(async move { removed.await.unwrap_or_default() })
            }
        };
        self.ai_lookup = Some(cx.spawn(async move |this, cx| {
            gone.await;
            this.update(cx, |this, cx| this.look_up_ai(cx)).ok();
        }));
    }

    fn pick_model(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let models = crate::ai::models(provider, cx);
        self.notice = None;
        self.ai_lookup = Some(cx.spawn(async move |this, cx| {
            let models = models.await;
            this.update(cx, |this, cx| {
                match models {
                    Ok(models) if !models.is_empty() => {
                        let options: Vec<(String, String)> =
                            models.into_iter().map(|m| (m.id, m.title)).collect();
                        let current = this.model(provider);
                        let selected = options.iter().position(|(id, _)| *id == current);
                        let selected = selected.unwrap_or(0);
                        let scroll = ScrollHandle::new();
                        scroll.scroll_to_item(selected);
                        this.picker = Some(Picker {
                            key: model_key(provider),
                            entry: None,
                            label: "Model",
                            options,
                            several: false,
                            selected,
                            scroll,
                        });
                    }
                    Ok(_) => this.notice = Some("There are no models to choose from.".into()),
                    Err(problem) => this.notice = Some(problem.into()),
                }
                cx.notify();
            })
            .ok();
        }));
    }

    fn command_ai(&self, name: &str) -> Option<Choice> {
        let entries = prefs::entries(self.doc.as_ref().ok()?, "ai_command_models").into_iter();
        let mut entries = entries.filter(|(command, _)| command == name);
        entries.next().and_then(|(_, text)| Choice::parse(&text))
    }

    fn pick_command_ai(&mut self, name: String, cx: &mut Context<Self>) {
        let models = crate::ai::all_models(cx);
        self.notice = Some("Looking for models…".into());
        self.ai_lookup = Some(cx.spawn(async move |this, cx| {
            let all = models.await;
            this.update(cx, |this, cx| {
                let several = all.len() > 1;
                let now = this.command_ai(&name).map(|choice| Choice {
                    effort: None,
                    ..choice
                });
                let now = now.map(|choice| choice.to_text()).unwrap_or_default();
                let mut options = vec![(String::new(), USUAL.to_string())];
                for (provider, models) in all {
                    options.extend(models.into_iter().map(|model| {
                        let choice = Choice {
                            provider,
                            model: Some(model.id).filter(|id| !id.is_empty()),
                            effort: None,
                        };
                        let title = match several {
                            true => format!("{} · {}", provider.title(), model.title),
                            false => model.title,
                        };
                        (choice.to_text(), title)
                    }));
                }
                let selected = options.iter().position(|(value, _)| *value == now);
                let selected = selected.unwrap_or(0);
                let scroll = ScrollHandle::new();
                scroll.scroll_to_item(selected);
                this.picker = Some(Picker {
                    key: "ai_command_models",
                    entry: Some(name),
                    label: WHO,
                    options,
                    several: false,
                    selected,
                    scroll,
                });
                this.notice = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn efforts(&self, provider: Provider) -> Vec<String> {
        let id = match self.model(provider) {
            id if id.is_empty() => provider.default_model().unwrap_or_default().into(),
            id => id,
        };
        let models = &self.ai_models;
        let model = models.iter().find(|model| model.id == id);
        let first = models.first().filter(|_| id.is_empty());
        model
            .or(first)
            .map(|model| model.efforts.clone())
            .unwrap_or_default()
    }

    fn effort(&self, provider: Provider) -> String {
        let doc = self.doc.as_ref().ok();
        let picked = doc.and_then(|doc| prefs::get_str(doc, effort_key(provider)));
        let picked = picked.filter(|picked| self.efforts(provider).contains(picked));
        picked.unwrap_or_default()
    }

    fn pick_effort(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let own = (String::new(), OWN_EFFORT.to_string());
        let efforts = self.efforts(provider).into_iter().map(|effort| {
            let name = effort_name(&effort).to_string();
            (effort, name)
        });
        let options: Vec<_> = std::iter::once(own).chain(efforts).collect();
        let current = self.effort(provider);
        let selected = options.iter().position(|(id, _)| *id == current);
        self.picker = Some(Picker {
            key: effort_key(provider),
            entry: None,
            label: AI_EFFORT.0,
            options,
            several: false,
            selected: selected.unwrap_or(0),
            scroll: ScrollHandle::new(),
        });
        cx.notify();
    }

    fn model(&self, provider: Provider) -> String {
        let doc = self.doc.as_ref().ok();
        doc.and_then(|doc| prefs::get_str(doc, model_key(provider)))
            .unwrap_or_else(|| provider.default_model().unwrap_or_default().into())
    }

    fn read_again(&mut self) {
        if let Some(path) = &self.path {
            self.doc = prefs::load(path);
        }
    }

    fn write(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Document)) {
        self.read_again();
        let (Ok(doc), Some(path)) = (&mut self.doc, &self.path) else {
            return;
        };
        let before = doc.clone();
        change(doc);
        match prefs::save(path, doc) {
            Ok(()) => {
                let after = doc.clone();
                self.notice = None;
                crate::config::reload(cx);
                crate::undo::settings_changed(&before, &after, cx);
            }
            Err(err) => {
                log::error!("could not save settings: {err:#}");
                self.notice = Some(format!("Could not save: {err}").into());
            }
        }
        cx.notify();
    }

    fn level(&self) -> Option<u32> {
        match &self.raising {
            Some(raising) => Some(raising.level),
            None => prefs::level(self.doc.as_ref().ok()?, "open_at"),
        }
    }

    fn raise(&mut self, level: u32, by_mouse: bool, window: &mut Window, cx: &mut Context<Self>) {
        let level = level.min(100);
        if self.raising.is_none() || self.level() != Some(level) {
            crate::launcher::preview_level(Some(level), window, cx);
        }
        self.raising = Some(Raising { level, by_mouse });
        cx.notify();
    }

    fn raise_by(&mut self, steps: i32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(raising) = &self.raising else {
            return false;
        };
        let step = placement::LauncherTop::STEP;
        let level = (raising.level / step) as i32 + steps;
        self.raise(level.max(0) as u32 * step, false, window, cx);
        true
    }

    fn raise_to(&mut self, x: Pixels, window: &mut Window, cx: &mut Context<Self>) {
        let line = self.line_at.get();
        let along = ((x - line.origin.x) / line.size.width).clamp(0., 1.);
        self.raise((along * 100.).round() as u32, true, window, cx);
    }

    fn keep_level(&mut self, level: Option<u32>, window: &mut Window, cx: &mut Context<Self>) {
        self.raising = None;
        self.write(cx, |doc| prefs::set_level(doc, "open_at", level));
        crate::launcher::preview_level(self.level(), window, cx);
    }

    fn undo_here(&mut self, _: &UndoHere, window: &mut Window, cx: &mut Context<Self>) {
        let level = self.level();
        self.raising = None;
        if let Some(undone) = crate::undo::run_here(self.opened, cx) {
            self.read_again();
            self.notice = Some(format!("Undone: {undone}").into());
            self.armed = None;
            self.selected = self.selected.min(self.rows(cx).len().saturating_sub(1));
            cx.notify();
        }
        if self.level() != level {
            crate::launcher::preview_level(self.level(), window, cx);
        }
    }

    fn select(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.selected = ix;
        self.armed = None;
        self.scroll.scroll_to_item(ix);
        cx.notify();
    }

    fn keep_selected(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        let selected = self.rows(cx).get(self.selected).cloned();
        change(self);
        let Some(selected) = selected else { return };
        let now = self.rows(cx).iter().position(|row| row.is(&selected));
        if let Some(ix) = now.filter(|ix| *ix != self.selected) {
            self.selected = ix;
            self.scroll.scroll_to_item(ix);
        }
    }

    fn set_section(&mut self, section: Section, cx: &mut Context<Self>) {
        self.search.update(cx, |search, cx| search.clear(cx));
        self.section = section;
        self.editor = None;
        self.line = None;
        self.picker = None;
        self.armed = None;
        self.selected = self.first_row(cx);
        self.scroll.scroll_to_item(0);
        self.look_up_ai(cx);
        cx.notify();
    }

    fn is_searching(&self, cx: &App) -> bool {
        !self.search.read(cx).text().trim().is_empty()
    }

    fn find(&self, cx: &App) -> Vec<Found> {
        let mut all: Vec<Found> = Vec::new();
        for section in Section::all() {
            if self.doc.is_err() && section != Section::General {
                break;
            }
            let (mut group, mut label) = ("", "");
            for row in self.rows_of(section, cx) {
                match row {
                    Row::Heading(title) | Row::Fold(title, _) => {
                        (group, label) = (title, "");
                        continue;
                    }
                    Row::Label(title) => {
                        label = title;
                        continue;
                    }
                    Row::HotkeysFor(_) => continue,
                    _ => {}
                }
                let mut texts = self.texts(section, &row, cx);
                texts.section = format!("{} {group} {label}", section.title());
                all.push(Found {
                    section,
                    row,
                    texts,
                });
            }
        }
        all.sort_by_key(|found| found.section == Section::Hotkeys);
        let texts: Vec<Texts> = all.iter().map(|found| found.texts.clone()).collect();
        let mut all: Vec<Option<Found>> = all.into_iter().map(Some).collect();
        let best = find_setting::find(self.search.read(cx).text(), &texts).into_iter();
        best.filter_map(|ix| all[ix].take()).collect()
    }

    fn texts(&self, section: Section, row: &Row, cx: &App) -> Texts {
        let (title, help, words): (&str, &str, &str) = match row {
            Row::Field(field) => return field.texts(),
            Row::Entry(name, text) => {
                return Texts {
                    title: name.clone(),
                    help: text.replace('\n', " ⏎ "),
                    ..Texts::default()
                };
            }
            Row::Shortcut(shortcut) => {
                let parts = [&shortcut.hotkey, &shortcut.name];
                let parts: Vec<&str> = parts.into_iter().flatten().map(String::as_str).collect();
                return Texts {
                    title: shortcut.title.clone(),
                    help: match parts.is_empty() {
                        true => "No hotkey yet".into(),
                        false => parts.join(" · "),
                    },
                    words: "hotkey shortcut".into(),
                    ..Texts::default()
                };
            }
            Row::AiAccess(provider, ready) => {
                let (title, help, _) = self.ai_access(*provider, ready.as_ref());
                return Texts {
                    title,
                    help,
                    words: format!("{} account api key sign in log in", provider.title()),
                    ..Texts::default()
                };
            }
            Row::Device(device) => {
                return Texts {
                    title: device.name.clone(),
                    help: "A computer of yours".into(),
                    words: "device paired".into(),
                    ..Texts::default()
                };
            }
            Row::Installed => {
                let installed = crate::plugin_host::list(cx).iter();
                let names: Vec<String> = installed.map(|one| one.name.to_string()).collect();
                return Texts {
                    title: INSTALLED.into(),
                    help: names.join(", "),
                    words: "plugins addons folder".into(),
                    ..Texts::default()
                };
            }
            Row::Store => (
                STORE,
                "Weather, notes, a dictionary and more to add with one Enter.",
                "plugins addons install",
            ),
            Row::Scripts => (
                SCRIPTS,
                "A script in the scripts folder becomes a command.",
                "shell python powershell",
            ),
            Row::Heading(title) | Row::Fold(title, _) | Row::Label(title) => (title, "", ""),
            Row::HotkeysFor(title) => (title, "", ""),
            Row::AiCommand(command) => {
                return Texts {
                    title: command.title.clone(),
                    help: command.who.clone().unwrap_or_default(),
                    words: "ai command text model".into(),
                    ..Texts::default()
                };
            }
            Row::Add if section == Section::Aliases => (
                add_label(section),
                "",
                "new create alias link website folder",
            ),
            Row::Add => (add_label(section), "", "new create"),
            Row::ReadyHotkeys(false) => {
                (READY.0, "For halves of the screen and more.", "shortcuts")
            }
            Row::ReadyHotkeys(true) => {
                (READY.1, "Change each of them, or remove them.", "shortcuts")
            }
            Row::OpenFile => (OPEN_FILE.0, OPEN_FILE.1, "config configuration"),
            Row::ClearClipboard => (CLEAR_CLIPBOARD.0, CLEAR_CLIPBOARD.1, "delete remove"),
            Row::RemoveFfmpeg => (REMOVE_FFMPEG.0, REMOVE_FFMPEG.1, "delete uninstall"),
            Row::ShowCode(_) => (SHOW_CODE.0, SHOW_CODE.1, "pair device sync link show"),
            Row::TypeCode => (TYPE_CODE.0, TYPE_CODE.1, "pair device sync link connect"),
            Row::NotFrom(apps) => {
                let help = match apps.as_str() {
                    "" => NOT_FROM.1,
                    apps => apps,
                };
                (NOT_FROM.0, help, "exclude ignore private clipboard")
            }
            Row::AiModel(_) => (AI_MODEL.0, AI_MODEL.1, "ai"),
            Row::AiEffort(_) => (AI_EFFORT.0, AI_EFFORT.1, "ai effort reasoning thinking"),
            Row::AiUsage => (AI_USAGE.0, AI_USAGE.1, "limits plan chatgpt"),
        };
        Texts {
            title: title.into(),
            help: help.into(),
            words: words.into(),
            ..Texts::default()
        }
    }

    fn search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    fn type_to_search(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let keys = &event.keystroke;
        let held = &keys.modifiers;
        let busy = self.picker.is_some() || self.raising.is_some() || self.recording.is_some();
        let command = held.platform || held.control != held.alt || held.function;
        let option = cfg!(target_os = "macos") && held.alt && !held.control && !held.platform;
        if !self.focus.is_focused(window) || busy || (command && !option) {
            return;
        }
        let Some(typed) = keys.key_char.as_deref() else {
            return;
        };
        let space = typed.trim().is_empty() && !self.is_searching(cx);
        if space || typed.chars().any(char::is_control) {
            return;
        }
        let text = format!("{}{typed}", self.search.read(cx).text());
        self.search
            .update(cx, |search, cx| search.set_text(&text, cx));
        window.focus(&self.search.focus_handle(cx), cx);
        cx.stop_propagation();
    }

    fn search_edited(&mut self, cx: &mut Context<Self>) {
        let searching = self.is_searching(cx);
        self.found = 0;
        self.found_scroll.scroll_to_item(0);
        if searching && !self.searched {
            self.look_up_ai(cx);
        }
        self.searched = searching;
        if searching {
            log::debug!("{} settings found", self.find(cx).len());
        }
        cx.notify();
    }

    fn close_open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_recording(cx);
        if self.raising.take().is_some() {
            crate::launcher::preview_level(self.level(), window, cx);
        }
        self.editor = None;
        self.line = None;
        self.picker = None;
        self.armed = None;
        cx.notify();
    }

    fn leave_empty_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_searching(cx) && self.search.focus_handle(cx).is_focused(window) {
            window.focus(&self.focus, cx);
        }
    }

    fn step_found(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        if !self.is_searching(cx) {
            return false;
        }
        let count = self.find(cx).len().max(1) as isize;
        self.found = (self.found as isize + by).rem_euclid(count) as usize;
        self.found_scroll.scroll_to_item(self.found);
        cx.notify();
        true
    }

    fn open_found(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.find(cx).into_iter().nth(ix) else {
            return;
        };
        self.notice = None;
        self.set_section(found.section, cx);
        let mut fold = None;
        for row in self.rows_of(found.section, cx) {
            match row {
                Row::Fold(title, _) => fold = Some(title),
                Row::Heading(_) => fold = None,
                row if row.is(&found.row) => break,
                _ => {}
            }
        }
        fold.into_iter().for_each(|title| self.unfold(title));
        let rows = self.rows(cx);
        let row = rows.iter().position(|row| row.is(&found.row));
        self.select(row.unwrap_or(0), cx);
        window.focus(&self.focus, cx);
        log::info!("found {:?} in {}", found.texts.title, found.section.title());
    }

    fn step(&mut self, by: isize, cx: &mut Context<Self>) {
        let rows = self.rows(cx);
        let count = rows.len().max(1) as isize;
        let mut ix = self.selected as isize;
        for _ in 0..count {
            ix = (ix + by).rem_euclid(count);
            if !rows.get(ix as usize).is_some_and(Row::is_title) {
                break;
            }
        }
        self.select(ix as usize, cx);
    }

    fn up(&mut self, _: &Up, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_empty_search(window, cx);
        if self.step_found(-1, cx) || self.raise_by(1, window, cx) {
        } else if let Some(picker) = &mut self.picker {
            let count = picker.options.len();
            picker.selected = (picker.selected + count - 1) % count;
            picker.scroll.scroll_to_item(picker.selected);
            cx.notify();
        } else if self.editor.is_none() && self.line.is_none() {
            self.step(-1, cx);
        }
    }

    fn down(&mut self, _: &Down, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_empty_search(window, cx);
        if self.step_found(1, cx) || self.raise_by(-1, window, cx) {
        } else if let Some(picker) = &mut self.picker {
            picker.selected = (picker.selected + 1) % picker.options.len();
            picker.scroll.scroll_to_item(picker.selected);
            cx.notify();
        } else if self.editor.is_none() && self.line.is_none() {
            self.step(1, cx);
        }
    }

    fn next_section(&mut self, _: &NextSection, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_empty_search(window, cx);
        if self.step_found(1, cx) {
            return;
        }
        if let Some(editor) = &self.editor {
            let name_focused = editor.name.focus_handle(cx).is_focused(window);
            let next = if name_focused {
                editor.text.focus_handle(cx)
            } else {
                editor.name.focus_handle(cx)
            };
            window.focus(&next, cx);
            return;
        }
        if self.picker.is_some() || self.line.is_some() || self.raise_by(1, window, cx) {
            return;
        }
        let mut after = Section::all().cycle();
        after.find(|section| *section == self.section);
        self.set_section(after.next().unwrap_or(Section::General), cx);
    }

    fn prev_section(&mut self, _: &PrevSection, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_empty_search(window, cx);
        if self.step_found(-1, cx) {
            return;
        }
        if self.editor.is_some() {
            self.next_section(&NextSection, window, cx);
            return;
        }
        if self.picker.is_some() || self.line.is_some() || self.raise_by(-1, window, cx) {
            return;
        }
        let mut before = Section::all().take_while(|section| *section != self.section);
        let last = || Section::all().next_back();
        let before = before.by_ref().last().or_else(last);
        self.set_section(before.unwrap_or(Section::General), cx);
    }

    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        if self.recording.is_some() {
            self.stop_recording(cx);
        } else if self.raising.take().is_some() {
            crate::launcher::preview_level(self.level(), window, cx);
        } else if self.is_searching(cx) {
            self.search.update(cx, |search, cx| search.clear(cx));
            window.focus(&self.focus, cx);
        } else if self.picker.take().is_some() || self.armed.take().is_some() {
        } else if self.editor.take().is_some() || self.line.take().is_some() {
            window.focus(&self.focus, cx);
        } else {
            cx.emit(Close(None));
        }
        cx.notify();
    }

    fn activate(&mut self, _: &Activate, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_empty_search(window, cx);
        if self.is_searching(cx) {
            self.open_found(self.found, window, cx);
            return;
        }
        if let Some(raising) = &self.raising {
            self.keep_level(Some(raising.level), window, cx);
            return;
        }
        if let Some(picker) = self.picker.take_if(|picker| picker.several) {
            if let Some((value, _)) = picker.options.get(picker.selected) {
                self.notice = is_held(picker.key)
                    .then(crate::move_windows::not_allowed)
                    .flatten()
                    .map(Into::into);
                self.write(cx, |doc| match is_held(picker.key) {
                    true => prefs::toggle_held(doc, picker.key, value),
                    false => prefs::toggle_in_list(doc, picker.key, &picker.options[1..], value),
                });
            }
            self.picker = Some(picker);
            return;
        }
        if let Some(picker) = self.picker.take() {
            let Some((value, _)) = picker.options.get(picker.selected) else {
                return;
            };
            let key = picker.key;
            match &picker.entry {
                None if is_number(key) => {
                    let number = value.parse().unwrap_or(0);
                    self.write(cx, |doc| prefs::set_number(doc, key, number));
                }
                None => self.write(cx, |doc| prefs::set_str(doc, key, value)),
                Some(name) => self.write(cx, |doc| match value.as_str() {
                    "" => prefs::remove_entry(doc, key, name),
                    value => prefs::set_entry(doc, key, None, name, value),
                }),
            }
            return;
        }
        if self.editor.is_some() {
            self.save_editor(window, cx);
            return;
        }
        if self.line.is_some() {
            self.save_line(window, cx);
            return;
        }
        if let Some(row) = self.rows(cx).get(self.selected).cloned() {
            self.activate_row(row, window, cx);
        }
    }

    fn activate_row(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        self.armed = None;
        match row {
            Row::Field(field) => match field.kind {
                Kind::Toggle { .. } if field.key == "@autostart" => {
                    let enable = !crate::autostart::is_enabled();
                    if let Err(err) = crate::autostart::set_enabled(enable) {
                        log::error!("could not change start at login: {err:#}");
                        self.notice = Some(format!("Could not change it: {err}").into());
                    }
                    crate::tray::sync(cx);
                    cx.notify();
                }
                Kind::Toggle { .. } => {
                    let Ok(doc) = &self.doc else { return };
                    let on = prefs::current(doc, field) == "true";
                    self.write(cx, |doc| prefs::set_bool(doc, field.key, !on));
                }
                Kind::Choice { options, .. } | Kind::Number { options } => {
                    let Ok(doc) = &self.doc else { return };
                    let options = options();
                    let current = prefs::current(doc, field);
                    let selected = options
                        .iter()
                        .position(|(v, _)| v.eq_ignore_ascii_case(&current))
                        .unwrap_or(0);
                    let scroll = ScrollHandle::new();
                    scroll.scroll_to_item(selected);
                    self.picker = Some(Picker {
                        key: field.key,
                        entry: None,
                        label: field.label,
                        options,
                        several: false,
                        selected,
                        scroll,
                    });
                    cx.notify();
                }
                Kind::Several { options } => {
                    let everything = (String::new(), "Everything".to_string());
                    self.picker = Some(Picker {
                        key: field.key,
                        entry: None,
                        label: field.label,
                        options: [everything].into_iter().chain(options()).collect(),
                        several: true,
                        selected: 0,
                        scroll: ScrollHandle::new(),
                    });
                    cx.notify();
                }
                Kind::Held => {
                    let keys = [("", "Off")].into_iter().chain(lamhix_core::gesture::KEYS);
                    self.picker = Some(Picker {
                        key: field.key,
                        entry: None,
                        label: field.label,
                        options: keys.map(|(v, l)| (v.into(), l.into())).collect(),
                        several: true,
                        selected: 1,
                        scroll: ScrollHandle::new(),
                    });
                    cx.notify();
                }
                Kind::Level => {
                    let usual = crate::launcher::usual_level(window, cx);
                    self.raise(self.level().unwrap_or(usual), false, window, cx);
                }
                Kind::Hotkey { .. } => self.record(None, None, cx),
            },
            Row::Shortcut(shortcut) if !shortcut.gone => self.record(Some(shortcut.id), None, cx),
            Row::Shortcut(_) | Row::Heading(_) | Row::Label(_) => {}
            Row::Fold(title, _) => {
                match self.unfolded.contains(&title) {
                    true => self.unfolded.retain(|open| *open != title),
                    false => self.unfolded.push(title),
                }
                cx.notify();
            }
            Row::HotkeysFor(title) => {
                self.set_section(Section::Hotkeys, cx);
                self.unfold(title);
                let mut rows = self.rows(cx).into_iter();
                let fold = rows.position(|row| matches!(row, Row::Fold(of, _) if of == title));
                self.select(fold.unwrap_or(0), cx);
            }
            Row::AiCommand(command) => {
                let name = command.id.strip_prefix(commands::ID).unwrap_or_default();
                self.pick_command_ai(name.to_string(), cx);
            }
            Row::ReadyHotkeys(false) => {
                let mut added = 0;
                self.write(cx, |doc| added = prefs::add_ready_hotkeys(doc));
                log::info!("{added} ready hotkeys added");
                self.notice = Some(format!("{added} hotkeys are set.").into());
            }
            Row::ReadyHotkeys(true) => {
                self.write(cx, prefs::remove_ready_hotkeys);
                log::info!("the ready hotkeys are gone");
            }
            Row::Add => self.open_editor(None, String::new(), window, cx),
            Row::Entry(name, text) => self.open_editor(Some(name), text, window, cx),
            Row::OpenFile => {
                if let Err(err) = crate::config::open_in_editor(cx) {
                    log::error!("could not open settings: {err:#}");
                }
            }
            Row::Scripts => {
                if let Err(err) = crate::script_runner::open_dir(cx) {
                    log::error!("could not open the scripts folder: {err:#}");
                    self.notice = Some(format!("Could not open the scripts folder: {err}").into());
                }
                cx.notify();
            }
            Row::Store => cx.emit(Close(Some(lamhix_core::store::PREFIX))),
            Row::Installed => {
                if let Err(err) = crate::plugin_host::open_dir(cx) {
                    log::error!("could not open the extensions folder: {err:#}");
                    self.notice =
                        Some(format!("Could not open the extensions folder: {err}").into());
                }
                cx.notify();
            }
            Row::AiAccess(provider, ready) => match (provider.access(), ready) {
                (_, None) => {}
                (Access::SignIn, Some(Ready::Yes(_))) => {}
                (Access::SignIn, _) => self.sign_in(provider, cx),
                (Access::Key(_), _) => self.open_line(LineFor::AiKey(provider), "", window, cx),
                (Access::Program(_), Some(Ready::Installing)) => {}
                (Access::Program(_), Some(Ready::No)) => self.sign_in(provider, cx),
                (Access::Program(_), Some(Ready::Missing)) if provider == Provider::ClaudeCode => {
                    self.install_claude_code(cx)
                }
                (Access::Program(_), _) => self.look_up_ai(cx),
            },
            Row::AiModel(provider) => self.pick_model(provider, cx),
            Row::AiEffort(provider) => self.pick_effort(provider, cx),
            Row::AiUsage => {
                if let Err(err) = lamhix_core::open_target(USAGE_URL) {
                    self.notice = Some(format!("Could not open the browser: {err}").into());
                    cx.notify();
                }
            }
            Row::Device(_) => {}
            Row::ShowCode(Some(_)) => crate::devices::hide_code(cx),
            Row::ShowCode(None) => {
                if let Err(err) = crate::devices::show_code(cx) {
                    log::error!("no code to show: {err:#}");
                    self.notice = Some(format!("Could not start: {err:#}").into());
                }
                cx.notify();
            }
            Row::TypeCode => self.open_line(LineFor::Code, "", window, cx),
            Row::NotFrom(apps) => self.open_line(LineFor::NotFrom, &apps, window, cx),
            Row::ClearClipboard => {
                crate::clipboard_watch::clear(cx);
                self.notice = Some("Clipboard history cleared. Undo brings it back.".into());
                cx.notify();
            }
            Row::RemoveFfmpeg => {
                self.notice = Some(match crate::convert::ffmpeg::remove() {
                    Ok(()) => "FFmpeg is removed.".into(),
                    Err(err) => format!("Could not remove FFmpeg: {err}").into(),
                });
                self.selected = self.selected.min(self.rows(cx).len().saturating_sub(1));
                cx.notify();
            }
        }
    }

    fn remove(&mut self, _: &Remove, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_searching(cx) {
            window.focus(&self.search.focus_handle(cx), cx);
            return;
        }
        if self.editor.is_some() || self.picker.is_some() || self.line.is_some() {
            return;
        }
        let name = match self.rows(cx).get(self.selected).cloned() {
            Some(Row::Field(Field {
                kind: Kind::Level, ..
            })) => {
                self.keep_level(None, window, cx);
                return;
            }
            Some(Row::Entry(name, _)) => name,
            Some(Row::Device(device)) => device.id,
            Some(Row::AiAccess(provider, Some(Ready::Yes(_)))) if removable(provider) => {
                AI_ACCESS.into()
            }
            Some(Row::Shortcut(s)) if s.hotkey.is_some() || s.name.is_some() => s.id,
            _ => return,
        };
        if self.armed.as_deref() == Some(name.as_str()) {
            self.remove_entry(&name, cx);
        } else {
            self.armed = Some(name);
            cx.notify();
        }
    }

    fn remove_entry(&mut self, name: &str, cx: &mut Context<Self>) {
        self.armed = None;
        if name == AI_ACCESS {
            if let Some(provider) = self.provider() {
                self.remove_ai_access(provider, cx);
            }
        } else if self.section == Section::Computers {
            crate::devices::remove(name, cx);
        } else if self.section == Section::Hotkeys {
            self.write(cx, |doc| {
                prefs::remove_entry(doc, "hotkeys", name);
                prefs::remove_entry(doc, "short_names", name);
            });
        } else if let Some(table) = self.section.table() {
            self.write(cx, |doc| {
                prefs::remove_entry(doc, table, name);
                if table == "places" {
                    rename_place(doc, name, None);
                }
            });
        }
        let count = self.rows(cx).len();
        self.selected = self.selected.min(count.saturating_sub(1));
    }

    fn open_editor(
        &mut self,
        old: Option<String>,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = self.section.table() else {
            return;
        };
        let (name_hint, text_hint) = match table {
            "snippets" => ("sig", "Best regards,\\nSam"),
            "ai_commands" => ("To bullet points", "Turn it into short bullet points."),
            "places" => ("Reading", "20 0 60 100"),
            _ => ("gh", "https://github.com/notifications"),
        };
        let name = new_input(name_hint, old.as_deref().unwrap_or_default(), cx);
        let grid = (table == "places").then(|| {
            let half = Area::parse("0 0 50 100").unwrap_or(Area::ALL);
            let area = Area::parse(&text).unwrap_or(half);
            let grid = cx.new(|cx| GridView::new(area, false, cx));
            let chosen = cx.subscribe_in(&grid, window, |this, _, event, window, cx| {
                match (event, &this.editor) {
                    (GridEvent::Changed(area), Some(editor)) => {
                        let area = area.to_text();
                        editor.text.update(cx, |text, cx| text.set_text(&area, cx));
                    }
                    (GridEvent::Chosen(_), _) => this.save_editor(window, cx),
                    (GridEvent::Back, _) => this.back(&Back, window, cx),
                    _ => {}
                }
            });
            (grid, chosen)
        });
        let text = new_input(text_hint, &to_one_line(&text), cx);
        text.update(cx, |text, _| text.set_line_break("\\n"));
        window.focus(&name.focus_handle(cx), cx);
        self.editor = Some(Editor {
            table,
            old,
            name,
            text,
            grid,
            error: None,
        });
        cx.notify();
    }

    fn open_line(
        &mut self,
        what: LineFor,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let hint = match what {
            LineFor::Code => "482 913",
            LineFor::NotFrom => "KeePassXC, Signal",
            LineFor::AiKey(_) => "Paste the key",
            LineFor::ShortName(..) => "for example: v",
        };
        let input = new_input(hint, text, cx);
        window.focus(&input.focus_handle(cx), cx);
        self.notice = None;
        self.line = Some(LineEditor {
            what,
            input,
            error: None,
            busy: None,
        });
        cx.notify();
    }

    fn save_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = &mut self.line else { return };
        if line.busy.is_some() {
            return;
        }
        let text = line.input.read(cx).text().trim().to_string();
        match line.what.clone() {
            LineFor::ShortName(id, title) => {
                let fold = lamhix_core::lang::fold;
                let names = match &self.doc {
                    Ok(doc) => prefs::entries(doc, "short_names"),
                    Err(_) => Vec::new(),
                };
                let taken = names
                    .into_iter()
                    .find(|(other, name)| *other != id && fold(name) == fold(&text));
                if let Some((other, _)) = taken {
                    let other = crate::launcher::item_title(&other, cx);
                    line.error = Some(format!("\"{text}\" is already for {other}."));
                    cx.notify();
                    return;
                }
                log::info!("short name for {title}: {text:?}");
                self.line = None;
                window.focus(&self.focus, cx);
                self.write(cx, |doc| match text.as_str() {
                    "" => prefs::remove_entry(doc, "short_names", &id),
                    name => prefs::set_entry(doc, "short_names", None, &id, name),
                });
            }
            LineFor::NotFrom => {
                self.line = None;
                window.focus(&self.focus, cx);
                self.write(cx, |doc| prefs::set_str(doc, "share_not_from", &text));
            }
            LineFor::AiKey(provider) => {
                if text.is_empty() {
                    line.error = Some("Paste the key first.".into());
                    cx.notify();
                    return;
                }
                line.error = None;
                let tried = crate::ai::set_key(provider, text, cx);
                let task = cx.spawn_in(window, async move |this, cx| {
                    let tried = tried.await;
                    this.update_in(cx, |this, window, cx| {
                        match tried {
                            Ok(()) => {
                                this.line = None;
                                this.look_up_ai(cx);
                                window.focus(&this.focus, cx);
                            }
                            Err(problem) => {
                                if let Some(line) = &mut this.line {
                                    line.busy = None;
                                    line.error = Some(problem);
                                }
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                });
                line.busy = Some((None, task));
                cx.notify();
            }
            LineFor::Code => {
                line.error = None;
                let (joining, joined) = crate::devices::join(text, cx);
                let task = cx.spawn_in(window, async move |this, cx| {
                    let joined = joined.await;
                    this.update_in(cx, |this, window, cx| {
                        match joined {
                            Ok(name) => {
                                this.line = None;
                                let rows = this.rows(cx);
                                let row = rows.iter().position(
                                    |row| matches!(row, Row::Device(d) if d.name == name),
                                );
                                this.selected = row.unwrap_or(this.selected);
                                this.scroll.scroll_to_item(this.selected);
                                window.focus(&this.focus, cx);
                            }
                            Err(err) => {
                                log::info!("not paired: {err}");
                                if let Some(line) = &mut this.line {
                                    line.busy = None;
                                    line.error = Some(err.to_string());
                                }
                            }
                        }
                        cx.notify();
                    })
                    .ok();
                });
                line.busy = Some((Some(joining), task));
                cx.notify();
            }
        }
    }

    fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = &mut self.editor else {
            return;
        };
        let name = editor.name.read(cx).text().trim().to_string();
        let text = from_one_line(editor.text.read(cx).text().trim());
        let taken = self.doc.as_ref().is_ok_and(|doc| {
            prefs::entries(doc, editor.table)
                .iter()
                .any(|(n, _)| *n == name && Some(n) != editor.old.as_ref())
        });
        let error = if name.is_empty() {
            Some("Give it a name.".to_string())
        } else if editor.table == "places" && Area::parse(&text).is_none() {
            Some(
                "Four numbers from 0 to 100: how far from the left, how far from the top, how \
                 wide and how high. Or drag over the squares."
                    .to_string(),
            )
        } else if text.is_empty() {
            Some(match editor.table {
                "snippets" => "Write the text to paste.".to_string(),
                "ai_commands" => "Write what to do with the text.".to_string(),
                _ => "Write what it opens.".to_string(),
            })
        } else if taken {
            Some(format!("There is already one called \"{name}\"."))
        } else {
            None
        };
        if error.is_some() {
            editor.error = error;
            cx.notify();
            return;
        }
        let editor = self.editor.take().expect("checked");
        self.write(cx, |doc| {
            prefs::set_entry(doc, editor.table, editor.old.as_deref(), &name, &text);
            if let (Some(old), "places") = (&editor.old, editor.table) {
                rename_place(doc, old, Some(&name));
            }
        });
        log::info!("saved {} {name}", editor.table);
        self.selected = self
            .rows(cx)
            .iter()
            .position(|row| matches!(row, Row::Entry(n, _) if *n == name))
            .unwrap_or(0);
        self.scroll.scroll_to_item(self.selected);
        window.focus(&self.focus, cx);
    }

    fn recording_for(&self, id: Option<&str>) -> bool {
        matches!(&self.recording, Some(recording) if recording.id.as_deref() == id)
    }

    fn record(&mut self, id: Option<String>, first: Option<String>, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let keys = crate::hotkey::record(id.clone(), first.clone(), cx, move |pressed, cx| {
            this.update(cx, |this, cx| this.hotkey_pressed(pressed, cx))
                .ok();
        });
        self.notice = None;
        self.recording = Some(Recording {
            id,
            first,
            _keys: keys,
        });
        cx.notify();
    }

    pub fn stop_recording(&mut self, cx: &mut Context<Self>) {
        if self.recording.take().is_some() {
            crate::hotkey::apply(cx);
            cx.notify();
        }
    }

    fn hotkey_pressed(&mut self, pressed: Recorded, cx: &mut Context<Self>) {
        let Some(recording) = &mut self.recording else {
            return;
        };
        let id = recording.id.clone();
        match &pressed {
            Recorded::First(spec) => {
                recording.first = Some(spec.clone());
                self.notice = None;
                cx.notify();
                return;
            }
            Recorded::Problem(problem) => {
                self.notice = Some(problem.clone().into());
                cx.notify();
                return;
            }
            Recorded::Spec(_) | Recorded::Cancel => {}
        }
        if let Recorded::Spec(spec) = pressed {
            log::info!(
                "hotkey for {} set to {spec}",
                id.as_deref().unwrap_or("Lamhix")
            );
            self.write(cx, |doc| match &id {
                Some(id) => prefs::set_entry(doc, "hotkeys", None, id, &spec),
                None => prefs::set_str(doc, "hotkey", &spec),
            });
        }
        self.stop_recording(cx);
    }

    fn shortcuts(&self, cx: &App) -> Vec<Row> {
        let Ok(doc) = &self.doc else {
            return Vec::new();
        };
        let elsewhere = |id: &str| {
            let kinds = [commands::ID, "layout:", placement::OWN];
            id == GRID || AI_OWN.contains(&id) || kinds.iter().any(|kind| id.starts_with(kind))
        };
        let set = self.with_keys(doc);
        let mut ids: Vec<&str> = set.iter().map(|(id, _)| id.as_str()).collect();
        ids.retain(|id| !elsewhere(id));
        let mut set: Vec<Shortcut> = ids
            .iter()
            .copied()
            .chain(
                shortcuts::READY
                    .iter()
                    .map(|(id, _)| *id)
                    .filter(|id| !ids.contains(id) && !elsewhere(id)),
            )
            .map(|id| self.shortcut(id, cx))
            .collect();
        set.sort_by_key(|s| {
            let unset = s.hotkey.is_none() && s.name.is_none();
            (unset, s.title.to_lowercase())
        });
        set.into_iter().map(Row::Shortcut).collect()
    }

    fn shortcut(&self, id: &str, cx: &App) -> Shortcut {
        let get = |table: &str| {
            let entries = prefs::entries(self.doc.as_ref().ok()?, table).into_iter();
            entries
                .into_iter()
                .find(|(name, _)| name == id)
                .map(|(_, v)| v)
        };
        let item = crate::launcher::find_item(id, cx);
        Shortcut {
            gone: item.is_none(),
            place: match &item {
                Some(item) if id.starts_with("layout:") || id.starts_with(placement::OWN) => {
                    Some(item.glyph.clone())
                }
                _ => None,
            },
            title: item.map_or_else(|| id.to_string(), |item| item.title),
            hotkey: get("hotkeys"),
            name: get("short_names"),
            who: id.strip_prefix(commands::ID).map(|name| {
                let choice = self.command_ai(name);
                choice.map_or(USUAL.to_string(), |choice| {
                    match (crate::ai::chosen_model(&choice, cx), &choice.effort) {
                        (model, _) if model.is_empty() => choice.provider.title().to_string(),
                        (model, Some(effort)) => format!("{model} · {}", effort_name(effort)),
                        (model, None) => model,
                    }
                })
            }),
            id: id.to_string(),
        }
    }
}

fn is_number(key: &str) -> bool {
    let mut fields = prefs::FIELDS.iter();
    fields.any(|field| field.key == key && matches!(field.kind, Kind::Number { .. }))
}

fn is_held(key: &str) -> bool {
    let mut fields = prefs::FIELDS.iter();
    fields.any(|field| field.key == key && matches!(field.kind, Kind::Held))
}

fn rename_place(doc: &mut Document, old: &str, new: Option<&str>) {
    if new == Some(old) {
        return;
    }
    let old = format!("{}{old}", placement::OWN);
    for table in ["hotkeys", "short_names"] {
        let entries = prefs::entries(doc, table).into_iter();
        let Some((_, value)) = entries.into_iter().find(|(id, _)| *id == old) else {
            continue;
        };
        prefs::remove_entry(doc, table, &old);
        if let Some(new) = new {
            let new = format!("{}{new}", placement::OWN);
            prefs::set_entry(doc, table, None, &new, &value);
        }
    }
}

const AI_ACCESS: &str = "@ai";
const AI_OWN: [&str; 4] = [commands::CHATS, ASK_SCREEN, SELECTED_TEXT, AI_WRITE];
const GRID: &str = "cmd:gridplace";

fn removable(provider: Provider) -> bool {
    !matches!(provider.access(), Access::Program(_))
}

fn model_key(provider: Provider) -> &'static str {
    match provider {
        Provider::ChatGpt => "ai_models.chatgpt",
        Provider::OpenAi => "ai_models.openai",
        Provider::Claude => "ai_models.claude",
        Provider::ClaudeCode => "ai_models.claude-code",
        Provider::Gemini => "ai_models.gemini",
        Provider::Ollama => "ai_models.ollama",
    }
}

fn effort_key(provider: Provider) -> &'static str {
    match provider {
        Provider::ChatGpt => "ai_efforts.chatgpt",
        Provider::OpenAi => "ai_efforts.openai",
        Provider::Claude => "ai_efforts.claude",
        Provider::ClaudeCode => "ai_efforts.claude-code",
        Provider::Gemini => "ai_efforts.gemini",
        Provider::Ollama => "ai_efforts.ollama",
    }
}

const OWN_EFFORT: &str = "Set by the model";

const SCRIPTS: &str = "Script commands";
const STORE: &str = "Extension store";
const INSTALLED: &str = "Installed extensions";
const READY: (&str, &str) = ("Set ready hotkeys", "Ready hotkeys are set");
const OPEN_FILE: (&str, &str) = (
    "Edit settings.toml",
    "The same settings as a text file, for editing by hand.",
);
const AI_MODEL: (&str, &str) = (
    "Model for questions",
    "Answers you and changes the text you select. Larger ones know more, smaller ones are faster.",
);
const AI_EFFORT: (&str, &str) = (
    "How long it thinks",
    "For questions. Higher is better at hard ones, lower answers sooner.",
);
const AI_USAGE: (&str, &str) = (
    "Manage usage",
    "See and limit what Lamhix takes of your plan, on ChatGPT's site.",
);
const SHOW_CODE: (&str, &str) = (
    "Connect another computer",
    "Copy on one and paste on the other, and keep their settings the same. This shows a code \
     to type there, in the same place.",
);
const TYPE_CODE: (&str, &str) = (
    "Type a code",
    "If the other computer already shows six digits, type them here.",
);
const NOT_FROM: (&str, &str) = (
    "Never from these apps",
    "What you copy in them stays on this computer.",
);
const CLEAR_CLIPBOARD: (&str, &str) = (
    "Clear clipboard history",
    "Forget everything you copied, except what you pinned.",
);
const REMOVE_FFMPEG: (&str, &str) = (
    "Remove FFmpeg",
    "Lamhix got it to convert files, and gets it again when that needs it.",
);

fn add_label(section: Section) -> &'static str {
    match section {
        Section::Snippets => "Add a snippet",
        Section::Ai => "Add a command of your own",
        Section::Windows => "Add a place",
        _ => "Add a quicklink",
    }
}

pub fn switch(on: bool) -> impl IntoElement {
    div()
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .p(px(2.))
        .flex()
        .items_center()
        .rounded_full()
        .when(on, |s| s.justify_end().bg(rgb(theme::get().fast)))
        .when(!on, |s| {
            s.bg(rgba(theme::get().keycap))
                .border_1()
                .border_color(rgba(theme::get().border))
        })
        .child(div().size(px(16.)).rounded_full().bg(rgb(if on {
            theme::get().panel_solid
        } else {
            theme::get().muted
        })))
}

fn second_key_button(ix: usize) -> gpui::Stateful<gpui::Div> {
    div()
        .id(("second-key", ix))
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded(px(6.))
        .text_xs()
        .text_color(rgb(theme::get().faint))
        .hover(|b| {
            b.bg(rgba(theme::get().hover))
                .text_color(rgb(theme::get().text))
        })
        .child("+ second key")
}

fn remove_button(ix: usize) -> gpui::Stateful<gpui::Div> {
    div()
        .id(("remove", ix))
        .flex_none()
        .px_2()
        .py_0p5()
        .rounded(px(6.))
        .text_xs()
        .text_color(rgb(theme::get().faint))
        .hover(|b| {
            b.bg(rgba(theme::get().warn_soft))
                .text_color(rgb(theme::get().warn))
        })
        .child("Remove")
}

pub(crate) const SECOND_STEP_HELP: &str =
    "Now press the key that comes after it: a plain letter will do. Esc cancels.";

pub(crate) fn first_step(spec: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(hotkey_caps(spec))
        .child("then…")
}

pub(crate) fn press_the_keys(first: Option<&str>) -> impl IntoElement {
    div()
        .flex_none()
        .px_2p5()
        .h(px(28.))
        .flex()
        .items_center()
        .rounded(px(7.))
        .border_1()
        .border_color(rgb(theme::get().accent))
        .text_color(rgb(theme::get().accent))
        .map(|field| match first {
            Some(first) => field.child(first_step(first)),
            None => field.child("Press the keys…"),
        })
}

fn value_button(label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_none()
        .max_w(px(250.))
        .h(px(28.))
        .px_2p5()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(7.))
        .border_1()
        .border_color(rgba(theme::get().border))
        .bg(rgba(theme::get().keycap))
        .child(div().truncate().child(label.into()))
        .child(div().text_color(rgb(theme::get().muted)).child("⌄"))
}

pub(crate) fn hotkey_caps(spec: &str) -> impl IntoElement {
    let keys = |step: &str| -> Vec<AnyElement> {
        step.split('+')
            .map(|part| keycap(key_name(part.trim())).into_any_element())
            .collect()
    };
    let then = || {
        let muted = rgb(theme::get().muted);
        div().text_xs().text_color(muted).child("then")
    };
    div()
        .flex()
        .items_center()
        .gap_1()
        .map(|caps| match spec.split_once(crate::hotkey::THEN) {
            Some((first, second)) => caps
                .children(keys(first))
                .child(then())
                .children(keys(second)),
            None => caps.children(keys(spec)),
        })
}

fn key_name(part: &str) -> String {
    if let Some(way) = part.strip_prefix("Arrow") {
        let arrows = [("Left", "←"), ("Right", "→"), ("Up", "↑"), ("Down", "↓")];
        let arrow = arrows.iter().find(|(name, _)| *name == way);
        return arrow.map_or(part, |(_, arrow)| arrow).to_string();
    }
    if !cfg!(target_os = "macos") {
        return part.to_string();
    }
    match part.to_ascii_lowercase().as_str() {
        "alt" | "option" => "⌥ Option".into(),
        "cmd" | "command" | "super" => "⌘ Cmd".into(),
        "ctrl" | "control" => "⌃ Control".into(),
        "shift" => "⇧ Shift".into(),
        _ => part.to_string(),
    }
}

fn input_field(label: &'static str, input: &Entity<TextInput>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::get().muted))
                .child(label),
        )
        .child(
            div()
                .h(px(34.))
                .px_2p5()
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(rgba(theme::get().border))
                .bg(rgba(theme::get().keycap))
                .child(div().flex_1().child(input.clone())),
        )
}

fn label_block(label: impl Into<SharedString>, help: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_0p5()
        .child(div().truncate().child(label.into()))
        .child(
            div()
                .text_xs()
                .text_color(rgb(theme::get().muted))
                .child(help.into()),
        )
}

impl SettingsView {
    fn render_level(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let chosen = self.level();
        let level = chosen.unwrap_or_else(|| crate::launcher::usual_level(window, cx));
        let (line_at, this) = (self.line_at.clone(), cx.entity());
        let held = matches!(&self.raising, Some(raising) if raising.by_mouse);
        let follow = canvas(
            move |bounds, _, _| line_at.set(bounds),
            move |_, _, window, _| {
                if !held {
                    return;
                }
                let moved = this.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        moved.update(cx, |this, cx| this.raise_to(event.position.x, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() {
                        this.update(cx, |this, cx| {
                            let level = this.level();
                            this.keep_level(level, window, cx);
                        });
                    }
                });
            },
        );
        let part = relative(level as f32 / 100.);
        let line = div()
            .id("level")
            .relative()
            .w(px(150.))
            .h(px(28.))
            .flex()
            .items_center()
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus, cx);
                    this.raise_to(event.position.x, window, cx);
                }),
            )
            .child(follow.absolute().size_full())
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgba(t.border))
                    .child(div().h_full().w(part).rounded_full().bg(rgb(t.accent))),
            )
            .child(
                div()
                    .absolute()
                    .left(part)
                    .ml(px(-7.))
                    .size(px(14.))
                    .rounded_full()
                    .bg(rgb(t.accent))
                    .border_2()
                    .border_color(rgb(match self.raising.is_some() {
                        true => t.text,
                        false => t.panel_solid,
                    })),
            );
        let label = match chosen {
            Some(level) => format!("{level}%"),
            None => "Usual".to_string(),
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_3()
            .child(line)
            .child(
                div()
                    .w(px(44.))
                    .text_right()
                    .text_color(rgb(t.muted))
                    .child(label),
            )
    }

    fn render_row(
        &self,
        ix: usize,
        rows: &[Row],
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = &rows[ix];
        let first = matches!(row, Row::Fold(..))
            || !matches!(ix.checked_sub(1).map(|before| &rows[before]), Some(row) if !matches!(row, Row::Heading(_)));
        let last = rows.get(ix + 1).is_none_or(Row::begins_group);
        let selected = ix == self.selected && self.editor.is_none() && self.line.is_none();
        let doc = self.doc.as_ref().ok();
        let base = div()
            .id(("setting", ix))
            .w_full()
            .min_h(px(54.))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .relative()
            .border_x_1()
            .border_b_1()
            .border_color(rgba(theme::get().divider))
            .bg(rgba(theme::get().footer))
            .when(first, |row| row.border_t_1().rounded_t(px(10.)))
            .when(last, |row| row.rounded_b(px(10.)))
            .when(matches!(row, Row::Fold(..)) && ix > 0, |row| {
                row.when(!matches!(rows[ix - 1], Row::Heading(_)), |row| row.mt_2())
            })
            .cursor_pointer()
            .hover(|row| row.bg(rgba(theme::get().hover)))
            .when(selected, |row| {
                row.bg(rgba(theme::get().selected)).child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(10.))
                        .bottom(px(10.))
                        .w(px(3.))
                        .rounded_full()
                        .bg(rgb(theme::get().accent)),
                )
            })
            .on_click(cx.listener({
                let row = row.clone();
                move |this, _, window, cx| {
                    this.select(ix, cx);
                    this.activate_row(row.clone(), window, cx);
                }
            }));
        match row {
            Row::Field(field) => {
                let control: AnyElement = match (&field.kind, doc) {
                    (Kind::Toggle { .. }, _) if field.key == "@autostart" => {
                        switch(crate::autostart::is_enabled()).into_any_element()
                    }
                    (Kind::Toggle { .. }, Some(doc)) => {
                        switch(prefs::current(doc, field) == "true").into_any_element()
                    }
                    (
                        Kind::Choice { .. }
                        | Kind::Several { .. }
                        | Kind::Held
                        | Kind::Number { .. },
                        Some(doc),
                    ) => value_button(prefs::current_label(doc, field)).into_any_element(),
                    (Kind::Hotkey { .. }, Some(_)) if self.recording_for(None) => {
                        press_the_keys(None).into_any_element()
                    }
                    (Kind::Hotkey { .. }, Some(doc)) => {
                        hotkey_caps(&prefs::current(doc, field)).into_any_element()
                    }
                    (Kind::Level, Some(_)) => self.render_level(window, cx).into_any_element(),
                    _ => div().into_any_element(),
                };
                let help = if self.recording_for(None) && matches!(field.kind, Kind::Hotkey { .. })
                {
                    "Press the new combination. If nothing happens, another app already \
                     uses it; try another one. Esc cancels."
                } else if matches!(field.kind, Kind::Hotkey { .. })
                    && crate::hotkey::spotlight_has_it(cx)
                {
                    "Opens Spotlight until you turn that off in System Settings > Keyboard > \
                     Keyboard Shortcuts > Spotlight."
                } else if matches!(field.kind, Kind::Level) && self.raising.is_some() {
                    "Arrow keys move it, Enter keeps it there. Backspace: its usual place."
                } else {
                    field.help
                };
                base.child(label_block(field.label, help))
                    .child(control)
                    .into_any_element()
            }
            Row::Add => base
                .text_color(rgb(theme::get().accent))
                .child(
                    div()
                        .size(px(22.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgba(theme::get().selected))
                        .child("+"),
                )
                .child(div().flex_1().child(add_label(self.section)))
                .into_any_element(),
            Row::Entry(name, text) => {
                let armed = self.armed.as_deref() == Some(name.as_str());
                let preview = text.replace('\n', " ⏎ ");
                let name_for_delete = name.clone();
                base.when(armed, |row| {
                    row.bg(rgba(theme::get().warn_soft))
                        .border_color(rgba(theme::get().warn_border))
                })
                .child(
                    div()
                        .w(px(120.))
                        .flex_none()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(theme::get().accent))
                        .child(name.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(theme::get().muted))
                        .child(preview),
                )
                .when(armed, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(rgb(theme::get().warn))
                            .child("Press Delete again"),
                    )
                })
                .when(!armed && self.section == Section::Ai, |row| {
                    let id = format!("{}{name}", commands::ID);
                    let who = self.shortcut(&id, cx).who.unwrap_or_default();
                    let name = name.clone();
                    row.child(
                        div()
                            .id(("who", ix))
                            .child(value_button(who))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.pick_command_ai(name.clone(), cx);
                            })),
                    )
                })
                .when(!armed, |row| {
                    row.child(
                        remove_button(ix).on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_entry(&name_for_delete, cx);
                        })),
                    )
                })
                .into_any_element()
            }
            Row::Heading(title) => div()
                .px_1()
                .when(ix > 0, |title| title.pt_5())
                .pb_1p5()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::get().muted))
                .child(*title)
                .into_any_element(),
            Row::Label(title) => base
                .min_h(px(30.))
                .py_1()
                .cursor_default()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(theme::get().faint))
                .child(*title)
                .into_any_element(),
            Row::Fold(title, set) => {
                let open = self.unfolded.contains(title);
                base.min_h(px(46.))
                    .child(
                        div()
                            .w(px(14.))
                            .flex_none()
                            .text_color(rgb(theme::get().accent))
                            .child(if open { "▾" } else { "▸" }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(*title),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_xs()
                            .text_color(rgb(theme::get().faint))
                            .child(match set {
                                0 => "None set".to_string(),
                                set => format!("{set} set"),
                            }),
                    )
                    .into_any_element()
            }
            Row::HotkeysFor(title) => {
                let help = match *title {
                    AI => "For asking, and for each command below.",
                    _ => "One for each place, or ready ones for all of them.",
                };
                base.child(label_block("Hotkeys", help))
                    .child(link_text("Go to Hotkeys →", theme::get().muted))
                    .into_any_element()
            }
            Row::AiCommand(command) => base
                .min_h(px(46.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .child(command.title.clone()),
                )
                .child(value_button(command.who.clone().unwrap_or_default()))
                .into_any_element(),
            Row::ReadyHotkeys(set) => {
                let arrows = match cfg!(target_os = "macos") {
                    true => "⌃⌥ and an arrow",
                    false if cfg!(windows) => "Ctrl+Alt and an arrow",
                    false => "A few keys to press one after the other",
                };
                let (label, help, control) = match set {
                    false => (
                        READY.0,
                        format!(
                            "{arrows} for halves, and more for the rest. Yours stay as they are."
                        ),
                        "Set them",
                    ),
                    true => (
                        READY.1,
                        "Each can be changed below.".to_string(),
                        "Remove them",
                    ),
                };
                base.child(label_block(label, help))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(theme::get().accent))
                            .child(control),
                    )
                    .into_any_element()
            }
            Row::Shortcut(shortcut) => {
                self.render_shortcut(ix, base.min_h(px(44.)).py_1(), shortcut, cx)
            }
            Row::OpenFile => base
                .child(label_block(OPEN_FILE.0, OPEN_FILE.1))
                .child(link_text("Open ↗", theme::get().muted))
                .into_any_element(),
            Row::Scripts => {
                let count = crate::script_runner::list(cx).len();
                let dir = crate::script_runner::dir(cx)
                    .map(|d| d.display().to_string())
                    .unwrap_or_default();
                let found = match count {
                    0 => "None yet".to_string(),
                    1 => "1 command".to_string(),
                    n => format!("{n} commands"),
                };
                base.child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(rgb(theme::get().tile))
                        .text_color(rgb(theme::get().accent))
                        .child("›_"),
                )
                .child(label_block(
                    SCRIPTS,
                    format!(
                        "{found}. A script in {dir} with a \"@lamhix.title\" line becomes a command, in any language."
                    ),
                ))
                .child(link_text("Open folder ↗", theme::get().muted))
                .into_any_element()
            }
            Row::Store => base
                .child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(rgb(theme::get().tile))
                        .text_color(rgb(theme::get().accent))
                        .child("+"),
                )
                .child(label_block(
                    STORE,
                    format!(
                        "{} to add with one Enter. Or type {} and a space.",
                        lamhix_core::store::current()
                            .offers()
                            .iter()
                            .map(|offer| offer.plugin.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", "),
                        lamhix_core::store::PREFIX.trim_end(),
                    ),
                ))
                .child(
                    div()
                        .text_color(rgb(theme::get().muted))
                        .child("Open store →"),
                )
                .into_any_element(),
            Row::Installed => {
                let installed = crate::plugin_host::list(cx);
                let names: Vec<String> = installed
                    .iter()
                    .map(|p| format!("{} ({} ␣)", p.name, p.keyword))
                    .collect();
                let mut text = match names.len() {
                    0 => "None yet. Each folder with an extension.toml is one: open the folder \
                          for an example."
                        .to_string(),
                    _ => format!("{}.", names.join(", ")),
                };
                if let Some(problem) = crate::plugin_host::problems(cx).first() {
                    text.push_str(&format!(" Not loaded: {problem}"));
                }
                base.child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(rgb(theme::get().tile))
                        .text_color(rgb(theme::get().accent))
                        .child("◆"),
                )
                .child(label_block(INSTALLED, text))
                .child(link_text("Open folder ↗", theme::get().muted))
                .into_any_element()
            }
            Row::AiAccess(provider, ready) => {
                let armed = self.armed.as_deref() == Some(AI_ACCESS);
                let yes = matches!(ready, Some(Ready::Yes(_)));
                let (label, help, action) = match armed {
                    true => (
                        provider.title().to_string(),
                        "Press Delete again to remove it".to_string(),
                        "",
                    ),
                    false => self.ai_access(*provider, ready.as_ref()),
                };
                base.when(armed, |row| {
                    row.bg(rgba(theme::get().warn_soft))
                        .border_color(rgba(theme::get().warn_border))
                })
                .child(label_block(label, help))
                .child(link_text(action, theme::get().muted).flex_none())
                .when(yes && removable(*provider), |row| {
                    row.child(remove_button(ix).on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_entry(AI_ACCESS, cx);
                    })))
                })
                .into_any_element()
            }
            Row::AiModel(provider) => {
                let picked = !self.model(*provider).is_empty();
                let shown = match crate::ai::model_shown(*provider, cx) {
                    model if picked => model,
                    model if provider != &Provider::ClaudeCode => match model.is_empty() {
                        true => match self.ai_models.first() {
                            Some(first) => first.title.clone(),
                            None => "Choose…".into(),
                        },
                        false => model,
                    },
                    model if model.is_empty() => "As in Claude Code".into(),
                    model => format!("As in Claude Code: {model}"),
                };
                base.child(label_block(AI_MODEL.0, AI_MODEL.1))
                    .child(value_button(shown))
                    .into_any_element()
            }
            Row::AiEffort(provider) => {
                let effort = self.effort(*provider);
                let shown = match effort.as_str() {
                    "" => OWN_EFFORT,
                    effort => effort_name(effort),
                };
                base.child(label_block(AI_EFFORT.0, AI_EFFORT.1))
                    .child(value_button(shown.to_string()))
                    .into_any_element()
            }
            Row::AiUsage => base
                .child(label_block(AI_USAGE.0, AI_USAGE.1))
                .child(link_text("Open ↗", theme::get().muted))
                .into_any_element(),
            Row::Device(device) => {
                let armed = self.armed.as_deref() == Some(device.id.as_str());
                let help = match (armed, device.connected) {
                    (true, _) => "Press Delete again to disconnect it",
                    (false, true) => "Connected",
                    (false, false) => "Not there now. It connects by itself when it is.",
                };
                let id = device.id.clone();
                let colour = if device.connected {
                    theme::get().fast
                } else {
                    theme::get().faint
                };
                base.when(armed, |row| {
                    row.bg(rgba(theme::get().warn_soft))
                        .border_color(rgba(theme::get().warn_border))
                })
                .child(
                    div()
                        .flex_none()
                        .size(px(8.))
                        .rounded_full()
                        .bg(rgb(colour)),
                )
                .child(label_block(device.name.clone(), help))
                .child(
                    remove_button(ix).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.remove_entry(&id, cx);
                    })),
                )
                .into_any_element()
            }
            Row::ShowCode(None) => base
                .child(label_block(SHOW_CODE.0, SHOW_CODE.1))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme::get().muted))
                        .child("Show code"),
                )
                .into_any_element(),
            Row::ShowCode(Some(code)) => {
                let (first, second) = code.digits.split_at(code.digits.len() / 2);
                base.bg(rgba(theme::get().selected))
                    .border_color(rgba(theme::get().selected_border))
                    .child(label_block(
                        "Type this on the other computer",
                        "There: Settings > My Computers > Type a code. The two find each other \
                         by themselves.",
                    ))
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(theme::get().accent))
                            .child(format!("{first} {second}")),
                    )
                    .into_any_element()
            }
            Row::TypeCode => base
                .child(label_block(TYPE_CODE.0, TYPE_CODE.1))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme::get().muted))
                        .child("Type"),
                )
                .into_any_element(),
            Row::NotFrom(apps) => base
                .child(label_block(
                    NOT_FROM.0,
                    if apps.is_empty() {
                        NOT_FROM.1.to_string()
                    } else {
                        apps.clone()
                    },
                ))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme::get().muted))
                        .child("Change"),
                )
                .into_any_element(),
            Row::ClearClipboard => base
                .child(label_block(CLEAR_CLIPBOARD.0, CLEAR_CLIPBOARD.1))
                .child(div().text_color(rgb(theme::get().muted)).child("Clear"))
                .into_any_element(),
            Row::RemoveFfmpeg => base
                .child(label_block(REMOVE_FFMPEG.0, REMOVE_FFMPEG.1))
                .child(div().text_color(rgb(theme::get().muted)).child("Remove"))
                .into_any_element(),
        }
    }

    fn ai_access(
        &self,
        provider: Provider,
        ready: Option<&Ready>,
    ) -> (String, String, &'static str) {
        let title = provider.title();
        match (provider.access(), ready) {
            (_, None) => (title.to_string(), "Looking…".to_string(), ""),
            (Access::SignIn, Some(Ready::Yes(who))) => (
                "Using ChatGPT plan".into(),
                who.clone().unwrap_or_default(),
                "",
            ),
            (Access::SignIn | Access::Program(_), Some(Ready::No)) if self.signing_in.is_some() => {
                (
                    "Continue in the browser".into(),
                    "Sign in there and allow Lamhix. Then come back.".into(),
                    "Cancel",
                )
            }
            (Access::SignIn, _) => (
                "Continue with ChatGPT".into(),
                "Opens your browser to sign in. Plus and Pro plans, with no key.".into(),
                "Sign in ↗",
            ),
            (Access::Key(_), Some(Ready::Yes(_))) => (
                format!("{title} key"),
                "Kept with your system's passwords, never in settings.toml.".into(),
                "Change",
            ),
            (Access::Key(_), _) => (
                format!("Add your {title} key"),
                if provider == Provider::Claude {
                    "From the Claude Console. Max, Ultra and Team plans come with \
                     monthly credits for it."
                        .into()
                } else {
                    "You make it on their site; what you use is billed there.".into()
                },
                "Add",
            ),
            (Access::Program(_), Some(Ready::Yes(who))) => (
                format!("{title} is ready"),
                match (provider, who) {
                    (_, Some(who)) => who.clone(),
                    (Provider::ClaudeCode, None) => {
                        "Answers with the account you are signed in to there.".into()
                    }
                    _ => "Nothing you ask leaves this computer.".into(),
                },
                "",
            ),
            (Access::Program(_), Some(Ready::Installing)) => (
                format!("Installing {title}…"),
                "This can take a few minutes, also with Lamhix hidden.".into(),
                "",
            ),
            (Access::Program(_), Some(Ready::No)) => (
                "Sign in to Claude".into(),
                "Opens your browser. Lamhix never sees your password.".into(),
                "Sign in ↗",
            ),
            (Access::Program(_), _) if provider == Provider::ClaudeCode => (
                format!("Install {title}"),
                "Gets Claude's own program from claude.ai, about 330 MB. It answers \
                 with your Claude plan."
                    .into(),
                "Install",
            ),
            (Access::Program(_), _) => (
                "Ollama isn't running".into(),
                "Lamhix uses it once it is here.".into(),
                "Look again",
            ),
        }
    }

    fn keys_and_name(
        &self,
        ix: usize,
        shortcut: &Shortcut,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = theme::get();
        if self.recording_for(Some(&shortcut.id)) {
            let first = self.recording.as_ref().and_then(|r| r.first.as_deref());
            return vec![press_the_keys(first).into_any_element()];
        }
        let button = |id: &'static str| {
            div()
                .id((id, ix))
                .flex_none()
                .px_2()
                .py_0p5()
                .rounded(px(6.))
                .text_xs()
                .text_color(rgb(t.faint))
                .hover(|b| b.bg(rgba(t.hover)).text_color(rgb(t.text)))
        };
        let named = button("short-name")
            .map(|b| match &shortcut.name {
                Some(name) => b
                    .bg(rgba(t.keycap))
                    .text_color(rgb(t.accent))
                    .child(name.clone()),
                None => b.child("+ short name"),
            })
            .on_click(cx.listener({
                let (id, title) = (shortcut.id.clone(), shortcut.title.clone());
                let name = shortcut.name.clone().unwrap_or_default();
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    let what = LineFor::ShortName(id.clone(), title.clone());
                    this.open_line(what, &name, window, cx);
                }
            }));
        let keys = button("keys")
            .map(|b| match &shortcut.hotkey {
                Some(keys) => b.px_0().child(hotkey_caps(keys)),
                None => b.child("+ hotkey"),
            })
            .on_click(cx.listener({
                let id = shortcut.id.clone();
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.record(Some(id.clone()), None, cx);
                }
            }));
        let one_step = shortcut.hotkey.clone().filter(|keys| {
            !keys.contains(crate::hotkey::THEN) && !crate::hotkey::failed(&shortcut.id, cx)
        });
        let second = one_step.map(|keys| {
            let id = shortcut.id.clone();
            let button = second_key_button(ix).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.record(Some(id.clone()), Some(keys.clone()), cx);
            }));
            button.into_any_element()
        });
        let mut parts = vec![named.into_any_element()];
        parts.extend(second);
        parts.push(keys.into_any_element());
        parts
    }

    fn render_shortcut(
        &self,
        ix: usize,
        base: gpui::Stateful<gpui::Div>,
        shortcut: &Shortcut,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = theme::get();
        let armed = self.armed.as_deref() == Some(shortcut.id.as_str());
        let failed = shortcut.hotkey.is_some()
            && self.recording.is_none()
            && crate::hotkey::failed(&shortcut.id, cx);
        let drawing = match &shortcut.place {
            Some(Glyph::Svg(svg)) => crate::drawing::draw(svg, 24., self.scale, cx),
            _ => None,
        };
        let problem = match (armed, failed) {
            (true, _) => Some("Press Delete again to remove it"),
            _ if shortcut.gone => Some("No longer there"),
            (_, true) => Some("Another app uses this hotkey"),
            _ => None,
        };
        let first = self.recording.as_ref().and_then(|r| r.first.as_deref());
        let help = match (self.recording_for(Some(&shortcut.id)), first) {
            (true, Some(_)) => Some(SECOND_STEP_HELP),
            (true, None) => Some("If nothing happens, another app already uses it. Esc cancels."),
            _ => None,
        };
        let set = shortcut.hotkey.is_some() || shortcut.name.is_some();
        let id = shortcut.id.clone();
        base.when(problem.is_some(), |row| {
            row.bg(rgba(t.warn_soft)).border_color(rgba(t.warn_border))
        })
        .children(drawing.map(|drawing| img(drawing).size(px(24.)).flex_none()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(div().truncate().child(shortcut.title.clone()))
                .children(help.map(|help| div().text_xs().text_color(rgb(t.muted)).child(help))),
        )
        .children(problem.map(|problem| {
            div()
                .flex_none()
                .text_xs()
                .text_color(rgb(t.warn))
                .child(problem)
        }))
        .children(self.keys_and_name(ix, shortcut, cx))
        .when(set, |row| {
            row.child(
                remove_button(ix).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.remove_entry(&id, cx);
                })),
            )
        })
        .into_any_element()
    }

    fn render_editor(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let editor = self.editor.as_ref()?;
        let snippets = editor.table == "snippets";
        let ai = editor.table == "ai_commands";
        let place = editor.table == "places";
        let title = match (&editor.old, snippets) {
            (None, _) if place => "New place",
            (Some(_), _) if place => "Change place",
            (None, _) if ai => "New AI command",
            (Some(_), _) if ai => "Change AI command",
            (None, true) => "New snippet",
            (None, false) => "New quicklink",
            (Some(_), true) => "Change snippet",
            (Some(_), false) => "Change quicklink",
        };
        let text_label = match editor.table {
            "snippets" => "Text",
            "ai_commands" => "What to do",
            "places" => "Left, top, width, height",
            _ => "Opens",
        };
        let hint = if ai {
            "What to do with the text you select. The answer takes its place; begin with show: \
             to only read it. {language} is the one you translate into."
        } else if place {
            "Drag over the squares, or write it in percent of the screen. Type its name in \
             Lamhix to put a window there."
        } else if snippets && !crate::expander::works() {
            "Type its name in Lamhix and Enter pastes it. \\n is a new line; {date}, {time} and {clipboard} are filled in."
        } else if snippets {
            "Type its name in Lamhix and Enter pastes it, or type ; and the name in any app. \\n is a new line; {date}, {time} and {clipboard} are filled in."
        } else {
            "Type its name in Lamhix and Enter opens a web address, a file or a folder."
        };
        Some(
            div()
                .mx_5()
                .mb_2()
                .p_3()
                .flex()
                .flex_col()
                .gap_2p5()
                .rounded(px(12.))
                .border_1()
                .border_color(rgba(theme::get().selected_border))
                .bg(rgba(theme::get().footer))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .children(editor.grid.as_ref().map(|(grid, _)| grid.clone()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap_2p5()
                                .child(input_field("Name", &editor.name))
                                .child(input_field(text_label, &editor.text)),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::get().muted))
                        .child(hint),
                )
                .children(editor.error.clone().map(|error| {
                    div()
                        .text_xs()
                        .text_color(rgb(theme::get().warn))
                        .child(error)
                }))
                .child(self.render_buttons("Save", cx))
                .into_any_element(),
        )
    }

    fn render_buttons(&self, save: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .justify_end()
            .gap_2()
            .child(
                div()
                    .id("editor-cancel")
                    .px_3()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .text_color(rgb(theme::get().muted))
                    .hover(|b| b.bg(rgba(theme::get().hover)))
                    .on_click(cx.listener(|this, _, window, cx| this.back(&Back, window, cx)))
                    .child("Cancel")
                    .child(keycap("Esc")),
            )
            .child(
                div()
                    .id("editor-save")
                    .px_3()
                    .h(px(28.))
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .rounded(px(7.))
                    .cursor_pointer()
                    .bg(rgba(theme::get().selected))
                    .border_1()
                    .border_color(rgba(theme::get().selected_border))
                    .text_color(rgb(theme::get().accent))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.activate(&Activate, window, cx)),
                    )
                    .child(save)
                    .child(keycap("enter")),
            )
    }

    fn render_line(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let line = self.line.as_ref()?;
        let short_name;
        let (title, label, hint, save) = match &line.what {
            LineFor::ShortName(_, title) => {
                short_name = format!("Short name for {title}");
                (
                    short_name.as_str(),
                    "Short name",
                    "Type it in Lamhix and Enter does it. Empty removes it.",
                    "Save",
                )
            }
            LineFor::Code => (
                "Type a code",
                "Six digits",
                if line.busy.is_some() {
                    "Looking for the computer that shows this code. If your system asks whether \
                     Lamhix may use the network, allow it."
                } else {
                    "Only the six digits the other computer shows. Both must be on the same \
                     network."
                },
                if line.busy.is_some() {
                    "Looking…"
                } else {
                    "Connect"
                },
            ),
            LineFor::NotFrom => (
                "Never from these apps",
                "Apps",
                "Their names with commas between them. What you copy in them is not sent to \
                 your other computers.",
                "Save",
            ),
            LineFor::AiKey(provider) => (
                "Add a key",
                provider.title(),
                "It is tried first, then kept with your system's passwords.",
                if line.busy.is_some() {
                    "Trying…"
                } else {
                    "Save"
                },
            ),
        };
        let page = match line.what {
            LineFor::AiKey(provider) => match provider.access() {
                Access::Key(page) => Some(page),
                _ => None,
            },
            _ => None,
        };
        Some(
            div()
                .mx_2()
                .mb_2()
                .p_3()
                .flex()
                .flex_col()
                .gap_2p5()
                .rounded(px(12.))
                .border_1()
                .border_color(rgba(theme::get().selected_border))
                .bg(rgba(theme::get().footer))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                )
                .child(input_field(label, &line.input))
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(theme::get().muted))
                        .child(hint),
                )
                .children(page.map(|page| {
                    div()
                        .id("key-page")
                        .text_xs()
                        .text_color(rgb(theme::get().accent))
                        .cursor_pointer()
                        .on_click(move |_, _, _| {
                            if let Err(err) = lamhix_core::open_target(page) {
                                log::error!("could not open {page}: {err:#}");
                            }
                        })
                        .child(link_text(
                            format!("Make one at {} ↗", page.trim_start_matches("https://")),
                            theme::get().accent,
                        ))
                }))
                .children(line.error.clone().map(|error| {
                    div()
                        .text_xs()
                        .text_color(rgb(theme::get().warn))
                        .child(error)
                }))
                .child(self.render_buttons(save, cx))
                .into_any_element(),
        )
    }

    fn render_picker(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let picker = self.picker.as_ref()?;
        let current = self
            .doc
            .as_ref()
            .ok()
            .and_then(|doc| {
                if let Some(name) = &picker.entry {
                    let choice = Choice {
                        effort: None,
                        ..self.command_ai(name)?
                    };
                    return Some(choice.to_text());
                }
                prefs::FIELDS
                    .iter()
                    .find(|f| f.key == picker.key)
                    .map(|f| prefs::current(doc, f))
                    .or_else(|| prefs::get_str(doc, picker.key))
            })
            .unwrap_or_default();
        let on = match &self.doc {
            Ok(doc) if is_held(picker.key) => {
                let keys = prefs::get_held(doc, picker.key).into_iter();
                keys.map(String::from).collect()
            }
            Ok(doc) if picker.several => prefs::get_list(doc, picker.key),
            _ => Vec::new(),
        };
        let all = match is_held(picker.key) {
            true => on.is_empty(),
            false => picker.options.iter().skip(1).all(|(v, _)| on.contains(v)),
        };
        let rows = picker
            .options
            .iter()
            .enumerate()
            .map(|(ix, (value, label))| {
                let chosen = match picker.several {
                    true if value.is_empty() => all,
                    true => on.contains(value),
                    false => value.eq_ignore_ascii_case(&current),
                };
                div()
                    .id(("option", ix))
                    .h(px(32.))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgba(theme::get().hover)))
                    .when(ix == picker.selected, |row| {
                        row.bg(rgba(theme::get().selected))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(picker) = &mut this.picker {
                            picker.selected = ix;
                        }
                        this.activate(&Activate, window, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .min_w_0()
                            .when(picker.several, |row| row.child(check_box(chosen)))
                            .child(div().truncate().child(label.clone())),
                    )
                    .when(chosen && !picker.several, |row| {
                        row.child(div().text_color(rgb(theme::get().accent)).child("✓"))
                    })
            });
        Some(
            div()
                .id("picker-scrim")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(rgba(theme::get().scrim))
                .occlude()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.picker = None;
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .id("picker")
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .w(px(320.))
                        .max_h(px(if picker.several { 372. } else { 300. }))
                        .p_1()
                        .flex()
                        .flex_col()
                        .rounded(px(12.))
                        .border_1()
                        .border_color(rgba(theme::get().border))
                        .bg(rgb(theme::get().panel_solid))
                        .shadow_lg()
                        .child(
                            div()
                                .px_3()
                                .py_1p5()
                                .text_xs()
                                .text_color(rgb(theme::get().muted))
                                .child(picker.label),
                        )
                        .child(
                            div()
                                .id("picker-options")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .track_scroll(&picker.scroll)
                                .children(rows),
                        ),
                )
                .into_any_element(),
        )
    }
}

impl SettingsView {
    fn render_search(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        let focused = self.search.focus_handle(cx).is_focused(window);
        let empty = self.search.read(cx).text().is_empty();
        div()
            .id("search-settings")
            .w(px(280.))
            .h(px(32.))
            .flex_none()
            .px_2p5()
            .flex()
            .items_center()
            .gap_2()
            .rounded(px(8.))
            .border_1()
            .border_color(match focused {
                true => rgb(t.accent),
                false => rgba(t.border),
            })
            .bg(rgba(t.keycap))
            .on_click(cx.listener(|this, _, window, cx| this.search(&Search, window, cx)))
            .child(div().flex_1().min_w_0().child(self.search.clone()))
            .when(empty && !focused, |field| field.child(keycap(SEARCH_KEY)))
    }

    fn render_found(&self, ix: usize, found: &Found, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::get();
        div()
            .id(("found", ix))
            .w_full()
            .min_h(px(54.))
            .px_3()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(10.))
            .border_1()
            .border_color(gpui::transparent_black())
            .cursor_pointer()
            .hover(|row| row.bg(rgba(theme::get().hover)))
            .when(ix == self.found, |row| {
                row.bg(rgba(t.selected))
                    .border_color(rgba(t.selected_border))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.open_found(ix, window, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(div().truncate().child(found.texts.title.clone()))
                    .when(!found.texts.help.is_empty(), |texts| {
                        texts.child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(t.muted))
                                .child(found.texts.help.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(t.faint))
                    .child(found.section.title()),
            )
            .into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.scale = window.scale_factor();
        let searching = self.is_searching(cx);
        let found = match searching {
            true => self.find(cx),
            false => Vec::new(),
        };
        self.found = self.found.min(found.len().saturating_sub(1));
        let rows = match searching {
            true => Vec::new(),
            false => self.rows(cx),
        };
        if !searching && self.selected >= rows.len() {
            self.selected = rows.len().saturating_sub(1);
        }
        let header = div()
            .h(px(60.))
            .px_3()
            .flex()
            .items_center()
            .gap_2()
            .child(
                back_arrow("settings-back")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Close(None)))),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Settings"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(theme::get().faint))
                    .child("Changes save on their own"),
            )
            .child(self.render_search(window, cx));

        let computers = crate::devices::paired(cx).len();
        let count = |section: Section| -> Option<usize> {
            if section == Section::Computers {
                return Some(computers);
            }
            let table = match section {
                Section::Snippets | Section::Aliases => section.table()?,
                _ => return None,
            };
            self.doc
                .as_ref()
                .ok()
                .map(|doc| prefs::entries(doc, table).len())
        };
        let chosen = self.section;
        let section_row = |section: Section, cx: &mut Context<Self>| {
            let current = section == chosen && !searching;
            div()
                .id(("section", section as usize))
                .h(px(32.))
                .px_3()
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(rgb(match current {
                    true => theme::get().text,
                    false => theme::get().muted,
                }))
                .hover(|row| row.bg(rgba(theme::get().hover)))
                .when(current, |row| {
                    row.bg(rgba(theme::get().selected))
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_section(section, cx);
                    window.focus(&this.focus, cx);
                }))
                .child(section.title())
                .children(count(section).filter(|n| *n > 0).map(|n| {
                    div()
                        .text_xs()
                        .text_color(rgb(theme::get().faint))
                        .child(n.to_string())
                }))
                .into_any_element()
        };
        let sidebar =
            div()
                .w(px(SIDEBAR_WIDTH))
                .flex_none()
                .p_3()
                .flex()
                .flex_col()
                .gap_0p5()
                .border_r_1()
                .border_color(rgba(theme::get().divider))
                .children(Section::GROUPS.iter().enumerate().flat_map(
                    |(at, (title, sections))| {
                        let title = div()
                            .px_3()
                            .pb_1()
                            .when(at > 0, |title| title.pt_4())
                            .text_xs()
                            .text_color(rgb(theme::get().faint))
                            .child(*title)
                            .into_any_element();
                        let sections = sections.iter().map(|section| section_row(*section, cx));
                        std::iter::once(title).chain(sections).collect::<Vec<_>>()
                    },
                ));

        let problem = self.doc.as_ref().err().map(|err| {
            div()
                .mx_5()
                .mb_2()
                .p_3()
                .rounded(px(10.))
                .border_1()
                .border_color(rgba(theme::get().warn_border))
                .bg(rgba(theme::get().warn_soft))
                .text_xs()
                .text_color(rgb(theme::get().warn))
                .child(format!(
                    "settings.toml has a mistake, so it can only be changed by hand for now: {err}"
                ))
        });
        let notice = self.notice.clone().map(|notice| {
            div()
                .mx_6()
                .mb_2()
                .text_xs()
                .text_color(rgb(theme::get().warn))
                .child(notice)
        });
        let (title, help) = match (searching, found.len()) {
            (false, _) => (self.section.title(), self.section.help()),
            (true, 0) => (
                "Nothing found",
                "No setting has all of these words. Try fewer, or another one.",
            ),
            (true, _) => (
                "Found",
                "Enter goes to the setting, where you can change it.",
            ),
        };
        let content = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .pt_4()
            .child(
                div()
                    .px_6()
                    .pb_4()
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(theme::get().muted))
                            .child(help),
                    ),
            )
            .children(problem)
            .children(notice)
            .children(self.render_editor(cx))
            .children(self.render_line(cx))
            .child(
                div()
                    .id(match searching {
                        true => "settings-found",
                        false => "settings-rows",
                    })
                    .flex_1()
                    .min_h_0()
                    .px_5()
                    .pb_4()
                    .overflow_y_scroll()
                    .track_scroll(match searching {
                        true => &self.found_scroll,
                        false => &self.scroll,
                    })
                    .children(
                        found
                            .iter()
                            .enumerate()
                            .map(|(ix, found)| self.render_found(ix, found, cx))
                            .collect::<Vec<_>>(),
                    )
                    .children((0..rows.len()).map(|ix| self.render_row(ix, &rows, window, cx))),
            );

        let hint = |label: &'static str, key: &'static str| {
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .child(label)
                .child(keycap(key))
        };
        let footer = div()
            .h(px(40.))
            .px_3()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(rgba(theme::get().divider))
            .bg(rgba(theme::get().footer))
            .text_xs()
            .text_color(rgb(theme::get().muted))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(rgb(theme::get().text)).child("Lamhix"))
                    .child(env!("CARGO_PKG_VERSION")),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .map(|hints| match searching {
                        true if found.is_empty() => hints,
                        true => hints.child(hint("Go to it", "enter")),
                        false => hints
                            .child(hint("Change", "enter"))
                            .child(hint("Section", "Tab"))
                            .child(hint("Search", SEARCH_KEY)),
                    })
                    .child(hint("Back", "Esc")),
            );

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::up))
            .on_action(cx.listener(Self::down))
            .on_action(cx.listener(Self::activate))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::next_section))
            .on_action(cx.listener(Self::prev_section))
            .on_action(cx.listener(Self::remove))
            .on_action(cx.listener(Self::undo_here))
            .on_action(cx.listener(Self::search))
            .on_key_down(cx.listener(Self::type_to_search))
            .size_full()
            .flex()
            .flex_col()
            .child(header)
            .child(div().h(px(1.)).bg(rgba(theme::get().divider)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(sidebar)
                    .child(content)
                    .children(self.render_picker(cx)),
            )
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_round_trip() {
        let text = "Best regards,\nSam";
        assert_eq!(to_one_line(text), "Best regards,\\nSam");
        assert_eq!(from_one_line(&to_one_line(text)), text);
    }
}
