//! The launcher window: a search field over a ranked list of results.
//!
//! The window is created once and then hidden and shown (where [`native::CAN_HIDE`]),
//! so the hotkey only has to flip visibility and paint one frame.

mod chat;
mod chat_picks;
mod chat_select;
mod chat_view;
mod clips;
mod convert_view;
mod moving;
mod panel;
mod perform;
mod plugin;
mod rows;
mod view;

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Bounds, Context, DisplayId, Entity, FocusHandle, Focusable, Global,
    ImageSource, KeyBinding, Pixels, PlatformDisplay, ScrollHandle, ScrollStrategy, SharedString,
    Subscription, Task, UniformListScrollHandle, Window, WindowBackgroundAppearance, WindowBounds,
    WindowHandle, WindowKind, WindowOptions, actions, point, px, size,
};
use lamhix_core::placement::{Area, LauncherTop, Placement};
use lamhix_core::transfer::Bundle;
use lamhix_core::workspaces::{self, Spot};
use lamhix_core::{AppEntry, Item, Searcher, clipboard, now_secs, results, shortcuts};

use crate::catalog::{self, Catalog};
use crate::chat::Chat;
use crate::convert::Conversion;
use crate::grid_view::{Event as GridEvent, GridView};
use crate::native;
use crate::settings_view::{Close as SettingsClose, SettingsView};
use crate::text_input::{InputEdited, TextInput, primary};
use crate::theme;
use crate::welcome_view::{self, Event as WelcomeEvent, Page, WelcomeView};

use panel::{ActionPanel, PanelMode, input_colours};
pub(crate) use perform::{keys_released, paste_soon, run_hotkey};
pub(crate) use view::{back_arrow, keycap, link_text, mark};

actions!(
    launcher,
    [
        SelectNext,
        UndoHere,
        SelectPrev,
        NextList,
        PrevList,
        Confirm,
        Dismiss,
        Quit,
        Rescan,
        ChooseFiles,
        ToggleActions,
        NewChat,
        FindChat,
        ChatScreen,
        OpenSettings,
        Quick1,
        Quick2,
        Quick3,
        Quick4,
        Quick5,
        Quick6,
        Quick7,
        Quick8,
        Quick9
    ]
);

const CONTEXT: &str = "Launcher";
/// Beside [`CONTEXT`] while a conversation is open.
const CHAT_CONTEXT: &str = "Chat";
const WIDTH: f32 = 720.;
const HEIGHT: f32 = 468.;
/// Between it and the edges of the screen.
const MARGIN: f32 = 8.;
const ROW_HEIGHT: f32 = 48.;
const ICON_SIZE: f32 = 30.;
/// How far below its place the window starts when it opens, rising into place.
const RISE: f32 = 22.;
const RISE_STEPS: u32 = 8;
/// How long the launcher stays hidden before its memory is handed back.
pub(crate) const TRIM_AFTER: Duration = Duration::from_secs(30);
const OPEN_ANIMATION: Duration = Duration::from_millis(110);

#[cfg(target_os = "macos")]
const QUICK_PREFIX: &str = "⌥";
#[cfg(not(target_os = "macos"))]
const QUICK_PREFIX: &str = "Alt ";
#[cfg(target_os = "macos")]
const ACTIONS_KEY: &str = "⌘K";
#[cfg(target_os = "macos")]
const SCREEN_KEY: &str = "⌘S";
#[cfg(not(target_os = "macos"))]
const ACTIONS_KEY: &str = "Ctrl K";
#[cfg(not(target_os = "macos"))]
const SCREEN_KEY: &str = "Ctrl S";

#[cfg(target_os = "macos")]
const UNDO_KEYS: &str = "⌘Z";
#[cfg(not(target_os = "macos"))]
const UNDO_KEYS: &str = "Ctrl Z";

const PLACEHOLDER: &str = "Search apps, files, commands…";

/// Rows of the clipboard history have ids that start with this.
const CLIP_ID: &str = "clip:";

macro_rules! quick_bindings {
    ($($action:ident => $key:literal),* $(,)?) => {
        [$(KeyBinding::new(concat!("alt-", $key), $action, Some(CONTEXT))),*]
    };
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("ctrl-n", SelectNext, Some(CONTEXT)),
        KeyBinding::new("tab", NextList, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("ctrl-p", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("shift-tab", PrevList, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm, Some(CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
        KeyBinding::new(primary!("r"), Rescan, Some(CONTEXT)),
        KeyBinding::new(primary!("o"), ChooseFiles, Some(CONTEXT)),
        KeyBinding::new(primary!("k"), ToggleActions, Some(CONTEXT)),
        KeyBinding::new(primary!(","), OpenSettings, Some(CONTEXT)),
        KeyBinding::new(crate::text_input::UNDO_KEY, UndoHere, Some(CONTEXT)),
        KeyBinding::new(primary!("q"), Quit, None),
        // After Ctrl+N for the next row, which it takes the place of.
        KeyBinding::new(primary!("n"), NewChat, Some(CHAT_CONTEXT)),
        KeyBinding::new(primary!("c"), crate::text_input::Copy, Some(CHAT_CONTEXT)),
        KeyBinding::new(primary!("f"), FindChat, Some(CHAT_CONTEXT)),
        KeyBinding::new(primary!("s"), ChatScreen, Some(CHAT_CONTEXT)),
    ]);
    cx.bind_keys(quick_bindings!(
        Quick1 => "1", Quick2 => "2", Quick3 => "3", Quick4 => "4", Quick5 => "5",
        Quick6 => "6", Quick7 => "7", Quick8 => "8", Quick9 => "9",
    ));
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// The launcher window, once created.
#[derive(Default)]
struct LauncherWindow {
    handle: Option<WindowHandle<Launcher>>,
    opening: bool,
    /// Text for a window that is still being created (`lamhix search` on a cold start).
    pending_query: Option<String>,
    /// A conversation for it.
    pending_chat: Option<Entity<Chat>>,
    pending_text: Option<String>,
    /// What to do in it once it is there.
    waiting: Vec<Waiting>,
}
impl Global for LauncherWindow {}

type Waiting = Box<dyn FnOnce(&mut Launcher, &mut Window, &mut Context<Launcher>)>;

/// Show the launcher, or hide it if it is showing. `requested_at` is when the user asked
/// (the hotkey press); the time from it to the first painted frame is logged and shown.
pub fn toggle(requested_at: Instant, cx: &mut App) {
    let state = cx.default_global::<LauncherWindow>();
    if state.opening {
        return;
    }
    if let Some(handle) = state.handle {
        let alive = handle
            .update(cx, |launcher, window, cx| {
                if launcher.visible {
                    launcher.hide(window, cx);
                } else {
                    launcher.show(requested_at, window, cx);
                }
            })
            .is_ok();
        if alive {
            return;
        }
        cx.default_global::<LauncherWindow>().handle = None;
    }
    open(requested_at, true, cx);
}

/// Show the launcher (no-op if it is showing).
pub fn show(requested_at: Instant, cx: &mut App) {
    let state = cx.default_global::<LauncherWindow>();
    if state.opening {
        return;
    }
    if let Some(handle) = state.handle
        && handle
            .update(cx, |launcher, window, cx| {
                if !launcher.visible {
                    launcher.show(requested_at, window, cx);
                }
            })
            .is_ok()
    {
        return;
    }
    // Its window was closed, which is how it hides on Linux: nothing may be sent there.
    cx.default_global::<LauncherWindow>().handle = None;
    open(requested_at, true, cx);
}

/// Show the launcher with `text` typed into it.
pub fn search(text: String, requested_at: Instant, cx: &mut App) {
    show(requested_at, cx);
    if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.uncover_search(window, cx);
                launcher
                    .input
                    .update(cx, |input, cx| input.set_text(&text, cx));
            })
            .ok();
    } else {
        // Still being created: type it once the window exists.
        cx.default_global::<LauncherWindow>().pending_query = Some(text);
    }
}

