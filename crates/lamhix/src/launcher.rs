//! The launcher window: a search field over a ranked list of results.
//!
//! The window is created once and then hidden and shown (where [`native::CAN_HIDE`]),
//! so the hotkey only has to flip visibility and paint one frame.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Bounds, ClipboardItem, Context,
    DisplayId, ElementId, Entity, FocusHandle, Focusable, FontWeight, Global, HighlightStyle,
    ImageSource, KeyBinding, MouseButton, MouseDownEvent, PathPromptOptions, Pixels, Point,
    ScrollStrategy, SharedString, StyledText, Subscription, Task, UniformListScrollHandle, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, actions,
    anchored, deferred, div, ease_out_quint, img, point, prelude::*, px, rgb, rgba, size, svg,
    transparent_black, uniform_list,
};
use lamhix_core::clipboard::{self, Clip, ClipImage};
use lamhix_core::commands::Command;
use lamhix_core::plugins::{self, Plugin};
use lamhix_core::preferences as prefs;
use lamhix_core::shortcuts::{self, Shortcuts};
use lamhix_core::transfer::{self, Bundle, Computer};
use lamhix_core::workspaces::{self, Spot};
use lamhix_core::{Action, AppEntry, Glyph, Item, Searcher, now_secs, results};

use crate::app_control::{Then, failed};
use crate::catalog::{self, Catalog};
use crate::hotkey::Recorded;
use crate::native;
use crate::plugin_host;
use crate::settings_view::{
    Close as SettingsClose, SECOND_STEP_HELP, SettingsView, first_step, hotkey_caps,
};
use crate::text_input::{InputEdited, TextInput, primary};
use crate::theme;
use crate::welcome_view::{self, Event as WelcomeEvent, Page, WelcomeView};

actions!(
    launcher,
    [
        SelectNext,
        SelectPrev,
        NextList,
        PrevList,
        Confirm,
        Dismiss,
        Quit,
        Rescan,
        ToggleActions,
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
const WIDTH: f32 = 720.;
const HEIGHT: f32 = 468.;
const ROW_HEIGHT: f32 = 48.;
const ICON_SIZE: f32 = 30.;
/// How far below its place the window starts when it opens, rising into place.
const RISE: f32 = 22.;
const RISE_STEPS: u32 = 8;

/// The Lamhix mark (three circles, as in assets/mark.svg) drawn with GPUI shapes, so it is
/// sharp at any size and screen scale. `side` is the width of its 64-unit square.
pub(crate) fn mark(side: f32) -> impl IntoElement {
    let unit = side / 64.;
    let mark = crate::theme::get().mark;
    let circle = |cx: f32, r: f32, color: u32| {
        div()
            .absolute()
            .left(px((cx - r) * unit))
            .top(px((32. - r) * unit))
            .size(px(2. * r * unit))
            .rounded_full()
            .bg(rgb(color))
    };
    div()
        .relative()
        .flex_none()
        .size(px(side))
        .child(circle(9., 6., mark[0]))
        .child(circle(21., 10., mark[1]))
        .child(circle(42., 18., mark[2]))
}
/// How long the launcher stays hidden before its memory is handed back.
pub(crate) const TRIM_AFTER: Duration = Duration::from_secs(30);
const OPEN_ANIMATION: Duration = Duration::from_millis(110);

#[cfg(target_os = "macos")]
const QUICK_PREFIX: &str = "⌥";
#[cfg(not(target_os = "macos"))]
const QUICK_PREFIX: &str = "Alt ";
#[cfg(target_os = "macos")]
const ACTIONS_KEY: &str = "⌘K";
#[cfg(not(target_os = "macos"))]
const ACTIONS_KEY: &str = "Ctrl K";

/// Rows of the clipboard history have ids that start with this.
const CLIP_ID: &str = "clip:";
/// The list's width beside the preview.
const CLIP_LIST_WIDTH: f32 = 300.;
const MAX_PREVIEWS: usize = 8;
const MAX_PREVIEW_CHARS: usize = 6000;
/// Under the names of files copied on another computer.
const STILL_THERE: &str = "Still on the other computer: fetched when you paste.";
const MAX_PREVIEW_FILES: usize = 8;

/// What the action panel is showing.
enum PanelMode {
    Actions,
    /// Waiting for the keys of a new hotkey.
    /// With the first step, when the second is next.
    Hotkey(Subscription, Option<String>),
    /// Typing a short name.
    Name(Entity<TextInput>),
    /// Typing another name for a workspace.
    Rename(Entity<TextInput>),
}

/// The open action panel: what it is for and what it offers.
struct ActionPanel {
    item: Item,
    actions: Vec<(String, Action)>,
    mode: PanelMode,
    /// Why the last key press or name was turned down.
    error: Option<String>,
    selected: usize,
    /// The selected action asks first, and got its first Enter.
    armed: bool,
    /// Where it was right-clicked (window coordinates); `None` for Ctrl+K / Cmd+K, which
    /// opens it at the bottom right.
    at: Option<Point<Pixels>>,
}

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
        KeyBinding::new(primary!("k"), ToggleActions, Some(CONTEXT)),
        KeyBinding::new(primary!(","), OpenSettings, Some(CONTEXT)),
        KeyBinding::new(primary!("q"), Quit, None),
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
}
impl Global for LauncherWindow {}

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
        clips: crate::clipboard_watch::clips(cx),
        paired: crate::devices::any_paired(cx),
        windows,
        processes,
        aliases: &settings.aliases,
        names: &settings.short_names,
        hotkeys: &settings.hotkeys,
        prayer: settings
            .extension_on(lamhix_core::extensions::PRAYER)
            .then_some(&settings.prayer),
        snippets: &settings.snippets,
        rates: crate::rates::get(cx),
        timers: crate::timers::running(cx),
        files: crate::file_index::get(cx),
        bookmarks: crate::bookmarks::get(cx),
        projects: crate::projects::get(cx),
        workspaces: &settings.workspaces,
        scripts: crate::script_runner::list(cx),
        plugins: crate::plugin_host::list(cx),
        ..results::Sources::new(&catalog.apps, &catalog.frecency, now_secs())
    }
}

/// The result with this id, for its hotkey and the settings screen.
pub fn find_item(id: &str, cx: &App) -> Option<Item> {
    let catalog = catalog::get(cx);
    shortcuts::find(id, &sources(catalog.read(cx), &[], None, cx))
}

/// What the result with this id is called, or the id once it is gone.
pub fn item_title(id: &str, cx: &App) -> String {
    find_item(id, cx).map_or_else(|| id.to_string(), |item| item.title)
}