/// Show the launcher with this conversation in it.
pub fn show_chat(chat: Entity<Chat>, cx: &mut App) {
    show(Instant::now(), cx);
    if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.uncover_search(window, cx);
                launcher.open_chat(chat, cx);
            })
            .ok();
    } else {
        cx.default_global::<LauncherWindow>().pending_chat = Some(chat);
    }
}

/// A conversation left for a moment, to pick something for it elsewhere.
pub struct LeftChat {
    chat: Entity<Chat>,
    /// What was typed, and is not asked yet.
    typed: String,
}

impl LeftChat {
    /// Show it again as it was, with these files beside what is asked next.
    pub fn back(self, files: Vec<std::path::PathBuf>, cx: &mut App) {
        show_chat(self.chat, cx);
        with_launcher(cx, move |launcher, _, cx| {
            let input = &launcher.input;
            input.update(cx, |input, cx| input.set_text(&self.typed, cx));
            if !files.is_empty() {
                launcher.attach(files, cx);
            }
        });
    }
}

/// Show the launcher with the AI commands for `text`, which is selected in the app in front.
pub fn show_for_text(text: String, cx: &mut App) {
    show(Instant::now(), cx);
    if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.uncover_search(window, cx);
                launcher.open_text(text, cx);
            })
            .ok();
    } else {
        cx.default_global::<LauncherWindow>().pending_text = Some(text);
    }
}

/// Everything results come from now. `windows` and `processes` only where a mode lists them.
fn sources<'a>(
    catalog: &'a Catalog,
    windows: &'a [lamhix_core::open_windows::OpenWindow],
    processes: Option<&'a lamhix_core::processes::Snapshot>,
    cx: &'a App,
) -> results::Sources<'a> {
    let settings = crate::config::get(cx);
    results::Sources {
        search_engine: &settings.search_engine,
        translate_to: &settings.translate_to,
        clips: crate::clipboard_watch::clips(cx),
        paired: crate::devices::any_paired(cx),
        windows,
        processes,
        aliases: &settings.aliases,
        names: &settings.short_names,
        hotkeys: &settings.hotkeys,
        snippets: &settings.snippets,
        rates: crate::rates::get(cx),
        timers: crate::timers::running(cx),
        tasks: crate::tasks::list(cx),
        changes: crate::undo::list(cx),
        files: crate::file_index::get(cx),
        bookmarks: crate::bookmarks::get(cx),
        projects: crate::projects::get(cx),
        places: &settings.places,
        workspaces: &settings.workspaces,
        scripts: crate::script_runner::list(cx),
        plugins: crate::plugin_host::list(cx),
        ai: settings.ai_provider(),
        ai_commands: &settings.ai_commands,
        ..results::Sources::new(&catalog.apps, &catalog.frecency, now_secs())
    }
}

/// The result with this id, for its hotkey and the settings screen.
pub fn find_item(id: &str, cx: &App) -> Option<Item> {
    let catalog = catalog::get(cx);
    shortcuts::find(id, &sources(catalog.read(cx), &[], None, cx))
}

/// The results for a name.
pub fn find_items(name: &str, cx: &App) -> Vec<Item> {
    let catalog = catalog::get(cx);
    let sources = sources(catalog.read(cx), &[], None, cx);
    results::build(&mut Searcher::default(), name, &sources)
}

/// What the result with this id is called, or the id once it is gone.
pub fn item_title(id: &str, cx: &App) -> String {
    find_item(id, cx).map_or_else(|| id.to_string(), |item| item.title)
}

/// What is typed in the launcher.
fn typed(cx: &mut App) -> Option<String> {
    let handle = cx.default_global::<LauncherWindow>().handle?;
    let launcher = handle.read(cx).ok()?;
    Some(launcher.input.read(cx).text().to_owned())
}

/// The conversation that is open in the launcher.
fn left_chat(cx: &mut App) -> Option<LeftChat> {
    let handle = cx.default_global::<LauncherWindow>().handle?;
    handle.read(cx).ok()?.left_chat(cx)
}

/// Do something in the launcher once what is under way (its search changing) is done.
/// Where the window is still being created, as on Linux after every hide, it waits for that.
fn with_launcher(
    cx: &mut App,
    f: impl FnOnce(&mut Launcher, &mut Window, &mut Context<Launcher>) + 'static,
) {
    cx.defer(move |cx| {
        let state = cx.default_global::<LauncherWindow>();
        if let Some(handle) = state.handle {
            handle.update(cx, f).ok();
        } else if state.opening {
            state.waiting.push(Box::new(f));
        }
    });
}

/// Show the launcher on its settings screen (from the tray menu, which is Windows-only).
#[cfg(target_os = "windows")]
pub fn show_settings(cx: &mut App) {
    show(Instant::now(), cx);
    if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
        handle
            .update(cx, |launcher, window, cx| {
                launcher.open_settings(None, window, cx)
            })
            .ok();
    }
}

/// Open a part of the settings in the launcher, if it is still on the screen.
pub fn settings_at(part: &'static str, cx: &mut App) {
    with_launcher(cx, move |launcher, window, cx| {
        if launcher.visible {
            launcher.open_settings(Some(part), window, cx);
        }
    });
}

/// Whether the launcher window is on screen.
pub fn is_visible(cx: &App) -> bool {
    cx.try_global::<LauncherWindow>()
        .and_then(|state| state.handle)
        .and_then(|handle| handle.read(cx).ok())
        .is_some_and(|launcher| launcher.visible)
}

/// Hide the launcher if it is showing.
pub fn hide(cx: &mut App) {
    if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
        handle
            .update(cx, |launcher, window, cx| {
                if launcher.visible {
                    launcher.hide(window, cx);
                }
            })
            .ok();
    }
}

/// For `lamhix bench`: how long the last show took to paint, cleared once read.
pub fn take_last_open(cx: &mut App) -> Option<Duration> {
    let handle = cx.default_global::<LauncherWindow>().handle?;
    handle
        .update(cx, |launcher, _, _| launcher.measured.take())
        .ok()
        .flatten()
}

/// For `lamhix bench`: how many apps were found, to wait for the scan.
pub fn app_count(cx: &mut App) -> usize {
    let Some(handle) = cx.default_global::<LauncherWindow>().handle else {
        return 0;
    };
    handle
        .update(cx, |launcher, _, cx| launcher.catalog.read(cx).apps.len())
        .unwrap_or(0)
}

/// Say where the window is, in logical pixels from the top left of the main display: the
/// screenshot scripts in scripts/test read it.
fn log_place(bounds: Bounds<Pixels>, (x, y): (f32, f32), window: &Window) {
    log::info!(
        "window at {} {} {} {} scale {}",
        x + f32::from(bounds.origin.x),
        y + f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
        window.scale_factor()
    );
}

/// Waits for a mouse button to go down outside `home`, on `display`.
#[cfg(target_os = "macos")]
async fn mac_press_outside(
    home: Bounds<Pixels>,
    display: Option<DisplayId>,
    executor: gpui::BackgroundExecutor,
) -> bool {
    const LOOK: Duration = Duration::from_millis(50);
    let mut before = native::mouse().0;
    loop {
        executor.timer(LOOK).await;
        let (presses, pointer) = native::mouse();
        if presses != std::mem::replace(&mut before, presses)
            && pointer.is_some_and(|at| !is_inside(at, home, native::display_origin(display)))
        {
            return true;
        }
    }
}

/// Whether the global point `at` is in a window with these bounds on a display that starts
/// at `origin`.
#[cfg(any(target_os = "macos", test))]
fn is_inside(at: (f64, f64), bounds: Bounds<Pixels>, origin: (f32, f32)) -> bool {
    bounds.contains(&point(
        px(at.0 as f32 - origin.0),
        px(at.1 as f32 - origin.1),
    ))
}

/// For `lamhix bench`: type `query` and time building its results.
pub fn timed_search(query: &str, cx: &mut App) -> Option<Duration> {
    let handle = cx.default_global::<LauncherWindow>().handle?;
    handle
        .update(cx, |launcher, _, cx| {
            launcher
                .input
                .update(cx, |input, cx| input.set_text(query, cx));
            let started = Instant::now();
            launcher.refresh(cx);
            started.elapsed()
        })
        .ok()
}

/// Create the window hidden, so even the first hotkey press only has to show it.
/// Does nothing where windows can't be hidden.
pub fn prewarm(cx: &mut App) {
    if native::CAN_HIDE {
        open(Instant::now(), false, cx);
    }
}

/// Where the top of the launcher can be on `display`.
fn top_on(display: &dyn PlatformDisplay) -> LauncherTop {
    let sides =
        |bounds: Bounds<Pixels>| (f32::from(bounds.origin.y), f32::from(bounds.size.height));
    let (screen, visible) = (display.bounds(), display.visible_bounds());
    LauncherTop::new(sides(screen), sides(visible), HEIGHT, MARGIN)
}

/// Where the launcher rests on `display` (the primary one when `None` or gone), and the
/// display it ended up on: centred across, and as high as `level` says (see `LauncherTop`).
/// It rises into place on show.
fn home_on(
    display: Option<DisplayId>,
    level: Option<u32>,
    cx: &App,
) -> (Bounds<Pixels>, Option<DisplayId>) {
    let display = display
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display());
    let id = display.as_ref().map(|display| display.id());
    let mut bounds = Bounds::centered(id, size(px(WIDTH), px(HEIGHT)), cx);
    if let Some(display) = display {
        bounds.origin.y = px(top_on(&*display).at(level));
    }
    (bounds, id)
}

/// Move the open launcher to this level, for the settings; where it is by itself for `None`.
pub fn preview_level(level: Option<u32>, window: &mut Window, cx: &mut App) {
    let display = window.display(cx).map(|display| display.id());
    let (bounds, display) = home_on(display, level, cx);
    window.set_bounds(bounds, display);
    log_place(bounds, native::display_origin(display), window);
    // What is outside of it has moved too.
    #[cfg(target_os = "macos")]
    with_launcher(cx, move |this, window, cx| {
        (this.home, this.display) = (bounds, display);
        this.watch_outside(window, cx);
    });
}

/// The level of its usual place on the screen it is on.
pub fn usual_level(window: &Window, cx: &App) -> u32 {
    let display = window.display(cx).or_else(|| cx.primary_display());
    display.map_or(0, |display| top_on(&*display).usual_level())
}