/// A result's own hotkey was pressed: do what Enter does on it, showing the launcher only
/// when there is something to see.
pub fn run_hotkey(id: &str, pressed_at: Instant, cx: &mut App) {
    let Some(item) = find_item(id, cx) else {
        log::warn!("hotkey for {id}, which is gone");
        native::notify(
            "Nothing to open".into(),
            "What this hotkey was for is gone. Change it in Lamhix's settings, under Hotkeys."
                .into(),
        );
        return;
    };
    log::info!("hotkey for {id}");
    let result = match &item.action {
        Action::SetQuery(text) => {
            // Pressed again, it closes, as the launcher's own hotkey does.
            if is_visible(cx) && typed(cx).as_deref() == Some(text) {
                hide(cx);
            } else {
                search(text.clone(), pressed_at, cx);
            }
            Ok(())
        }
        // Restart, shut down…: still ask, with the first Enter already given.
        _ if item.confirm => {
            search(item.title.clone(), pressed_at, cx);
            with_launcher(cx, move |launcher, _, cx| launcher.arm(&item.id, cx));
            return;
        }
        Action::Run(Command::Place(placement)) => {
            if !is_visible(cx) {
                native::remember_front_window();
            }
            hide(cx);
            native::place_previous_window(*placement);
            Ok(())
        }
        Action::Run(command) if command.is_system() => {
            hide(cx);
            lamhix_core::commands::run_system(*command)
        }
        Action::Run(Command::PasteFromDevice) => {
            hide(cx);
            crate::devices::paste_latest(cx);
            Ok(())
        }
        Action::Run(Command::ToggleSharing) => {
            crate::devices::toggle_sharing(cx);
            Ok(())
        }
        Action::Run(Command::ScreenText) => {
            let shown = is_visible(cx);
            hide(cx);
            pick_screen_text(shown, cx);
            Ok(())
        }
        Action::Run(Command::FixLayout) => {
            // In Lamhix itself, what is typed there is what needs fixing.
            match typed(cx).filter(|_| is_visible(cx)) {
                Some(text) => {
                    let installed = native::keyboards_installed();
                    if let Some(fixed) = lamhix_core::layouts::fix(&text, &installed) {
                        search(fixed, pressed_at, cx);
                    }
                }
                None => crate::fix_layout::run(cx),
            }
            Ok(())
        }
        Action::Script(run) if run.output != lamhix_core::script_commands::Output::Show => {
            hide(cx);
            run_script_hidden(run.clone(), cx);
            Ok(())
        }
        Action::Run(_) | Action::Script(_) => {
            search(String::new(), pressed_at, cx);
            with_launcher(cx, move |launcher, window, cx| {
                let action = item.action.clone();
                launcher.perform(item, action, window, cx)
            });
            return;
        }
        Action::OpenWorkspace(name) => {
            hide(cx);
            crate::workspace::open(name, cx)
        }
        Action::Launch(app) => {
            hide(cx);
            // Already open: go to it rather than open it again. macOS does that itself.
            let windows = if cfg!(target_os = "macos") {
                Vec::new()
            } else {
                native::list_windows()
            };
            match lamhix_core::open_windows::of_app(&app.name, &windows) {
                Some(window) => {
                    native::focus_window(window.id);
                    Ok(())
                }
                None => lamhix_core::launch(app),
            }
        }
        Action::Open(target) => {
            hide(cx);
            lamhix_core::open_target(target)
        }
        Action::Paste(text) => {
            hide(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            paste_soon(cx);
            Ok(())
        }
        other => Err(anyhow::anyhow!("{} has no hotkey", other.verb())),
    };
    match result {
        Ok(()) => catalog::get(cx).update(cx, |catalog, _| catalog.record_launch(id)),
        Err(err) => failed(
            format!("Could not {} {}", item.action.verb(), item.title),
            &err,
        ),
    }
}

/// Pick text on the screen, once the launcher (if it was `shown`) is no longer on it.
fn pick_screen_text(shown: bool, cx: &mut App) {
    cx.spawn(async move |cx| {
        if shown {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
        }
        cx.update(crate::screen_text::run);
    })
    .detach();
}

/// What is typed in the launcher.
fn typed(cx: &mut App) -> Option<String> {
    let handle = cx.default_global::<LauncherWindow>().handle?;
    let launcher = handle.read(cx).ok()?;
    Some(launcher.input.read(cx).text().to_owned())
}

/// Do something in the launcher once what is under way (its search changing) is done.
/// Nothing happens where the window is still being created.
fn with_launcher(
    cx: &mut App,
    f: impl FnOnce(&mut Launcher, &mut Window, &mut Context<Launcher>) + 'static,
) {
    cx.defer(move |cx| {
        if let Some(handle) = cx.default_global::<LauncherWindow>().handle {
            handle.update(cx, f).ok();
        }
    });
}

/// Wait until the keys of the hotkey that got us here are up (at most a second).
pub(crate) async fn keys_released(cx: &gpui::AsyncApp) {
    for _ in 0..100 {
        if !native::modifiers_held() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

/// Paste into the app in front, once it has the focus back and no hotkey is held down.
fn paste_soon(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        keys_released(cx).await;
        native::paste_keystroke();
    })
    .detach();
}

/// Put a copied image or files on the clipboard again, and paste them if `paste`.
fn copy_clip(clip: &Clip, paste: bool, cx: &mut App) {
    if let Some(path) = clip.image.as_ref().and_then(ClipImage::full) {
        let ready = cx.background_spawn(async move { crate::clip_images::load(&path) });
        cx.spawn(async move |cx| match ready.await {
            Ok(ready) => cx.update(|cx| {
                crate::clip_images::copy(ready, cx);
                if paste {
                    paste_soon(cx);
                }
            }),
            Err(err) => {
                failed("Could not paste the image".into(), &err);
            }
        })
        .detach();
        return;
    }
    let there: Vec<String> = clip
        .files
        .iter()
        .filter(|file| Path::new(file).exists())
        .cloned()
        .collect();
    if there.is_empty() {
        native::notify(
            "Nothing to paste".into(),
            "The files you copied were moved or deleted.".into(),
        );
        return;
    }
    native::write_files(&there, cx);
    if paste {
        paste_soon(cx);
    }
}

/// Run a script whose output isn't listed; copy or paste what it prints if it asks to.
fn run_script_hidden(run: lamhix_core::script_commands::Run, cx: &mut App) {
    use lamhix_core::script_commands::Output;
    log::info!("run script {}", run.path.display());
    let task = crate::script_runner::run(&run, cx);
    cx.spawn(async move |cx| {
        let finished = task.await;
        if !finished.ok {
            log::error!("script {} failed: {}", run.title, finished.stderr.trim());
            crate::script_runner::notify(format!("{} failed", run.title), finished.error());
            return;
        }
        let text = finished.stdout.trim_end().to_string();
        log::info!("script {} finished", run.title);
        match run.output {
            Output::Copy if !text.is_empty() => {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())));
                let preview: String = text.chars().take(120).collect();
                crate::script_runner::notify(format!("Copied: {}", run.title), preview);
            }
            Output::Paste if !text.is_empty() => {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
                keys_released(cx).await;
                native::paste_keystroke();
            }
            _ => {}
        }
    })
    .detach();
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

/// Hide the launcher if it is showing.
/// Whether the launcher window is on screen.
pub fn is_visible(cx: &App) -> bool {
    cx.try_global::<LauncherWindow>()
        .and_then(|state| state.handle)
        .and_then(|handle| handle.read(cx).ok())
        .is_some_and(|launcher| launcher.visible)
}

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

/// Where the launcher rests on `display` (the primary one when `None` or gone), and the
/// display it ended up on: centred across, its top edge on the screen's middle line,
/// so the results open downwards. It rises into place on show.
fn home_on(display: Option<DisplayId>, cx: &App) -> (Bounds<Pixels>, Option<DisplayId>) {
    let display = display
        .and_then(|id| cx.find_display(id))
        .or_else(|| cx.primary_display());
    let id = display.as_ref().map(|display| display.id());
    let mut bounds = Bounds::centered(id, size(px(WIDTH), px(HEIGHT)), cx);
    if let Some(display) = display {
        let screen = display.bounds();
        let visible = display.visible_bounds();
        bounds.origin.y = px(lamhix_core::placement::launcher_top(
            f32::from(screen.origin.y),
            f32::from(screen.size.height),
            f32::from(visible.origin.y),
            f32::from(visible.size.height),
            HEIGHT,
            8.,
        ));
    }
    (bounds, id)
}