/// Whether the desktop lets it choose its own place: GNOME on Wayland doesn't.
pub fn can_choose_level() -> bool {
    #[cfg(all(unix, not(target_os = "macos")))]
    return !native::on_wayland() || !NO_LAYERS.load(std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    true
}

/// Set once the desktop turned out not to have the layer of [`kind`] (GNOME).
#[cfg(all(unix, not(target_os = "macos")))]
static NO_LAYERS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the desktop takes the window for. On Wayland a layer above all windows, as other
/// launchers have: an ordinary window gets a tile of the screen in sway and Hyprland.
fn kind(cx: &App) -> WindowKind {
    #[cfg(all(unix, not(target_os = "macos")))]
    if native::on_wayland() && !NO_LAYERS.load(std::sync::atomic::Ordering::Relaxed) {
        use gpui::layer_shell::{Anchor, KeyboardInteractivity, LayerShellOptions};
        // In the middle, or so far from the closer edge: bars take their room there.
        let level = crate::config::get(cx).open_at;
        let screen = cx.displays().into_iter().next();
        let place = level.zip(screen).map(|(level, screen)| {
            let height = screen.bounds().size.height;
            let top = px(top_on(&*screen).at(Some(level))) - screen.bounds().origin.y;
            let zero = px(0.);
            match level > 50 {
                true => (Anchor::TOP, (top, zero, zero, zero)),
                false => {
                    let bottom = height - top - px(HEIGHT);
                    (Anchor::BOTTOM, (zero, zero, bottom, zero))
                }
            }
        });
        let (anchor, margin) = place.unzip();
        return WindowKind::LayerShell(LayerShellOptions {
            namespace: "lamhix".into(),
            anchor: anchor.unwrap_or_default(),
            margin,
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            ..Default::default()
        });
    }
    let _ = cx;
    WindowKind::PopUp
}

/// Take in what changed while the launcher was closed: settings.toml, scripts, extensions
/// and the paired computers.
fn look_again(cx: &mut App) {
    crate::config::reload_if_changed(cx);
    crate::script_runner::reload_if_changed(cx);
    crate::plugin_host::reload_if_changed(cx);
    crate::devices::wake(cx);
    crate::sync::look(cx);
}

fn open(requested_at: Instant, show: bool, cx: &mut App) {
    if show {
        look_again(cx);
    }
    let (bounds, _) = home_on(None, crate::config::get(cx).open_at, cx);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: show,
        show,
        kind: kind(cx),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Blurred,
        app_id: Some("lamhix".into()),
        ..Default::default()
    };

    cx.default_global::<LauncherWindow>().opening = true;
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Launcher::new(requested_at, show, bounds, window, cx))
    });
    cx.spawn(async move |cx| {
        let result = opening.await;
        cx.update(|cx| {
            let state = cx.default_global::<LauncherWindow>();
            state.opening = false;
            match result {
                Ok(handle) => {
                    state.handle = Some(handle);
                    if let Some(text) = state.pending_query.take() {
                        handle
                            .update(cx, |launcher, _, cx| {
                                launcher
                                    .input
                                    .update(cx, |input, cx| input.set_text(&text, cx));
                            })
                            .ok();
                    }
                    if let Some(chat) = cx.default_global::<LauncherWindow>().pending_chat.take() {
                        handle
                            .update(cx, |launcher, _, cx| launcher.open_chat(chat, cx))
                            .ok();
                    }
                    if let Some(text) = cx.default_global::<LauncherWindow>().pending_text.take() {
                        handle
                            .update(cx, |launcher, _, cx| launcher.open_text(text, cx))
                            .ok();
                    }
                    for wait in std::mem::take(&mut cx.default_global::<LauncherWindow>().waiting) {
                        handle.update(cx, wait).ok();
                    }
                    if show {
                        cx.activate(true);
                        #[cfg(all(unix, not(target_os = "macos")))]
                        handle
                            .update(cx, |_, window, _| crate::x11_keyboard::take(window))
                            .ok();
                    }
                }
                #[cfg(all(unix, not(target_os = "macos")))]
                Err(err) if err.is::<gpui::layer_shell::LayerShellNotSupportedError>() => {
                    NO_LAYERS.store(true, std::sync::atomic::Ordering::Relaxed);
                    open(requested_at, show, cx);
                }
                Err(err) => {
                    log::error!("could not open launcher window: {err:#}");
                    // Without this, pressing the hotkey does nothing at all.
                    #[cfg(all(unix, not(target_os = "macos")))]
                    crate::native::notify(
                        "Lamhix can't draw its window".into(),
                        "Install a graphics driver: mesa-vulkan-drivers on Ubuntu, Debian and \
                         Fedora, vulkan-swrast on Arch."
                            .into(),
                    );
                }
            }
        });
    })
    .detach();
}

pub struct Launcher {
    focus_handle: FocusHandle,
    input: Entity<TextInput>,
    catalog: Entity<Catalog>,
    searcher: Searcher,
    /// Snapshot of the app list the results were built from.
    apps: Arc<Vec<AppEntry>>,
    icons: Rc<HashMap<String, ImageSource>>,
    items: Vec<Item>,
    selected: usize,
    /// Row waiting for a second Enter (restart, shut down…).
    armed: Option<usize>,
    /// The action panel (Ctrl+K / Cmd+K), when open.
    panel: Option<ActionPanel>,
    /// Open windows, listed when the query asks for them.
    windows: Vec<lamhix_core::open_windows::OpenWindow>,
    /// The windows open now, as a workspace to save, when the query asks for workspaces.
    arrangement: Vec<Spot>,
    /// The paired computer whose copies the clipboard history shows; `None`: this one.
    device: Option<String>,
    /// Running programs and ports, taken when the query asks for them.
    processes: Option<lamhix_core::processes::Snapshot>,
    scroll: UniformListScrollHandle,
    visible: bool,
    /// Set once the window has been active since it was shown, so a deactivation that
    /// happens while it is still appearing does not hide it.
    was_active: bool,
    /// Bumped on every show; keys the open animation so it replays.
    shown: u64,
    /// When that was, in seconds since the Unix epoch.
    shown_at: u64,
    /// The scheduled task that what is typed takes the place of.
    changing: Option<u64>,
    /// What was typed for the AI to make a task of, and how far it is.
    plan: Option<(String, lamhix_core::tasks::Plan)>,
    /// The AI at work on it; dropping it stops that.
    planning: Option<Task<()>>,
    /// The same for settings to change.
    adjusting: Option<(String, lamhix_core::adjust::Plan)>,
    adjustment: Option<Task<()>>,
    /// Hotkey-to-first-frame time of the latest show.
    last_open: Option<Duration>,
    /// Every open's time to its first frame, the cold start's too (for `lamhix bench`).
    measured: Option<Duration>,
    /// Trims memory a while after hiding; showing again drops it (and the trim).
    trim: Option<Task<()>>,
    /// Where the window rests; it rises into this on show.
    home: Bounds<Pixels>,
    /// The display `home` is on: the one under the pointer when the launcher last showed.
    display: Option<DisplayId>,
    rise: Option<Task<()>>,
    /// Watches for clicks outside while it is on screen.
    #[cfg(unix)]
    outside: Option<Task<()>>,
    /// The title of the script whose output the rows show, while they do.
    output: Option<SharedString>,
    /// Settings from another computer, shown and waiting for Enter.
    import: Option<Bundle>,
    script: Option<Task<()>>,
    /// The conversation with the AI shown in place of the rows.
    chat: Option<(Entity<Chat>, Subscription)>,
    /// Files that are turned into another kind, shown in place of the rows.
    conversion: Option<(Entity<Conversion>, Subscription)>,
    /// Whether its copies were put on the clipboard.
    copied_files: bool,
    /// A text selected in another app, to pick an AI command for.
    on_text: Option<String>,
    /// The answer of the open conversation that was copied last.
    copied_answer: Option<usize>,
    /// What is selected in the open conversation; drawing it says where its texts are.
    selection: RefCell<chat_select::Selection>,
    /// The list of conversations beside it.
    chats: ScrollHandle,
    /// What the list is searched for, while it is.
    chat_filter: Option<(Entity<TextInput>, Subscription)>,
    /// Why a file can't go with a question.
    attach_problem: Option<String>,
    /// Pictures of copied images, loaded as they are looked at and let go on hiding.
    pictures: Entity<gpui::RetainAllImageCache>,
    /// The previews in it, oldest first: only a few stay.
    previews: std::collections::VecDeque<PathBuf>,
    /// The extension whose keyword starts the search, while it does, and the task that
    /// reads its replies.
    plugin: Option<(crate::plugin_host::Session, Task<()>)>,
    /// The settings screen, when it is showing in place of the search.
    settings: Option<(Entity<SettingsView>, Subscription)>,
    /// The squares to choose a place for a window on, in place of the search too.
    grid: Option<(Entity<GridView>, Subscription)>,
    /// The welcome tour or "What's new", when showing in place of the search.
    intro: Option<(Entity<WelcomeView>, Subscription)>,
    /// The tour step the user left to try something; the footer offers to go back to it.
    tour_paused: Option<usize>,
    /// The text of the search field before its last change.
    before: String,
    _subscriptions: Vec<Subscription>,
}