fn open(requested_at: Instant, show: bool, cx: &mut App) {
    let (bounds, _) = home_on(None, cx);

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: show,
        show,
        kind: WindowKind::PopUp,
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
                    if show {
                        cx.activate(true);
                        #[cfg(all(unix, not(target_os = "macos")))]
                        handle
                            .update(cx, |_, window, _| crate::x11_keyboard::take(window))
                            .ok();
                    }
                }
                Err(err) => log::error!("could not open launcher window: {err:#}"),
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
    /// The title of the script whose output the rows show, while they do.
    output: Option<SharedString>,
    /// Settings from another computer, shown and waiting for Enter.
    import: Option<Bundle>,
    script: Option<Task<()>>,
    /// Pictures of copied images, loaded as they are looked at and let go on hiding.
    pictures: Entity<gpui::RetainAllImageCache>,
    /// Icons of extensions, drawn at this many pixels; `None` for one that is no SVG.
    drawn: HashMap<(std::sync::Arc<str>, i32), Option<ImageSource>>,
    /// The previews in it, oldest first: only a few stay.
    previews: std::collections::VecDeque<PathBuf>,
    /// The extension whose keyword starts the search, while it does, and the task that
    /// reads its replies.
    plugin: Option<(crate::plugin_host::Session, Task<()>)>,
    /// The settings screen, when it is showing in place of the search.
    settings: Option<(Entity<SettingsView>, Subscription)>,
    /// The welcome tour or "What's new", when showing in place of the search.
    intro: Option<(Entity<WelcomeView>, Subscription)>,
    /// The tour step the user left to try something; the footer offers to go back to it.
    tour_paused: Option<usize>,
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
            let mut input = TextInput::new("Search apps, files, commands…", input_colours, cx);
            // Pasted text arrives as it was copied, in a translation for one.
            input.set_line_break("\n");
            input
        });
        let catalog = catalog::get(cx);
        let subscriptions = vec![
            cx.subscribe(&input, |this, _, _: &InputEdited, cx| {
                // Typing leaves a script's output for the search.
                this.output = None;
                this.script = None;
                this.import = None;
                this.refresh(cx)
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
            last_open: None,
            measured: None,
            trim: None,
            home,
            display: None,
            rise: None,
            settings: None,
            intro: None,
            tour_paused: None,
            output: None,
            import: None,
            script: None,
            pictures: gpui::RetainAllImageCache::new(cx),
            drawn: HashMap::new(),
            previews: Default::default(),
            plugin: None,
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        if show {
            this.open_waiting_intro(window, cx);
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
        crate::config::reload_if_changed(cx);
        crate::script_runner::reload_if_changed(cx);
        crate::plugin_host::reload_if_changed(cx);
        crate::devices::wake(cx);
        self.settings = None;
        self.device = None;
        self.output = None;
        self.input.update(cx, |input, cx| input.clear(cx));
        self.refresh(cx);
        if self.intro.is_none() {
            self.open_waiting_intro(window, cx);
        }
        self.visible = true;
        self.was_active = false;
        self.shown += 1;
        // On the screen you are working on: the one under the pointer.
        (self.home, self.display) = home_on(native::display_under_pointer(), cx);
        self.rise(window, cx);
        native::set_visible(window, true, cx);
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
        self.import = None;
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
            // Where it can't hide it is a new window each time and doesn't rise.
            if !native::CAN_HIDE {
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

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_owned();
        let plugins = crate::plugin_host::list(cx);
        if let Some((plugin, rest)) = lamhix_core::plugins::mode(&query, plugins) {
            let (plugin, rest) = (plugin.clone(), rest.to_string());
            self.ask_plugin(plugin, &rest, cx);
            return;
        }
        self.plugin = None;
        if lamhix_core::open_windows::is_mode(&query) {
            // Listed once per entry into the mode, not on every key.
            if self.windows.is_empty() {
                self.windows = native::list_windows();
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
            ..sources(catalog, &self.windows, self.processes.as_ref(), cx)
        };
        if let Some(device) = &self.device
            && clipboard::is_mode(&query)
        {
            sources.clips = crate::devices::clips(device, cx);
        }
        self.items = results::build(&mut self.searcher, &query, &sources);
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
            && !native::accessibility_allowed()
        {
            self.items = vec![
                Item::new(
                    "allow:accessibility",
                    "Allow Lamhix to see your windows",
                    Action::Open(native::ACCESSIBILITY_SETTINGS.into()),
                )
                .subtitle("System Settings > Privacy & Security > Accessibility")
                .kind("Settings"),
            ];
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

    /// Select the row with this id and take its first Enter as given.
    fn arm(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(ix) = self.items.iter().position(|item| item.id == id) {
            self.selected = ix;
            self.armed = Some(ix);
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// Close the action panel; false if it wasn't open.
    fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(panel) = self.panel.take() else {
            return false;
        };
        match panel.mode {
            PanelMode::Actions => {}
            PanelMode::Hotkey(recording, _) => {
                drop(recording);
                crate::hotkey::apply(cx);
            }
            PanelMode::Name(_) | PanelMode::Rename(_) => {
                window.focus(&self.input.focus_handle(cx), cx)
            }
        }
        cx.notify();
        true
    }

    /// Record a hotkey for `item` in the action panel, or the second step after `first`.
    fn record_hotkey(&mut self, item: Item, first: Option<String>, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let recording = crate::hotkey::record(
            Some(item.id.clone()),
            first.clone(),
            cx,
            move |pressed, cx| {
                this.update(cx, |this, cx| this.hotkey_pressed(pressed, cx))
                    .ok();
            },
        );
        self.panel = Some(ActionPanel {
            item,
            actions: Vec::new(),
            mode: PanelMode::Hotkey(recording, first),
            error: None,
            selected: 0,
            armed: false,
            at: None,
        });
        cx.notify();
    }

    fn hotkey_pressed(&mut self, pressed: Recorded, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let id = panel.item.id.clone();
        if let PanelMode::Hotkey(_, first) = &mut panel.mode {
            match &pressed {
                Recorded::First(spec) => {
                    *first = Some(spec.clone());
                    panel.error = None;
                    cx.notify();
                    return;
                }
                Recorded::Problem(problem) => {
                    panel.error = Some(problem.clone());
                    cx.notify();
                    return;
                }
                Recorded::Spec(_) | Recorded::Cancel => {}
            }
        }
        if let Recorded::Spec(spec) = pressed {
            let saved =
                crate::config::change(cx, |doc| prefs::set_entry(doc, "hotkeys", None, &id, &spec));
            if let Err(err) = saved {
                panel.error = Some(format!("Could not save: {err:#}"));
                cx.notify();
                return;
            }
            log::info!("hotkey for {id} set to {spec}");
        }
        self.panel = None;
        crate::hotkey::apply(cx);
        self.refresh_in_place(cx);
    }

    /// Type a short name for `item` in the action panel.
    fn edit_name(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        let current = crate::config::get(cx).short_names.get(&item.id).cloned();
        let name = cx.new(|cx| {
            let mut input = TextInput::new("for example: v", input_colours, cx);
            input.set_text(current.as_deref().unwrap_or_default(), cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        self.panel = Some(ActionPanel {
            item,
            actions: Vec::new(),
            mode: PanelMode::Name(name),
            error: None,
            selected: 0,
            armed: false,
            at: None,
        });
        cx.notify();
    }

    /// Save the short name being typed (an empty one removes it).
    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let PanelMode::Name(input) = &panel.mode else {
            return;
        };
        let id = panel.item.id.clone();
        let name = input.read(cx).text().trim().to_string();
        let fold = lamhix_core::lang::fold;
        let taken = crate::config::get(cx)
            .short_names
            .iter()
            .find(|(other, taken)| **other != id && fold(taken) == fold(&name))
            .map(|(other, _)| other.clone());
        if let Some(other) = taken {
            let title = item_title(&other, cx);
            panel.error = Some(format!("\"{name}\" is already for {title}."));
            cx.notify();
            return;
        }
        let saved = crate::config::change(cx, |doc| {
            if name.is_empty() {
                prefs::remove_entry(doc, "short_names", &id);
            } else {
                prefs::set_entry(doc, "short_names", None, &id, &name);
            }
        });
        if let Err(err) = saved {
            panel.error = Some(format!("Could not save: {err:#}"));
            cx.notify();
            return;
        }
        log::info!("short name for {id}: {name:?}");
        self.close_panel(window, cx);
        self.refresh_in_place(cx);
    }

    /// Keep the windows open now as the workspace `name`, then show it in the list.
    fn save_workspace(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let spots = if self.arrangement.is_empty() {
            crate::workspace::capture(cx)
        } else {
            self.arrangement.clone()
        };
        if spots.is_empty() {
            log::warn!("no windows to save");
            return;
        }
        if let Err(err) = crate::config::change(cx, |doc| prefs::set_workspace(doc, name, &spots)) {
            log::error!("could not save the workspace {name}: {err:#}");
            native::notify("Could not save the workspace".into(), format!("{err:#}"));
            return;
        }
        log::info!("workspace {name} saved: {}", workspaces::summary(&spots));
        self.input
            .update(cx, |input, cx| input.set_text(workspaces::PREFIX, cx));
        let id = format!("workspace:{name}");
        // After the refresh that follows the changed search.
        cx.defer_in(window, move |this, _, cx| {
            this.refresh(cx);
            if let Some(ix) = this.items.iter().position(|item| item.id == id) {
                this.selected = ix;
                this.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
        });
    }

    /// Type another name for a workspace in the action panel.
    fn edit_workspace_name(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        let name = cx.new(|cx| {
            let mut input = TextInput::new("for example: work", input_colours, cx);
            input.set_text(&item.title, cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        self.panel = Some(ActionPanel {
            item,
            actions: Vec::new(),
            mode: PanelMode::Rename(name),
            error: None,
            selected: 0,
            armed: false,
            at: None,
        });
        cx.notify();
    }

    fn rename_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = &mut self.panel else {
            return;
        };
        let PanelMode::Rename(input) = &panel.mode else {
            return;
        };
        let old = panel.item.title.clone();
        let new = input.read(cx).text().trim().to_string();
        let taken = workspaces::called(&new, &crate::config::get(cx).workspaces)
            .filter(|other| *other != old);
        let error = if new.is_empty() {
            Some("Type a name first.".to_string())
        } else if let Some(other) = taken {
            Some(format!("There is a workspace called {other} already."))
        } else if new == old {
            None
        } else {
            crate::config::change(cx, |doc| prefs::rename_workspace(doc, &old, &new))
                .err()
                .map(|err| format!("Could not save: {err:#}"))
        };
        if error.is_some() {
            panel.error = error;
            cx.notify();
            return;
        }
        log::info!("workspace {old} is now {new}");
        let (old, new) = (format!("workspace:{old}"), format!("workspace:{new}"));
        self.catalog.update(cx, |catalog, _| {
            if old != new && catalog.frecency.is_pinned(&old) {
                catalog.change_frecency(|frecency| {
                    frecency.toggle_pin(&old);
                    frecency.toggle_pin(&new);
                });
            }
        });
        self.close_panel(window, cx);
        self.refresh_in_place(cx);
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

    /// Pass the search to the extension `plugin` (starting it if it isn't running); its
    /// rows replace these when it answers.
    fn ask_plugin(&mut self, plugin: Plugin, query: &str, cx: &mut Context<Self>) {
        let running = self
            .plugin
            .as_ref()
            .is_some_and(|(session, _)| session.plugin == plugin);
        if !running {
            self.plugin = None;
            match crate::plugin_host::Session::start(&plugin) {
                Ok((session, events)) => {
                    let task = cx.spawn(async move |this, cx| {
                        while let Ok(event) = events.recv().await {
                            let more = this
                                .update(cx, |this, cx| this.on_plugin_event(event, cx))
                                .unwrap_or(false);
                            if !more {
                                break;
                            }
                        }
                    });
                    self.plugin = Some((session, task));
                    self.items = vec![
                        Item::new("plugin:starting", format!("Starting {}…", plugin.name), {
                            Action::Copy(String::new())
                        })
                        .kind("Extension")
                        .glyph(plugin.glyph()),
                    ];
                }
                Err(err) => {
                    log::error!("extension {}: {err:#}", plugin.id);
                    self.items = vec![plugins::problem(&plugin, &format!("{err:#}"))];
                }
            }
        }
        if let Some((session, _)) = &mut self.plugin
            && let Err(err) = session.search(query)
        {
            self.items = vec![plugins::problem(&plugin, &format!("{err:#}"))];
        }
        self.panel = None;
        self.selected = 0;
        self.armed = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Handle what the running extension sent; false once it has stopped.
    fn on_plugin_event(&mut self, event: plugin_host::Event, cx: &mut Context<Self>) -> bool {
        use lamhix_core::plugins::Reply;
        let Some((session, _)) = &self.plugin else {
            return false;
        };
        let plugin = session.plugin.clone();
        match event {
            // An answer to a search that has since changed.
            plugin_host::Event::Reply(reply) if reply.id() != session.latest => return true,
            plugin_host::Event::Reply(Reply::Items { items, .. }) => {
                self.items = items
                    .into_iter()
                    .take(500)
                    .enumerate()
                    .map(|(i, item)| plugins::to_item(&plugin, i, item))
                    .collect();
                // Read by the test runners, like the line in `refresh`.
                if log::log_enabled!(log::Level::Debug) {
                    let query = self.input.read(cx).text().to_owned();
                    let top: Vec<&str> = self
                        .items
                        .iter()
                        .take(3)
                        .map(|i| i.title.as_str())
                        .collect();
                    log::debug!("results for {query:?}: {}", top.join(" | "));
                }
            }
            plugin_host::Event::Reply(Reply::Error { message, .. }) => {
                self.items = vec![plugins::problem(&plugin, &message)];
            }
            plugin_host::Event::Reply(Reply::Close { .. }) => {
                cx.defer(hide);
                return true;
            }
            plugin_host::Event::Ended(message) => {
                let message = if message.is_empty() {
                    "It stopped without saying why".to_string()
                } else {
                    message
                };
                log::error!("extension {} stopped: {message}", plugin.id);
                self.items = vec![plugins::problem(&plugin, &message)];
                // Dropped after this update: the task ends with it.
                if let Some((session, task)) = self.plugin.take() {
                    drop(session);
                    task.detach();
                }
                self.selected = 0;
                cx.notify();
                return false;
            }
        }
        self.panel = None;
        self.selected = 0;
        self.armed = None;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
        true
    }

    fn row_count(&self) -> usize {
        self.items.len()
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            panel.selected = (panel.selected + 1) % panel.actions.len().max(1);
            panel.armed = false;
            cx.notify();
        } else if self.row_count() > 0 {
            self.selected = (self.selected + 1) % self.row_count();
            self.armed = None;
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    /// The lists of the clipboard history, while more than one can be shown.
    fn clip_lists(&self, cx: &App) -> Vec<crate::devices::Paired> {
        if self.output.is_none() && clipboard::is_mode(self.input.read(cx).text()) {
            crate::devices::paired(cx)
        } else {
            Vec::new()
        }
    }

    fn show_list(&mut self, device: Option<String>, cx: &mut Context<Self>) {
        self.device = device;
        self.refresh(cx);
    }

    /// Tab: the clipboard history's next list, or the next row where there is one list.
    fn next_list(&mut self, _: &NextList, window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_list(1, cx) {
            self.select_next(&SelectNext, window, cx);
        }
    }

    fn prev_list(&mut self, _: &PrevList, window: &mut Window, cx: &mut Context<Self>) {
        if !self.step_list(-1, cx) {
            self.select_prev(&SelectPrev, window, cx);
        }
    }

    fn step_list(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let devices = self.clip_lists(cx);
        if devices.is_empty() || self.panel.is_some() {
            return false;
        }
        let lists: Vec<Option<String>> = std::iter::once(None)
            .chain(devices.into_iter().map(|device| Some(device.id)))
            .collect();
        let now = lists.iter().position(|list| *list == self.device);
        let next = (now.unwrap_or(0) as isize + by).rem_euclid(lists.len() as isize);
        self.show_list(lists[next as usize].clone(), cx);
        true
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = &mut self.panel {
            let count = panel.actions.len().max(1);
            panel.selected = (panel.selected + count - 1) % count;
            panel.armed = false;
            cx.notify();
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
            self.rename_workspace(window, cx);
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
    fn open_waiting_intro(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = welcome_view::take(cx) {
            self.open_intro(page, window, cx);
        }
    }

    /// Bring the search back from under the settings, the tour or "What's new", for a
    /// hotkey that shows something in it. The tour can be gone back to.
    fn uncover_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((settings, _)) = self.settings.take() {
            settings.update(cx, |settings, cx| settings.stop_recording(cx));
        }
        if let Some((intro, _)) = self.intro.take() {
            intro.update(cx, |intro, cx| intro.stop_recording(cx));
            match intro.read(cx).page() {
                Page::Tour(step) => self.tour_paused = Some(step),
                news => welcome_view::put_back(news, cx),
            }
        }
        window.focus(&self.input.focus_handle(cx), cx);
        cx.notify();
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
                this.intro = None;
                match event {
                    WelcomeEvent::Done => {}
                    WelcomeEvent::Try { query, step } => {
                        this.tour_paused = Some(*step);
                        this.input.update(cx, |input, cx| input.set_text(query, cx));
                    }
                    WelcomeEvent::Settings { at, step } => {
                        this.tour_paused = Some(*step);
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

    fn toggle_actions(&mut self, _: &ToggleActions, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        if !self.close_panel(window, cx) {
            self.open_panel(self.selected, None, cx);
        }
        cx.notify();
    }

    /// The action panel for row `ix`, at a right-click's position or the usual corner.
    fn open_panel(&mut self, ix: usize, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some(item) = self.items.get(ix).cloned() else {
            return;
        };
        self.selected = ix;
        self.armed = None;
        let settings = crate::config::get(cx);
        let shortcuts = Shortcuts {
            hotkeys: &settings.hotkeys,
            names: &settings.short_names,
        };
        let frecency = &self.catalog.read(cx).frecency;
        let state = match &item.action {
            Action::Launch(app) => crate::app_control::state(app),
            _ => Default::default(),
        };
        let actions = lamhix_core::actions::for_item(&item, frecency, shortcuts, &state);
        self.panel = Some(ActionPanel {
            item,
            actions,
            mode: PanelMode::Actions,
            error: None,
            selected: 0,
            armed: false,
            at,
        });
        cx.notify();
    }

    fn launch(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() {
            return;
        }
        let Some(item) = self.items.get(ix).cloned() else {
            return;
        };
        if item.confirm && self.armed != Some(ix) {
            self.selected = ix;
            self.armed = Some(ix);
            cx.notify();
            return;
        }
        self.armed = None;
        let action = item.action.clone();
        self.perform(item, action, window, cx);
    }

    /// Do `action` for `item` (its Enter action, or one from the action panel).
    fn perform(&mut self, item: Item, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let result = match &action {
            Action::Reveal(path) => lamhix_core::reveal(path),
            Action::TogglePin(id) => {
                let id = id.clone();
                self.catalog.update(cx, |catalog, _| {
                    catalog.change_frecency(|f| {
                        let pinned = f.toggle_pin(&id);
                        log::info!("{} {id}", if pinned { "pinned" } else { "unpinned" });
                    })
                });
                self.refresh(cx);
                return;
            }
            Action::Forget(id) => {
                let id = id.clone();
                self.catalog
                    .update(cx, |catalog, _| catalog.change_frecency(|f| f.forget(&id)));
                self.refresh(cx);
                return;
            }
            Action::SetHotkey(_) => {
                self.record_hotkey(item, None, cx);
                return;
            }
            Action::AddHotkeyStep(id) => {
                let first = crate::config::get(cx).hotkeys.get(id).cloned();
                self.record_hotkey(item, first, cx);
                return;
            }
            Action::RemoveHotkey(id) => {
                match crate::config::change(cx, |doc| prefs::remove_entry(doc, "hotkeys", id)) {
                    Ok(()) => log::info!("hotkey for {id} removed"),
                    Err(err) => failed("Could not save the settings".into(), &err),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::SetName(_) => {
                self.edit_name(item, window, cx);
                return;
            }
            Action::OpenWorkspace(name) => crate::workspace::open(name, cx),
            Action::SaveWorkspace(name) => {
                self.save_workspace(name, window, cx);
                return;
            }
            Action::RenameWorkspace(_) => {
                self.edit_workspace_name(item, window, cx);
                return;
            }
            Action::DeleteWorkspace(name) => {
                match crate::config::change(cx, |doc| prefs::remove_workspace(doc, name)) {
                    Ok(()) => log::info!("workspace {name} deleted"),
                    Err(err) => failed("Could not save the settings".into(), &err),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::InstallExtension(id) => {
                if let Err(err) = plugin_host::install(id, cx) {
                    failed(format!("Could not install {}", item.title), &err);
                    return;
                }
                let typed = self.input.read(cx).text().trim().to_owned();
                if item.kind == "Store" && !typed.contains(' ') {
                    // Found by what it is for: go on with that.
                    self.input
                        .update(cx, |input, cx| input.set_text(&format!("{typed} "), cx));
                } else {
                    self.refresh_in_place(cx);
                }
                return;
            }
            Action::RemoveExtension(id) => {
                if let Err(err) = plugin_host::remove(id, cx) {
                    failed(format!("Could not remove {}", item.title), &err);
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::CloseWindow(id) => {
                native::close_window(*id);
                self.windows.retain(|w| w.id != *id);
                self.refresh(cx);
                return;
            }
            Action::DeleteClip(id) => {
                if clipboard::is_from_device(id) {
                    crate::devices::remove_clip(id, cx);
                } else {
                    crate::clipboard_watch::remove(id, cx);
                }
                let selected = self.selected;
                self.refresh(cx);
                // Stay where it was, to go through a list.
                self.selected = selected.min(self.items.len().saturating_sub(1));
                self.scroll
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
                return;
            }
            Action::PinClip(id, pinned) => {
                if clipboard::is_from_device(id) {
                    crate::devices::set_pinned(id, *pinned, cx);
                } else {
                    crate::clipboard_watch::set_pinned(id, *pinned, cx);
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::PasteClip(clip) | Action::CopyClip(clip) => {
                let paste = matches!(action, Action::PasteClip(_));
                if !clipboard::is_from_device(clip.id()) {
                    self.hide(window, cx);
                    copy_clip(clip, paste, cx);
                } else if crate::devices::stop(clip.id(), cx) {
                    self.refresh_in_place(cx);
                } else {
                    self.hide(window, cx);
                    crate::devices::take(clip, paste, cx);
                }
                return;
            }
            Action::Kill(pids, name) => {
                match lamhix_core::processes::kill_listed(pids, name) {
                    Ok(()) => log::info!("ended {} ({pids:?})", item.title),
                    Err(err) => failed(format!("Could not end {}", item.title), &err),
                }
                // Look again, so what was ended leaves the list.
                self.processes = None;
                self.refresh(cx);
                return;
            }
            Action::Quit(app) => {
                crate::app_control::quit((**app).clone(), Then::Nothing, cx);
                Ok(())
            }
            Action::Relaunch(app) => {
                crate::app_control::quit((**app).clone(), Then::Launch, cx);
                Ok(())
            }
            Action::ForceQuit(app) => {
                crate::app_control::force_quit(app);
                Ok(())
            }
            Action::RunAsAdmin(app) => {
                crate::app_control::run_as_admin((**app).clone());
                Ok(())
            }
            Action::Uninstall(app, how) => {
                crate::app_control::uninstall((**app).clone(), how.clone(), cx);
                Ok(())
            }
            Action::Launch(app) => lamhix_core::launch(app),
            Action::Open(target) => lamhix_core::open_target(target),
            Action::Copy(text) => {
                use crate::clipboard_watch::{Own, is_own};
                if clipboard::is_from_device(&item.id) {
                    is_own(&Clip::text(text.clone(), 0), Own::FromDevice, cx);
                } else if item.id == "tool:password" {
                    is_own(&Clip::text(text.clone(), 0), Own::Secret, cx);
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Ok(())
            }
            Action::SetQuery(text) => {
                let text = text.clone();
                self.input.update(cx, |input, cx| input.set_text(&text, cx));
                return;
            }
            Action::Run(command) if command.is_system() => {
                // Hide first: locking or sleeping with the launcher up looks broken.
                self.hide(window, cx);
                lamhix_core::commands::run_system(*command)
            }
            Action::Run(command) => {
                self.run_own(*command, window, cx);
                return;
            }
            Action::Focus(id) => {
                native::focus_window(*id);
                Ok(())
            }
            Action::StartTimer(seconds, label) => {
                crate::timers::start(*seconds, label.clone(), cx);
                Ok(())
            }
            Action::CancelTimer(id) => {
                crate::timers::cancel(*id, cx);
                self.input.update(cx, |input, cx| input.clear(cx));
                return;
            }
            Action::Plugin { action: id, .. } => {
                let query = self.input.read(cx).text().to_owned();
                if let Some((session, _)) = &mut self.plugin {
                    let rest = plugins::mode(&query, std::slice::from_ref(&session.plugin))
                        .map_or(String::new(), |(_, rest)| rest.to_string());
                    if let Err(err) = session.act(id, &rest) {
                        self.items = vec![plugins::problem(&session.plugin, &format!("{err:#}"))];
                        cx.notify();
                    }
                }
                return;
            }
            Action::Script(run) => {
                self.run_script(run.clone(), window, cx);
                self.catalog
                    .update(cx, |catalog, _| catalog.record_launch(&item.id));
                return;
            }
            Action::Paste(text) if clipboard::is_from_device(&item.id) => {
                self.hide(window, cx);
                let text = Clip::text(text.clone(), 0);
                crate::devices::take(&text, true, cx);
                return;
            }
            Action::Paste(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.hide(window, cx);
                paste_soon(cx);
                Ok(())
            }
        };
        match result {
            Ok(()) => {
                log::info!("{} {}", action.verb(), item.id);
                // Remember what was picked, not one-off answers (a password, a clip).
                let remember = action == item.action
                    && matches!(
                        item.action,
                        Action::Launch(_)
                            | Action::Open(_)
                            | Action::Run(_)
                            | Action::OpenWorkspace(_)
                    )
                    || item.id.starts_with("emoji:")
                    || item.id.starts_with("snippet:");
                if remember {
                    self.catalog
                        .update(cx, |catalog, _| catalog.record_launch(&item.id));
                }
            }
            Err(err) => failed(format!("Could not {} {}", action.verb(), item.title), &err),
        }
        self.hide(window, cx);
    }

    /// Run a script command; what happens to its output depends on the script.
    fn run_script(
        &mut self,
        run: lamhix_core::script_commands::Run,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if run.output != lamhix_core::script_commands::Output::Show {
            self.hide(window, cx);
            run_script_hidden(run, cx);
            return;
        }
        log::info!("run script {}", run.path.display());
        let task = crate::script_runner::run(&run, cx);
        // Show: the rows become its output once it finishes.
        let title: SharedString = run.title.clone().into();
        self.output = Some(title.clone());
        self.panel = None;
        self.items = vec![
            Item::new(
                "script:running",
                format!("Running {title}…"),
                Action::Copy(String::new()),
            )
            .kind("Script")
            .glyph(Glyph::Text("›_".into())),
        ];
        self.selected = 0;
        cx.notify();
        self.script = Some(cx.spawn(async move |this, cx| {
            let finished = task.await;
            this.update(cx, |this, cx| {
                let mut items: Vec<Item> = finished
                    .lines()
                    .into_iter()
                    .take(500)
                    .enumerate()
                    .map(|(i, line)| {
                        Item::new(format!("output:{i}"), &line, Action::Copy(line.clone()))
                            .kind("Output")
                    })
                    .collect();
                // It may be anything, a password too: only for the test runners.
                log::debug!(
                    "script output: {}",
                    items.first().map_or("(none)", |item| item.title.as_str())
                );
                if !finished.ok {
                    let error = finished.error();
                    items.push(
                        Item::new(
                            "output:error",
                            &error,
                            Action::Copy(finished.stderr.clone()),
                        )
                        .subtitle(format!("{} stopped with an error", run.title))
                        .kind("Error")
                        .glyph(Glyph::Text("!".into())),
                    );
                } else if items.is_empty() {
                    items.push(
                        Item::new(
                            "output:none",
                            "Finished, with nothing to show",
                            Action::Copy(String::new()),
                        )
                        .kind("Script")
                        .glyph(Glyph::Text("✓".into())),
                    );
                }
                this.items = items;
                this.selected = 0;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Show rows under `title` once a file dialog is done. It took the focus, which hid the
    /// launcher; showing it clears the search, and that edit refreshes the rows, so these
    /// come after it.
    fn show_after_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        show: impl FnOnce(&mut Self, &mut Context<Self>) + 'static,
    ) {
        if !self.visible {
            self.show(Instant::now(), window, cx);
        }
        cx.defer_in(window, move |this, _, cx| show(this, cx));
    }

    /// Ask where to save everything the user set up, for another computer.
    fn export_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = dirs::desktop_dir()
            .or_else(dirs::home_dir)
            .unwrap_or_default();
        let picked = cx.prompt_for_new_path(&folder, Some(transfer::FILE_NAME));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            this.update_in(cx, |this, window, cx| {
                let packed = this.with_computer(cx, |computer, catalog| {
                    let bundle = transfer::pack(computer, catalog.frecency.pinned())?;
                    bundle.save(&path)?;
                    Ok(bundle)
                });
                match &packed {
                    Ok(_) => log::info!("settings exported to {}", path.display()),
                    Err(err) => log::error!("could not export the settings: {err:#}"),
                }
                this.show_after_dialog(window, cx, move |this, cx| match packed {
                    Ok(bundle) => {
                        let mut lines = bundle.contents();
                        lines.push(
                            "Not your clipboard history. Snippets are plain text in the file: \
                             mind who you send it to"
                                .into(),
                        );
                        this.show_lines("Export Settings", lines, cx);
                        for item in &mut this.items {
                            item.kind = "In the file";
                        }
                        let path = path.to_string_lossy().into_owned();
                        let saved = Item::new(
                            "output:saved",
                            format!("Saved {}", lamhix_core::clipboard::file_name(&path)),
                            Action::Reveal(path),
                        )
                        .subtitle("Enter shows it. On the other computer, type import settings")
                        .kind("Export");
                        this.items.insert(0, saved);
                    }
                    Err(err) => this.show_lines(
                        "Export Settings",
                        vec![format!("Could not export: {err:#}")],
                        cx,
                    ),
                });
            })
            .ok();
        })
        .detach();
    }

    /// Pick a file of settings and show what is in it; Enter then brings it in.
    fn import_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.first() else { return };
            let read = Bundle::read(path);
            this.update_in(cx, |this, window, cx| {
                this.show_after_dialog(window, cx, move |this, cx| match read {
                    Ok(bundle) => {
                        this.show_lines("Import Settings", bundle.contents(), cx);
                        let about = if bundle.has_programs() {
                            "Scripts and extensions are programs: only from someone you trust. \
                             Esc cancels"
                        } else {
                            "What you have besides these stays. Esc cancels"
                        };
                        let all = Item::new(
                            "output:import",
                            "Bring all of this to this computer",
                            Action::Run(Command::ApplyImport),
                        )
                        .subtitle(about)
                        .kind("Import");
                        this.items.insert(0, all);
                        this.import = Some(bundle);
                    }
                    Err(err) => {
                        log::warn!("could not import settings: {err:#}");
                        this.show_lines(
                            "Import Settings",
                            vec![format!("Could not import: {err:#}")],
                            cx,
                        );
                    }
                });
            })
            .ok();
        })
        .detach();
    }

    fn apply_import(&mut self, cx: &mut Context<Self>) {
        let Some(bundle) = self.import.take() else {
            return;
        };
        let result = self.with_computer(cx, |computer, _| bundle.unpack(computer));
        let lines = match result {
            Ok(outcome) => {
                self.catalog.update(cx, |catalog, _| {
                    catalog.change_frecency(|frecency| {
                        for id in &outcome.pinned {
                            if !frecency.is_pinned(id) {
                                frecency.toggle_pin(id);
                            }
                        }
                    })
                });
                crate::config::reload(cx);
                crate::script_runner::reload_if_changed(cx);
                crate::plugin_host::reload_if_changed(cx);
                outcome.lines
            }
            Err(err) => vec![format!("Could not import: {err:#}")],
        };
        for line in &lines {
            log::info!("import: {line}");
        }
        self.show_lines("These are on this computer now", lines, cx);
    }

    fn with_computer<T>(
        &self,
        cx: &App,
        f: impl FnOnce(&Computer, &Catalog) -> anyhow::Result<T>,
    ) -> anyhow::Result<T> {
        let settings =
            crate::config::path(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
        let catalog = self.catalog.read(cx);
        let computer = Computer {
            settings: &settings,
            home: dirs::home_dir(),
            apps: &catalog.apps,
        };
        f(&computer, catalog)
    }

    /// Fill the rows with `lines` under `title` until the user types (like script output).
    fn show_lines(&mut self, title: &str, lines: Vec<String>, cx: &mut Context<Self>) {
        self.output = Some(title.to_string().into());
        self.panel = None;
        self.items = lines
            .into_iter()
            .enumerate()
            .map(|(i, line)| {
                Item::new(format!("output:{i}"), &line, Action::Copy(line.clone())).kind("Import")
            })
            .collect();
        self.selected = 0;
        cx.notify();
    }

    /// Commands that act on Lamhix itself.
    fn run_own(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        log::info!("run {command:?}");
        match command {
            Command::Quit => cx.quit(),
            Command::Rescan => {
                self.catalog.update(cx, |_, cx| Catalog::rescan(cx));
                self.input.update(cx, |input, cx| input.clear(cx));
            }
            Command::ToggleAutostart => {
                let enable = !crate::autostart::is_enabled();
                match crate::autostart::set_enabled(enable) {
                    Ok(()) => log::info!("start at login: {enable}"),
                    Err(err) => failed("Could not change start at login".into(), &err),
                }
                crate::tray::sync(cx);
                self.hide(window, cx);
            }
            Command::OpenSettings(at) => self.open_settings(at, window, cx),
            Command::OpenScriptsFolder => {
                if let Err(err) = crate::script_runner::open_dir(cx) {
                    failed("Could not open the scripts folder".into(), &err);
                }
                self.hide(window, cx);
            }
            Command::OpenExtensionsFolder => {
                if let Err(err) = crate::plugin_host::open_dir(cx) {
                    failed("Could not open the extensions folder".into(), &err);
                }
                self.hide(window, cx);
            }
            Command::Place(placement) => {
                self.hide(window, cx);
                native::place_previous_window(placement);
            }
            Command::FixLayout => {
                self.hide(window, cx);
                // Give focus a moment to return to the app the text is in.
                cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    cx.update(crate::fix_layout::run);
                })
                .detach();
            }
            Command::ScreenText => {
                self.hide(window, cx);
                pick_screen_text(true, cx);
            }
            Command::ClearClipboard => {
                crate::clipboard_watch::clear(cx);
                self.input.update(cx, |input, cx| input.clear(cx));
            }
            Command::PasteFromDevice => {
                self.hide(window, cx);
                crate::devices::paste_latest(cx);
            }
            Command::ToggleSharing => {
                self.hide(window, cx);
                crate::devices::toggle_sharing(cx);
            }
            Command::ExportSettings => self.export_settings(window, cx),
            Command::ImportSettings => self.import_settings(window, cx),
            Command::ApplyImport => self.apply_import(cx),
            Command::WelcomeTour => self.open_intro(Page::Tour(0), window, cx),
            Command::CheckForUpdates => {
                crate::updater::check_now(cx);
                self.hide(window, cx);
            }
            other => log::warn!("{other:?} is not available yet"),
        }
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        if self.close_panel(window, cx) {
            return;
        }
        self.hide(window, cx);
    }

    fn rescan(&mut self, _: &Rescan, _: &mut Window, cx: &mut Context<Self>) {
        self.catalog.update(cx, |_, cx| Catalog::rescan(cx));
    }

    /// An SVG icon with as many pixels as it takes on this screen, so that it is sharp.
    fn draw_icon(
        &mut self,
        svg: &std::sync::Arc<str>,
        scale: f32,
        cx: &App,
    ) -> Option<ImageSource> {
        let width = (ICON_SIZE * scale).round() as i32;
        self.drawn
            .entry((svg.clone(), width))
            .or_insert_with(|| {
                let renderer = cx.svg_renderer();
                let pixels = size(gpui::DevicePixels(width), gpui::DevicePixels(width));
                renderer
                    .parse_svg(svg.as_bytes())
                    .and_then(|svg| renderer.render_parsed(&svg, gpui::SvgSize::Size(pixels)))
                    .inspect_err(|err| log::warn!("the icon of an extension: {err}"))
                    .ok()
                    .map(ImageSource::Render)
            })
            .clone()
    }

    fn render_row(
        &mut self,
        ix: usize,
        query: &str,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let drawn = match self.items.get(ix).map(|item| &item.glyph) {
            Some(Glyph::Svg(svg)) => self.draw_icon(&svg.clone(), scale, cx),
            _ => None,
        };
        let Some(item) = self.items.get(ix) else {
            return div().into_any_element();
        };
        let selected = ix == self.selected;
        let armed = self.armed == Some(ix);
        let title: SharedString = item.title.clone().into();
        let highlight = HighlightStyle {
            color: Some(rgb(theme::get().accent).into()),
            font_weight: Some(FontWeight::SEMIBOLD),
            ..Default::default()
        };
        let matched = if item.highlight {
            self.searcher
                .match_indices(results::highlight_query(query), &item.title)
        } else {
            Vec::new()
        };
        // Beside the preview there is room for the title and little more.
        let narrow = item.id.starts_with(CLIP_ID);
        let label = StyledText::new(title.clone()).with_highlights(
            char_ranges_to_byte_ranges(&item.title, &matched)
                .into_iter()
                .map(|range| (range, highlight)),
        );
        let icon = match &item.glyph {
            Glyph::App(id) => match self.icons.get(id) {
                Some(source) => img(source.clone())
                    .size(px(ICON_SIZE))
                    .flex_none()
                    .into_any_element(),
                None => letter_tile(&title).into_any_element(),
            },
            Glyph::Text(text) => glyph_tile(text.clone()).into_any_element(),
            Glyph::Svg(_) => match drawn {
                Some(source) => img(source)
                    .size(px(ICON_SIZE))
                    .flex_none()
                    .into_any_element(),
                None => glyph_tile("◆".into()).into_any_element(),
            },
            Glyph::Image(path) => img(path.clone())
                .size(px(ICON_SIZE))
                .flex_none()
                .rounded_md()
                .object_fit(gpui::ObjectFit::Cover)
                .image_cache(&self.pictures)
                .into_any_element(),
            Glyph::Color(color) => div()
                .size(px(ICON_SIZE))
                .flex_none()
                .rounded_md()
                .border_1()
                .border_color(rgba(theme::get().border))
                .bg(rgb(*color))
                .into_any_element(),
        };
        let accessory: Option<AnyElement> = if armed {
            Some(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().warn))
                    .child("Press Enter again")
                    .into_any_element(),
            )
        } else if selected {
            Some(keycap("enter").into_any_element())
        } else if ix < 9 {
            Some(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().faint))
                    .child(format!("{QUICK_PREFIX}{}", ix + 1))
                    .into_any_element(),
            )
        } else {
            None
        };
        let text = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_0p5()
            .child(
                div()
                    .truncate()
                    .when(item.large, |title| {
                        title.text_size(px(18.)).font_weight(FontWeight::SEMIBOLD)
                    })
                    .child(label),
            )
            .children(item.subtitle.clone().map(|subtitle| {
                div()
                    .truncate()
                    .text_xs()
                    .text_color(rgb(theme::get().muted))
                    .child(subtitle)
            }));
        let kind = match (item.pinned, narrow) {
            (true, true) => "★".to_string(),
            (true, false) => format!("★ {}", item.kind),
            (false, true) => String::new(),
            (false, false) => item.kind.to_string(),
        };

        div()
            .id(ix)
            .h(px(ROW_HEIGHT))
            .w_full()
            .px_2p5()
            .flex()
            .items_center()
            .gap_3()
            .rounded(px(10.))
            .border_1()
            .border_color(transparent_black())
            .cursor_pointer()
            .hover(|row| row.bg(rgba(theme::get().hover)))
            .when(selected, |row| {
                row.bg(rgba(theme::get().selected))
                    .border_color(rgba(theme::get().selected_border))
            })
            .when(armed, |row| {
                row.bg(rgba(theme::get().warn_soft))
                    .border_color(rgba(theme::get().warn_border))
            })
            .on_click(cx.listener(move |this, _, window, cx| this.launch(ix, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_panel(ix, Some(event.position), cx)
                }),
            )
            .child(icon)
            .child(text)
            .children(
                item.hotkey
                    .as_deref()
                    .map(|keys| div().flex_none().child(hotkey_caps(keys))),
            )
            .child(
                div()
                    .flex_none()
                    .text_xs()
                    .text_color(rgb(theme::get().muted))
                    .child(kind),
            )
            .children(accessory)
            .into_any_element()
    }
}

impl Launcher {
    /// "Back to the tour", after leaving it to try something; × ends the tour.
    fn render_tour_chip(&self, step: usize, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::get();
        div()
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(rgba(t.selected_border))
            .bg(rgba(t.selected))
            .text_color(rgb(t.accent))
            .child(
                div()
                    .id("tour-continue")
                    .px_2()
                    .py_0p5()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.input.update(cx, |input, cx| input.clear(cx));
                        this.open_intro(Page::Tour(step), window, cx);
                    }))
                    .child(format!(
                        "Back to the tour · {} of {}",
                        step + 1,
                        welcome_view::tour_len()
                    )),
            )
            .child(
                div()
                    .id("tour-end")
                    .px_1p5()
                    .py_0p5()
                    .cursor_pointer()
                    .text_color(rgb(t.muted))
                    .on_click(cx.listener(|this, _, _, cx| {
                        welcome_view::end_tour();
                        this.tour_paused = None;
                        cx.notify();
                    }))
                    .child("×"),
            )
    }

    fn render_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let panel = self.panel.as_ref()?;
        let setting: Option<AnyElement> = match &panel.mode {
            PanelMode::Actions => None,
            PanelMode::Hotkey(_, Some(first)) => Some(panel_editor(
                first_step(first).into_any_element(),
                SECOND_STEP_HELP,
                panel.error.clone(),
                "Cancel",
                "esc",
            )),
            PanelMode::Hotkey(_, None) => Some(panel_editor(
                "Press the keys…".into_any_element(),
                "They will work in any app. If nothing happens, another app already uses them.",
                panel.error.clone(),
                "Cancel",
                "esc",
            )),
            PanelMode::Rename(input) => Some(panel_editor(
                input.clone().into_any_element(),
                "Its hotkey and short name stay with it.",
                panel.error.clone(),
                "Save",
                "enter",
            )),
            PanelMode::Name(input) => Some(panel_editor(
                input.clone().into_any_element(),
                "Type it in Lamhix and this comes first. Leave it empty to remove it.",
                panel.error.clone(),
                "Save",
                "enter",
            )),
        };
        // A long list still has to fit the window.
        let row_height = if panel.actions.len() > 9 { 28. } else { 34. };
        let rows = panel
            .actions
            .iter()
            .enumerate()
            .map(|(ix, (label, action))| {
                let asking = action
                    .warning()
                    .filter(|_| panel.armed && ix == panel.selected);
                div()
                    .id(("action", ix))
                    .h(px(row_height))
                    .px_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|row| row.bg(rgba(theme::get().hover)))
                    .when(ix == panel.selected, |row| {
                        row.bg(rgba(theme::get().selected))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if let Some(panel) = &mut this.panel
                            && panel.selected != ix
                        {
                            panel.selected = ix;
                            panel.armed = false;
                        }
                        this.confirm(&Confirm, window, cx);
                    }))
                    .when(asking.is_some(), |row| {
                        row.text_color(rgb(theme::get().warn))
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(asking.map_or(label.clone(), str::to_string)),
                    )
                    .when(ix == 0, |row| row.child(keycap("enter")))
            });
        let card = div()
            .id("action-panel")
            // Clicks and hovering stay in it, and don't reach the row below.
            .occlude()
            .w(px(280.))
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
                    .truncate()
                    .text_xs()
                    .text_color(rgb(theme::get().muted))
                    .child(panel.item.title.clone()),
            )
            // The editor takes the place of the list.
            .when(setting.is_none(), |card| card.children(rows))
            .children(setting)
            // A click outside closes it, and only closes it (like a menu).
            .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                if this.close_panel(window, cx) {
                    cx.stop_propagation();
                }
            }));
        Some(match panel.at {
            // Drawn above everything, next to the pointer, kept inside the window.
            Some(at) => deferred(
                anchored()
                    .position(at)
                    .snap_to_window_with_margin(px(8.))
                    .child(card),
            )
            .with_priority(1)
            .into_any_element(),
            None => div()
                .absolute()
                .right(px(12.))
                .bottom(px(8.))
                .child(card)
                .into_any_element(),
        })
    }
}

/// The panel while it takes a hotkey or a short name.
fn panel_editor(
    field: AnyElement,
    help: &'static str,
    error: Option<String>,
    done: &'static str,
    key: &'static str,
) -> AnyElement {
    let t = theme::get();
    div()
        .px_3()
        .pb_2()
        .flex()
        .flex_col()
        .gap_2()
        .child(
            div()
                .h(px(34.))
                .px_2p5()
                .flex()
                .items_center()
                .rounded(px(8.))
                .border_1()
                .border_color(rgb(t.accent))
                .text_color(rgb(t.accent))
                .child(div().flex_1().child(field)),
        )
        .child(match error {
            Some(error) => div().text_xs().text_color(rgb(t.warn)).child(error),
            None => div().text_xs().text_color(rgb(t.muted)).child(help),
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap_1p5()
                .text_xs()
                .text_color(rgb(t.muted))
                .child(done)
                .child(keycap(key)),
        )
        .into_any_element()
}

fn input_colours() -> [gpui::Hsla; 3] {
    let t = theme::get();
    [
        rgb(t.muted).into(),
        rgb(t.accent).into(),
        rgba(t.selection).into(),
    ]
}

/// Turn sorted char positions into merged byte ranges of `text`.
fn char_ranges_to_byte_ranges(text: &str, chars: &[u32]) -> Vec<Range<usize>> {
    let mut wanted = chars.iter().peekable();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (char_ix, (byte_ix, ch)) in text.char_indices().enumerate() {
        if wanted.peek() != Some(&&(char_ix as u32)) {
            continue;
        }
        wanted.next();
        let end = byte_ix + ch.len_utf8();
        match ranges.last_mut() {
            Some(last) if last.end == byte_ix => last.end = end,
            _ => ranges.push(byte_ix..end),
        }
    }
    ranges
}

fn letter_tile(name: &str) -> impl IntoElement + use<> {
    let initial: SharedString = name
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default()
        .into();
    div()
        .size(px(ICON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(rgb(theme::get().tile))
        .text_color(rgb(theme::get().accent))
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .child(initial)
}

fn glyph_tile(text: String) -> impl IntoElement {
    div()
        .size(px(ICON_SIZE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(rgb(theme::get().tile))
        .text_color(rgb(theme::get().accent))
        .text_size(px(17.))
        .child(text)
}

pub(crate) fn keycap(label: impl Into<SharedString>) -> impl IntoElement {
    div()
        .flex_none()
        .min_w(px(20.))
        .h(px(20.))
        .px_1p5()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .border_1()
        .border_color(rgba(theme::get().border))
        .bg(rgba(theme::get().keycap))
        .text_xs()
        .text_color(rgb(theme::get().muted))
        .child(label.into())
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// The mode a prefix switched on, shown as a chip in the search field.
fn mode_label(query: &str) -> Option<&'static str> {
    use lamhix_core::{
        bookmarks, clipboard, emoji, files, open_windows, processes, projects, snippets,
    };
    let query = query.trim_start();
    // "حافظة ": a language's word for "clip".
    let words = &lamhix_core::lang::get().words.clipboard;
    if lamhix_core::lang::after_word(query, &[], words).is_some() {
        return Some("Clipboard");
    }
    if files::folders_query(query).is_some() {
        return Some("Folders");
    }
    [
        (clipboard::PREFIX, "Clipboard"),
        (open_windows::PREFIX, "Windows"),
        (files::PREFIX, "Files"),
        (files::FOLDERS_PREFIX, "Folders"),
        (bookmarks::PREFIX, "Bookmarks"),
        (emoji::PREFIX, "Emoji"),
        (snippets::PREFIX, "Snippets"),
        (projects::PREFIX, "Projects"),
        (processes::KILL_PREFIX, "Processes"),
        (processes::PORT_PREFIX, "Ports"),
    ]
    .into_iter()
    .find(|(prefix, _)| query.starts_with(prefix))
    .map(|(_, label)| label)
}

/// "open" → "Open".
fn title_case(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

impl Launcher {
    /// Above the clipboard history: this computer, and each paired one.
    fn render_lists(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let devices = self.clip_lists(cx);
        if devices.is_empty() {
            return None;
        }
        let t = theme::get();
        let tab = |ix: usize, name: String, connected: bool, id: Option<String>, here: bool| {
            div()
                .id(("clip-list", ix))
                .h(px(26.))
                .max_w(px(220.))
                .px_2p5()
                .flex()
                .items_center()
                .gap_1p5()
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(rgb(if here { t.text } else { t.muted }))
                .when(here, |tab| tab.bg(rgba(t.selected)))
                .when(!here, |tab| tab.hover(|tab| tab.bg(rgba(t.hover))))
                .on_click(cx.listener(move |this, _, _, cx| this.show_list(id.clone(), cx)))
                .when(ix > 0, |tab| {
                    // Lit while it is connected.
                    let colour = if connected { t.fast } else { t.faint };
                    tab.child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(colour)),
                    )
                })
                .child(div().truncate().child(name))
        };
        let mut tabs = vec![tab(
            0,
            "This computer".into(),
            true,
            None,
            self.device.is_none(),
        )];
        for (ix, device) in devices.into_iter().enumerate() {
            let here = self.device.as_ref() == Some(&device.id);
            tabs.push(tab(
                ix + 1,
                device.name,
                device.connected,
                Some(device.id),
                here,
            ));
        }
        Some(
            div()
                .h(px(38.))
                .flex_none()
                .px_3()
                .flex()
                .items_center()
                .gap_1()
                .border_b_1()
                .border_color(rgba(t.divider))
                .text_xs()
                .children(tabs)
                .child(div().flex_1())
                .child(keycap("Tab"))
                .into_any_element(),
        )
    }

    /// What an empty list means.
    fn nothing_to_show(&self, query: &str, cx: &App) -> String {
        if self.apps.is_empty() {
            return "Looking for apps…".into();
        }
        let device = crate::devices::paired(cx)
            .into_iter()
            .find(|device| Some(&device.id) == self.device.as_ref());
        match device {
            Some(device)
                if clipboard::is_mode(query)
                    && crate::devices::clips(&device.id, cx).is_empty() =>
            {
                format!("Nothing copied on {} yet", device.name)
            }
            _ => "No results".into(),
        }
    }

    /// The selected copy in full, beside the clipboard history's list.
    fn render_preview(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let id = self.items.get(self.selected)?.id.clone();
        let clip = crate::clipboard_watch::clips(cx)
            .iter()
            .find(|clip| clip.id() == id)
            .or_else(|| crate::devices::clip(&id, cx))?
            .clone();
        let t = theme::get();
        let body: AnyElement = if let Some(path) = clip.image.as_ref().and_then(ClipImage::preview)
        {
            if !self.previews.contains(&path) {
                self.previews.push_back(path.clone());
                if self.previews.len() > MAX_PREVIEWS
                    && let Some(old) = self.previews.pop_front()
                {
                    let old = gpui::Resource::Path(old.into());
                    self.pictures
                        .update(cx, |pictures, cx| pictures.remove(&old, window, cx));
                }
            }
            div()
                .size_full()
                .p_3()
                .child(
                    img(path)
                        .size_full()
                        .object_fit(gpui::ObjectFit::ScaleDown)
                        .image_cache(&self.pictures),
                )
                .into_any_element()
        } else if !clip.files.is_empty() {
            let count = clip.remote.as_ref().map_or(clip.files.len(), |r| r.count);
            let more = count.saturating_sub(clip.files.len().min(MAX_PREVIEW_FILES));
            div()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .children(clip.files.iter().take(MAX_PREVIEW_FILES).map(|file| {
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .truncate()
                                .child(clipboard::file_name(file).to_string()),
                        )
                        .child(
                            div()
                                .truncate()
                                .text_xs()
                                .text_color(rgb(t.muted))
                                .child(clipboard::folder(file).to_string()),
                        )
                }))
                .when(more > 0, |list| {
                    list.child(
                        div()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(format!("and {more} more")),
                    )
                })
                .when(clip.remote.is_some(), |list| {
                    list.child(
                        div()
                            .pt_2()
                            .text_xs()
                            .text_color(rgb(t.muted))
                            .child(STILL_THERE),
                    )
                })
                .into_any_element()
        } else {
            let mut text: String = clip.text.chars().take(MAX_PREVIEW_CHARS).collect();
            if text.len() < clip.text.len() {
                text.push('…');
            }
            div().p_4().child(text).into_any_element()
        };
        let pinned = if clip.pinned { " · pinned" } else { "" };
        Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .border_l_1()
                .border_color(rgba(t.divider))
                .child(
                    div()
                        // Its own per clip, so each starts from the top.
                        .id(SharedString::from(id))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(body),
                )
                .child(
                    div()
                        .px_4()
                        .py_2()
                        .border_t_1()
                        .border_color(rgba(t.divider))
                        .text_xs()
                        .text_color(rgb(t.muted))
                        .child(format!(
                            "{} · {}{pinned}",
                            clip.size(),
                            clip.copied(now_secs())
                        )),
                )
                .into_any_element(),
        )
    }
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let preview = self.render_preview(window, cx);
        let count = self.row_count();
        let query = self.input.read(cx).text().to_owned();
        let list = if count == 0 {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_3()
                .child(div().opacity(0.5).child(mark(48.)))
                .child(
                    div()
                        .text_color(rgb(theme::get().muted))
                        .child(self.nothing_to_show(&query, cx)),
                )
                .into_any_element()
        } else {
            uniform_list(
                "results",
                count,
                cx.processor(|this, range: Range<usize>, window, cx| {
                    let query = this.input.read(cx).text().to_owned();
                    range
                        .map(|ix| this.render_row(ix, &query, window.scale_factor(), cx))
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .px_2()
            .py_1p5()
            .into_any_element()
        };

        let speed = self.last_open.map(|elapsed| {
            div()
                .text_color(rgb(theme::get().fast))
                .child(format!("{} ms", elapsed.as_millis()))
        });
        let primary = self
            .items
            .get(self.selected)
            .map(|item| title_case(item.action.verb()));
        let mode = self
            .output
            .clone()
            .or_else(|| mode_label(&query).map(Into::into))
            .map(|label| {
                div()
                    .flex_none()
                    .px_2()
                    .py_0p5()
                    .rounded(px(6.))
                    .bg(rgba(theme::get().selected))
                    .border_1()
                    .border_color(rgba(theme::get().selected_border))
                    .text_xs()
                    .text_color(rgb(theme::get().accent))
                    .child(label)
            });

        let header = div()
            .h(px(60.))
            .px_4()
            .flex()
            .items_center()
            .gap_3()
            .child(
                // Vector, drawn at the screen's resolution (an img would be a bitmap).
                svg()
                    .path(crate::assets::SEARCH_ICON)
                    .size(px(20.))
                    .flex_none()
                    .text_color(rgb(theme::get().muted)),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(px(19.))
                    .line_height(px(28.))
                    .child(self.input.clone()),
            )
            .children(mode)
            .child(
                div()
                    .id("open-settings")
                    .size(px(30.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|button| button.bg(rgba(theme::get().hover)))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_settings(None, window, cx)),
                    )
                    .child(
                        svg()
                            .path(crate::assets::SETTINGS_ICON)
                            .size(px(18.))
                            .text_color(rgb(theme::get().faint)),
                    ),
            );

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
                    .child(mark(26.))
                    .child(div().text_color(rgb(theme::get().text)).child("Lamhix"))
                    .children(speed)
                    .children(self.tour_paused.map(|step| self.render_tour_chip(step, cx))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .children(primary.map(|label| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(div().text_color(rgb(theme::get().text)).child(label))
                            .child(keycap("enter"))
                    }))
                    .child(div().w(px(1.)).h(px(14.)).bg(rgba(theme::get().border)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child("Actions")
                            .child(keycap(ACTIONS_KEY)),
                    ),
            );

        let root = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::next_list))
            .on_action(cx.listener(Self::prev_list))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::rescan))
            .on_action(cx.listener(Self::toggle_actions))
            .on_action(cx.listener(|this, _: &OpenSettings, window, cx| {
                if this.settings.is_none() {
                    this.open_settings(None, window, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Quick1, w, cx| this.launch(0, w, cx)))
            .on_action(cx.listener(|this, _: &Quick2, w, cx| this.launch(1, w, cx)))
            .on_action(cx.listener(|this, _: &Quick3, w, cx| this.launch(2, w, cx)))
            .on_action(cx.listener(|this, _: &Quick4, w, cx| this.launch(3, w, cx)))
            .on_action(cx.listener(|this, _: &Quick5, w, cx| this.launch(4, w, cx)))
            .on_action(cx.listener(|this, _: &Quick6, w, cx| this.launch(5, w, cx)))
            .on_action(cx.listener(|this, _: &Quick7, w, cx| this.launch(6, w, cx)))
            .on_action(cx.listener(|this, _: &Quick8, w, cx| this.launch(7, w, cx)))
            .on_action(cx.listener(|this, _: &Quick9, w, cx| this.launch(8, w, cx)))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(px(14.))
            .border_1()
            .border_color(rgba(theme::get().border))
            .bg(rgba(theme::get().panel))
            .text_color(rgb(theme::get().text))
            .text_sm();
        let root = match (&self.intro, &self.settings) {
            (Some((intro, _)), _) => root.child(intro.clone()),
            (None, Some((settings, _))) => root.child(settings.clone()),
            (None, None) => root
                .child(header)
                .child(div().h(px(1.)).bg(rgba(theme::get().divider)))
                .children(self.render_lists(cx))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .when(preview.is_some(), |list| {
                                    list.w(px(CLIP_LIST_WIDTH)).flex_none()
                                })
                                .when(preview.is_none(), |list| list.flex_1())
                                .child(list),
                        )
                        .children(preview)
                        .children(self.render_panel(cx)),
                )
                .child(footer),
        };
        root.with_animation(
            ElementId::NamedInteger("open".into(), self.shown),
            Animation::new(OPEN_ANIMATION).with_easing(ease_out_quint()),
            |panel, t| panel.opacity(0.35 + 0.65 * t),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::char_ranges_to_byte_ranges;

    #[test]
    fn merges_adjacent_matches_into_byte_ranges() {
        assert_eq!(
            char_ranges_to_byte_ranges("Visual Studio Code", &[0, 1, 7, 14]),
            vec![0..2, 7..8, 14..15]
        );
        // Multi-byte characters: "é" is two bytes.
        assert_eq!(char_ranges_to_byte_ranges("Café", &[3]), vec![3..5]);
        assert!(char_ranges_to_byte_ranges("abc", &[]).is_empty());
    }
}