impl Launcher {
    fn new(
        requested_at: Instant,
        show: bool,
        home: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        native::prepare(window);
        let input = cx.new(|cx| {
            let mut input = TextInput::new(PLACEHOLDER, input_colours, cx);
            // Pasted text arrives as it was copied, in a translation for one.
            input.set_line_break("\n");
            input
        });
        let catalog = catalog::get(cx);
        let subscriptions = vec![
            cx.subscribe(&input, |this, _, _: &InputEdited, cx| {
                // The next thing to say.
                if this.chat.is_some() {
                    cx.notify();
                    return;
                }
                if this.conversion.is_some() {
                    this.conversion_typed(cx);
                    return;
                }
                // Typing leaves a script's output for the search.
                this.output = None;
                this.script = None;
                this.import = None;
                if !this.write_out_name(cx) {
                    this.refresh(cx)
                }
            }),
            // The system went light or dark.
            cx.observe_window_appearance(window, |_, _, cx| {
                if theme::apply(cx) {
                    cx.refresh_windows();
                }
            }),
            cx.observe(&catalog, |this, _, cx| {
                if this.output.is_none() {
                    this.refresh(cx)
                }
            }),
            // A computer came or went, or something was copied there.
            cx.observe_global::<crate::devices::Devices>(|this, cx| {
                let devices = crate::devices::paired(cx);
                if !devices.iter().any(|d| Some(&d.id) == this.device.as_ref()) {
                    this.device = None;
                }
                let query = this.input.read(cx).text().to_owned();
                // Not under open actions: they are about a row.
                if this.visible
                    && this.output.is_none()
                    && this.panel.is_none()
                    && clipboard::is_mode(&query)
                {
                    this.refresh_in_place(cx);
                }
            }),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active && this.visible {
                    #[cfg(all(unix, not(target_os = "macos")))]
                    if crate::x11_keyboard::still_ours(window) {
                        return;
                    }
                    this.hide(window, cx);
                }
            }),
        ];
        window.focus(&input.focus_handle(cx), cx);

        let mut this = Self {
            focus_handle: cx.focus_handle(),
            input,
            catalog,
            searcher: Searcher::default(),
            apps: Arc::default(),
            icons: Rc::default(),
            items: Vec::new(),
            selected: 0,
            armed: None,
            panel: None,
            windows: Vec::new(),
            arrangement: Vec::new(),
            device: None,
            processes: None,
            scroll: UniformListScrollHandle::new(),
            visible: show,
            was_active: false,
            shown: 0,
            shown_at: 0,
            changing: None,
            plan: None,
            planning: None,
            adjusting: None,
            adjustment: None,
            last_open: None,
            measured: None,
            trim: None,
            home,
            display: None,
            rise: None,
            #[cfg(unix)]
            outside: None,
            settings: None,
            grid: None,
            intro: None,
            tour_paused: None,
            before: String::new(),
            output: None,
            import: None,
            script: None,
            chat: None,
            conversion: None,
            copied_files: false,
            on_text: None,
            copied_answer: None,
            selection: RefCell::default(),
            chats: ScrollHandle::new(),
            chat_filter: None,
            attach_problem: None,
            pictures: gpui::RetainAllImageCache::new(cx),
            previews: Default::default(),
            plugin: None,
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        if show {
            this.open_waiting_intro(window, cx);
            #[cfg(unix)]
            this.watch_outside(window, cx);
        }
        if show {
            // Cold start: logged, but not shown in the badge (it includes process startup).
            this.measure_open(requested_at, false, window, cx);
        } else {
            // Started in the background (at login): startup's memory can go too.
            this.schedule_trim(cx);
        }
        this
    }

    /// Hide once a mouse button goes down outside the window. It doesn't always lose the
    /// keyboard then: on macOS it is a panel of an app that isn't in front, and on X11 a
    /// click on the desktop, or on the window that was in front before, changes nothing for
    /// some window managers (i3).
    #[cfg(unix)]
    fn watch_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        let pressed = mac_press_outside(self.home, self.display, cx.background_executor().clone());
        #[cfg(not(target_os = "macos"))]
        let Some(pressed) = crate::x11_keyboard::press_outside(window) else {
            return;
        };
        self.outside = Some(cx.spawn_in(window, async move |this, cx| {
            if !pressed.await {
                return;
            }
            // The window clicked takes the keyboard first, or it would go to the one before.
            #[cfg(not(target_os = "macos"))]
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.visible {
                    log::info!("hidden by a click outside");
                    this.hide(window, cx);
                }
            })
            .ok();
        }));
    }

    /// Hand memory back after [`TRIM_AFTER`], unless the launcher shows before then.
    fn schedule_trim(&mut self, cx: &mut Context<Self>) {
        self.trim = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(TRIM_AFTER).await;
            native::trim_memory();
            log::debug!("memory trimmed");
        }));
    }

    fn show(&mut self, requested_at: Instant, window: &mut Window, cx: &mut Context<Self>) {
        self.trim = None;
        #[cfg(all(unix, not(target_os = "macos")))]
        crate::linux_windows::set_scale(window.scale_factor());
        look_again(cx);
        self.settings = None;
        self.grid = None;
        self.device = None;
        self.output = None;
        self.close_chat(cx);
        self.close_conversion(window, cx);
        self.leave_text(cx);
        self.input.update(cx, |input, cx| input.clear(cx));
        self.refresh(cx);
        if self.intro.is_none() {
            self.open_waiting_intro(window, cx);
        }
        self.visible = true;
        self.was_active = false;
        self.shown += 1;
        self.shown_at = now_secs();
        // On the screen you are working on: the one under the pointer.
        (self.home, self.display) = home_on(
            native::display_under_pointer(),
            crate::config::get(cx).open_at,
            cx,
        );
        self.rise(window, cx);
        native::set_visible(window, true, cx);
        #[cfg(unix)]
        self.watch_outside(window, cx);
        window.activate_window();
        match &self.intro {
            Some((intro, _)) => window.focus(&intro.focus_handle(cx), cx),
            None => window.focus(&self.input.focus_handle(cx), cx),
        }
        self.measure_open(requested_at, true, window, cx);
        cx.notify();
    }

    /// Start a few pixels low and glide up into place, easing out.
    fn rise(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (home, display) = (self.home, self.display);
        let at = move |offset: f32| Bounds {
            origin: point(home.origin.x, home.origin.y + px(offset)),
            size: home.size,
        };
        window.set_bounds(at(RISE), display);
        self.rise = Some(cx.spawn_in(window, async move |this, cx| {
            for step in 1..=RISE_STEPS {
                cx.background_executor()
                    .timer(Duration::from_millis(13))
                    .await;
                let t = step as f32 / RISE_STEPS as f32;
                let left = RISE * (1. - t).powi(3);
                if this
                    .update_in(cx, |_, window, _| window.set_bounds(at(left), display))
                    .is_err()
                {
                    return;
                }
            }
            // Once in place, so the scale is the new display's.
            let origin = native::display_origin(display);
            this.update_in(cx, |_, window, _| log_place(home, origin, window))
                .ok();
        }));
    }

    fn hide(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((settings, _)) = &self.settings {
            settings.update(cx, |settings, cx| settings.stop_recording(cx));
        }
        self.close_panel(window, cx);
        if let Some((intro, _)) = &self.intro {
            intro.update(cx, |intro, cx| intro.stop_recording(cx));
        }
        // A tour or "What's new" the user clicked away from waits for the next open.
        if let Some((intro, _)) = self.intro.take() {
            welcome_view::put_back(intro.read(cx).page(), cx);
        }
        self.visible = false;
        self.was_active = false;
        #[cfg(unix)]
        {
            self.outside = None;
        }
        self.import = None;
        self.leave_text(cx);
        self.close_conversion(window, cx);
        // An extension runs only while it is being used.
        self.plugin = None;
        self.previews.clear();
        self.pictures
            .update(cx, |pictures, cx| pictures.clear(window, cx));
        // Not at once: people often open it again within seconds.
        self.schedule_trim(cx);
        if native::CAN_HIDE {
            native::set_visible(window, false, cx);
        } else {
            #[cfg(all(unix, not(target_os = "macos")))]
            crate::x11_keyboard::give_back(window);
            window.remove_window();
        }
    }

    /// Log the time from `requested_at` to the next painted frame, and show it in the
    /// footer if `display`.
    fn measure_open(
        &mut self,
        requested_at: Instant,
        display: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let this = cx.entity().downgrade();
        window.on_next_frame(move |window, cx| {
            let elapsed = requested_at.elapsed();
            // A new window doesn't rise into place: the first one, and where it can't hide
            // each of them.
            if !native::CAN_HIDE || !display {
                log_place(window.bounds(), (0., 0.), window);
            }
            log::info!("request -> first frame: {elapsed:?}");
            this.update(cx, |this, cx| {
                this.measured = Some(elapsed);
                if display {
                    this.last_open = Some(elapsed);
                    cx.notify();
                }
            })
            .ok();
        });
    }

    /// Have a short name and a space open the page they are for, by the word it opens with.
    fn write_out_name(&mut self, cx: &mut Context<Self>) -> bool {
        let input = self.input.read(cx);
        let (text, typed) = (input.text().to_owned(), input.typed_at_end());
        let before = std::mem::replace(&mut self.before, text.clone());
        if !typed || self.on_text.is_some() {
            return false;
        }
        let sources = sources(self.catalog.read(cx), &[], None, cx);
        let Some(query) = shortcuts::written_out(&before, &text, sources.names, &sources) else {
            return false;
        };
        self.input
            .update(cx, |input, cx| input.set_text(&query, cx));
        true
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_owned();
        let plugins = crate::plugin_host::list(cx);
        if self.on_text.is_none()
            && let Some((plugin, rest)) = lamhix_core::plugins::mode(&query, plugins)
        {
            let (plugin, rest) = (plugin.clone(), rest.to_string());
            self.ask_plugin(plugin, &rest, cx);
            return;
        }
        self.plugin = None;
        crate::undo::gather(cx);
        // Gone on to something else.
        if lamhix_core::tasks::asked(&query).is_none_or(str::is_empty) {
            self.changing = None;
        }
        if self.plan.as_ref().is_some_and(|(of, _)| *of != query) {
            (self.plan, self.planning) = (None, None);
        }
        if self.adjusting.as_ref().is_some_and(|(of, _)| *of != query) {
            (self.adjusting, self.adjustment) = (None, None);
        }
        if lamhix_core::open_windows::is_mode(&query) {
            // Listed once per entry into the mode, not on every key.
            if self.windows.is_empty() {
                self.windows = native::list_windows(&self.catalog.read(cx).apps);
            }
        } else {
            self.windows.clear();
        }
        if workspaces::is_mode(&query) {
            if self.arrangement.is_empty() {
                self.arrangement = crate::workspace::capture(cx);
            }
        } else {
            self.arrangement.clear();
        }
        if lamhix_core::processes::is_mode(&query) {
            // Also once per entry: the list is a moment's picture, not live.
            if self.processes.is_none() {
                self.processes = Some(lamhix_core::processes::snapshot());
            }
        } else {
            self.processes = None;
        }
        let catalog = self.catalog.read(cx);
        self.apps = catalog.apps.clone();
        self.icons = catalog.icons.clone();
        let mut sources = results::Sources {
            arrangement: &self.arrangement,
            plan: self.plan.as_ref(),
            adjusting: self.adjusting.as_ref(),
            ..sources(catalog, &self.windows, self.processes.as_ref(), cx)
        };
        if let Some(device) = &self.device
            && clipboard::is_mode(&query)
        {
            sources.clips = crate::devices::clips(device, cx);
        }
        self.items = match &self.on_text {
            Some(_) => lamhix_core::ai::commands::for_text(
                &mut self.searcher,
                &query,
                sources.ai_commands,
                sources.frecency,
                sources.now,
            ),
            None => results::build(&mut self.searcher, &query, &sources),
        };
        self.offer_conversion(&query, cx);
        if self.device.is_some() {
            for item in &mut self.items {
                if let Some(progress) = crate::devices::progress(&item.id, cx) {
                    item.subtitle = Some(format!("{progress} · Enter stops it"));
                }
            }
        }
        if self.windows.is_empty()
            && self.arrangement.is_empty()
            && (lamhix_core::open_windows::is_mode(&query) || workspaces::is_mode(&query))
            && let Some(needed) = native::needed_for_windows()
        {
            self.items = vec![needed];
        }
        // The test runners in scripts/test read this line (RUST_LOG=lamhix=debug).
        if log::log_enabled!(log::Level::Debug) {
            let top: Vec<&str> = self
                .items
                .iter()
                .take(3)
                .map(|i| i.title.as_str())
                .collect();
            log::debug!("results for {query:?}: {}", top.join(" | "));
        }
        // A new list closes the actions, but not a hotkey or name being set for one row.
        if matches!(&self.panel, Some(panel) if matches!(panel.mode, PanelMode::Actions)) {
            self.panel = None;
        }
        self.selected = 0;
        self.armed = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// The rest of the selected row's name, offered after what is typed.
    fn completion(&self, cx: &App) -> Option<String> {
        // Rows that are no search results: a script's output, settings to import, the
        // replies of an extension.
        let other = self.output.is_some()
            || self.import.is_some()
            || self.plugin.is_some()
            || self.on_text.is_some()
            || self.conversion.is_some()
            || self.chat.is_some();
        let input = self.input.read(cx);
        if other || self.panel.is_some() || !input.at_end() {
            return None;
        }
        let item = self.items.get(self.selected)?;
        lamhix_core::completion::rest(input.text(), item).map(Into::into)
    }

    /// Select the row with this id and take its first Enter as given.
    fn arm(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.items.iter().position(|item| item.id == id) {
            self.selected = ix;
            self.armed = Some(ix);
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// Build the rows again, staying on the selected one.
    fn refresh_in_place(&mut self, cx: &mut Context<Self>) {
        let id = self.items.get(self.selected).map(|item| item.id.clone());
        self.refresh(cx);
        if let Some(ix) = id.and_then(|id| self.items.iter().position(|item| item.id == id)) {
            self.selected = ix;
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
    }

    fn row_count(&self) -> usize {
        self.items.len()
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            panel.step(1);
            cx.notify();
        } else if self.chat.is_some() {
            self.scroll_chat(1., cx);
        } else if self.step_conversion(1, cx) {
        } else if self.row_count() > 0 {
            self.selected = (self.selected + 1) % self.row_count();
            self.armed = None;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            panel.step(-1);
            cx.notify();
        } else if self.chat.is_some() {
            self.scroll_chat(-1., cx);
        } else if self.step_conversion(-1, cx) {
        } else if self.row_count() > 0 {
            self.selected = self.selected.checked_sub(1).unwrap_or(self.row_count() - 1);
            self.armed = None;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(&self.panel, Some(panel) if matches!(panel.mode, PanelMode::Name(_))) {
            self.save_name(window, cx);
            return;
        }
        if matches!(&self.panel, Some(panel) if matches!(panel.mode, PanelMode::Rename(_))) {
            match &self.panel {
                Some(panel) if panel.item.id == chat::THIS_CHAT => self.rename_chat(window, cx),
                _ => self.rename_workspace(window, cx),
            }
            return;
        }
        if let Some(panel) = &mut self.panel
            && !panel.armed
            && panel
                .actions
                .get(panel.selected)
                .is_some_and(|(_, action)| action.warning().is_some())
        {
            panel.armed = true;
            cx.notify();
            return;
        }
        if let Some(panel) = self.panel.take() {
            if let Some((_, action)) = panel.actions.into_iter().nth(panel.selected) {
                self.perform(panel.item, action, window, cx);
            }
            return;
        }
        if self.open_found_chat(window, cx) || self.confirm_conversion(window, cx) {
            return;
        }
        if self.chat.is_some() {
            self.confirm_chat(window, cx);
            return;
        }
        self.launch(self.selected, window, cx);
    }

    fn open_settings(
        &mut self,
        at: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.panel = None;
        self.armed = None;
        let view = cx.new(|cx| SettingsView::new(at, window, cx));
        let closed = cx.subscribe_in(
            &view,
            window,
            |this, _, close: &SettingsClose, window, cx| {
                this.settings = None;
                if let Some(query) = close.0 {
                    this.input.update(cx, |input, cx| input.set_text(query, cx));
                }
                // Settings may have changed what searches find (an extension, a snippet).
                this.refresh(cx);
                window.focus(&this.input.focus_handle(cx), cx);
            },
        );
        self.settings = Some((view, closed));
        log::info!("settings opened");
        cx.notify();
    }

    /// The tour or "What's new", if one waits to be shown.
    /// Show the squares to choose a place on for the window that was in front.
    fn open_grid(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = None;
        self.armed = None;
        let half = Area::parse("0 0 50 100").unwrap_or(Area::ALL);
        let view = cx.new(|cx| GridView::new(half, true, cx));
        window.focus(&view.focus_handle(cx), cx);
        let events = cx.subscribe_in(&view, window, |this, _, event, window, cx| match event {
            GridEvent::Changed(_) => {}
            GridEvent::Back => {
                this.grid = None;
                window.focus(&this.input.focus_handle(cx), cx);
                cx.notify();
            }
            GridEvent::Chosen(area) => {
                this.grid = None;
                this.hide(window, cx);
                let placement = Placement::Area(*area);
                crate::move_windows::run(crate::move_windows::order(placement, false, cx));
            }
        });
        self.grid = Some((view, events));
        cx.notify();
    }

    fn open_waiting_intro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = welcome_view::take(cx) {
            self.open_intro(page, window, cx);
        }
    }

    /// Bring the search back from under the settings, the tour or "What's new", for a
    /// hotkey that shows something in it. The tour can be gone back to.
    fn uncover_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.grid = None;
        if let Some((settings, _)) = self.settings.take() {
            settings.update(cx, |settings, cx| settings.stop_recording(cx));
        }
        if let Some((intro, _)) = self.intro.take() {
            intro.update(cx, |intro, cx| intro.stop_recording(cx));
            match intro.read(cx).page() {
                Page::Tour(step) => self.pause_tour(step),
                news => welcome_view::put_back(news, cx),
            }
        }
        self.close_chat(cx);
        self.close_conversion(window, cx);
        self.leave_text(cx);
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
    }

    /// The user went off to try something. The footer leads back while Lamhix runs; the next
    /// start doesn't begin the tour again.
    fn pause_tour(&mut self, step: usize) {
        welcome_view::tour_seen();
        self.tour_paused = Some(step);
    }

    fn open_intro(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.panel = None;
        self.armed = None;
        self.settings = None;
        self.tour_paused = None;
        let view = cx.new(|cx| WelcomeView::new(page, window, cx));
        let events = cx.subscribe_in(
            &view,
            window,
            |this, _, event: &WelcomeEvent, window, cx| {
                // The system's settings come in front; the tour waits where it was.
                if let WelcomeEvent::Allow(permission) = event {
                    this.hide(window, cx);
                    crate::permissions::ask(*permission);
                    welcome_view::come_back(*permission, cx);
                    return;
                }
                this.intro = None;
                match event {
                    WelcomeEvent::Done | WelcomeEvent::Allow(_) => {}
                    WelcomeEvent::Try { query, step } => {
                        this.pause_tour(*step);
                        this.input.update(cx, |input, cx| input.set_text(query, cx));
                    }
                    WelcomeEvent::Settings { at, step } => {
                        this.pause_tour(*step);
                        this.open_settings(Some(at), window, cx);
                        cx.notify();
                        return;
                    }
                }
                window.focus(&this.input.focus_handle(cx), cx);
                cx.notify();
            },
        );
        self.intro = Some((view, events));
        log::info!("welcome screen opened");
        cx.notify();
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_panel(window, cx) {
            return;
        }
        if self.stop_finding(window, cx) || self.leave_chat(cx) || self.close_conversion(window, cx)
        {
            return;
        }
        self.hide(window, cx);
    }

    /// Whether another page is open in place of the search, such as a conversation or the
    /// clipboard history.
    fn is_on_a_page(&self, cx: &App) -> bool {
        self.chat.is_some()
            || self.conversion.is_some()
            || self.on_text.is_some()
            || self.output.is_some()
            || self.import.is_some()
            || self.plugin.is_some()
            || view::mode_label(self.input.read(cx).text()).is_some()
    }

    /// The arrow at the top: from a page back to where it was opened. Unlike Esc it never
    /// hides Lamhix.
    fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.input.focus_handle(cx), cx);
        if self.close_panel(window, cx) || self.stop_finding(window, cx) {
            return;
        }
        // An answer about a selected text goes back to the commands for that text.
        let text = self.chat.as_ref().and_then(|(chat, _)| {
            let chat = chat.read(cx);
            let (_, text) = chat.command.as_ref().filter(|_| chat.in_place)?;
            (!text.trim().is_empty()).then(|| text.clone())
        });
        // The test scripts read this line.
        log::info!("back with the arrow");
        if self.close_conversion(window, cx) {
            return;
        }
        self.close_chat(cx);
        if let Some(text) = text {
            return self.open_text(text, cx);
        }
        self.leave_text(cx);
        self.device = None;
        self.output = None;
        self.script = None;
        self.import = None;
        self.input.update(cx, |input, cx| input.clear(cx));
        self.refresh(cx);
    }

    fn rescan(&mut self, _: &Rescan, _: &mut Window, cx: &mut Context<Self>) {
        self.catalog.update(cx, |_, cx| Catalog::rescan(cx));
    }
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_inside_only_on_the_display_the_window_is_on() {
        let bounds = Bounds::new(point(px(100.), px(200.)), size(px(720.), px(468.)));
        assert!(is_inside((110., 210.), bounds, (0., 0.)));
        assert!(!is_inside((90., 210.), bounds, (0., 0.)));
        // The second display starts at 1440.
        assert!(!is_inside((110., 210.), bounds, (1440., 0.)));
        assert!(is_inside((1550., 210.), bounds, (1440., 0.)));
    }
}
