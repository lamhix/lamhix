//! The launcher window: a search field over a ranked list of apps.

use std::sync::Arc;
use std::time::Instant;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, Global, KeyBinding,
    ScrollStrategy, SharedString, Subscription, UniformListScrollHandle, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, actions,
    div, prelude::*, px, rgb, rgba, size, uniform_list,
};
use lamhix_core::{AppEntry, Searcher, now_secs};

use crate::catalog::{self, Catalog};
use crate::text_input::{InputEdited, TextInput, primary};

actions!(launcher, [SelectNext, SelectPrev, Confirm, Dismiss, Quit]);

const CONTEXT: &str = "Launcher";
const WIDTH: f32 = 680.;
const HEIGHT: f32 = 440.;
const ROW_HEIGHT: f32 = 44.;

mod colors {
    pub const PANEL: u32 = 0x15161cff;
    pub const BORDER: u32 = 0x2b2d3a;
    pub const TEXT: u32 = 0xe8e9f0;
    pub const MUTED: u32 = 0x8a8ca3;
    pub const ACCENT: u32 = 0x8ab4ff;
    pub const SELECTED: u32 = 0x8ab4ff24;
    pub const SELECTION: u32 = 0x8ab4ff55;
    pub const TILE: u32 = 0x262836;
}

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("down", SelectNext, Some(CONTEXT)),
        KeyBinding::new("ctrl-n", SelectNext, Some(CONTEXT)),
        KeyBinding::new("tab", SelectNext, Some(CONTEXT)),
        KeyBinding::new("up", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("ctrl-p", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("shift-tab", SelectPrev, Some(CONTEXT)),
        KeyBinding::new("enter", Confirm, Some(CONTEXT)),
        KeyBinding::new("escape", Dismiss, Some(CONTEXT)),
        KeyBinding::new(primary!("q"), Quit, None),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// Tracks the open launcher window, if any, so the hotkey can toggle it.
#[derive(Default)]
struct LauncherWindow {
    handle: Option<WindowHandle<Launcher>>,
    opening: bool,
}
impl Global for LauncherWindow {}

/// Show the launcher, or hide it if it is already showing. `requested_at` is when the user
/// asked (the hotkey press), used to log hotkey-to-first-frame latency.
pub fn toggle(requested_at: Instant, cx: &mut App) {
    let state = cx.default_global::<LauncherWindow>();
    if state.opening {
        return;
    }
    if let Some(handle) = state.handle.take()
        && handle
            .update(cx, |_, window, _| window.remove_window())
            .is_ok()
    {
        return;
    }
    open(requested_at, cx);
}

fn open(requested_at: Instant, cx: &mut App) {
    let mut bounds = Bounds::centered(None, size(px(WIDTH), px(HEIGHT)), cx);
    // Sit a little above centre, like other launchers.
    bounds.origin.y = (bounds.origin.y - px(HEIGHT * 0.25)).max(px(0.));

    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        app_id: Some("lamhix".into()),
        ..Default::default()
    };

    cx.default_global::<LauncherWindow>().opening = true;
    let opening = cx.open_window(options, move |window, cx| {
        cx.new(|cx| Launcher::new(requested_at, window, cx))
    });
    cx.spawn(async move |cx| {
        let result = opening.await;
        cx.update(|cx| {
            let state = cx.default_global::<LauncherWindow>();
            state.opening = false;
            match result {
                Ok(handle) => {
                    state.handle = Some(handle);
                    cx.activate(true);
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
    /// Snapshot of the app list the current `results` index into.
    apps: Arc<Vec<AppEntry>>,
    results: Vec<usize>,
    selected: usize,
    scroll: UniformListScrollHandle,
    /// Set once the window has been active, so the deactivation that can happen while it is
    /// still being created does not close it.
    was_active: bool,
    _subscriptions: Vec<Subscription>,
}

impl Launcher {
    fn new(requested_at: Instant, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            TextInput::new(
                "Search apps…",
                rgb(colors::MUTED).into(),
                rgb(colors::ACCENT).into(),
                rgba(colors::SELECTION).into(),
                cx,
            )
        });
        let catalog = catalog::get(cx);
        let subscriptions = vec![
            cx.subscribe(&input, |this, _, _: &InputEdited, cx| this.refresh(cx)),
            cx.observe(&catalog, |this, _, cx| this.refresh(cx)),
            cx.observe_window_activation(window, |this, window, _cx| {
                if window.is_window_active() {
                    this.was_active = true;
                } else if this.was_active {
                    window.remove_window();
                }
            }),
        ];
        window.focus(&input.focus_handle(cx), cx);
        window.on_next_frame(move |_, _| {
            log::info!("hotkey -> first frame: {:?}", requested_at.elapsed());
        });

        let mut this = Self {
            focus_handle: cx.focus_handle(),
            input,
            catalog,
            searcher: Searcher::default(),
            apps: Arc::default(),
            results: Vec::new(),
            selected: 0,
            scroll: UniformListScrollHandle::new(),
            was_active: false,
            _subscriptions: subscriptions,
        };
        this.refresh(cx);
        this
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        let query = self.input.read(cx).text().to_owned();
        let catalog = self.catalog.read(cx);
        self.apps = catalog.apps.clone();
        self.results = self
            .searcher
            .rank(&query, &self.apps, &catalog.frecency, now_secs());
        self.selected = 0;
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        if !self.results.is_empty() {
            self.selected = (self.selected + 1) % self.results.len();
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        if !self.results.is_empty() {
            self.selected = self
                .selected
                .checked_sub(1)
                .unwrap_or(self.results.len() - 1);
            self.scroll
                .scroll_to_item(self.selected, ScrollStrategy::Nearest);
            cx.notify();
        }
    }

    fn confirm(&mut self, _: &Confirm, window: &mut Window, cx: &mut Context<Self>) {
        let Some(app) = self
            .results
            .get(self.selected)
            .map(|&i| self.apps[i].clone())
        else {
            return;
        };
        match lamhix_core::launch(&app) {
            Ok(()) => {
                log::info!("launched {}", app.name);
                self.catalog
                    .update(cx, |catalog, _| catalog.record_launch(&app.id));
            }
            Err(err) => log::error!("could not launch {}: {err:#}", app.name),
        }
        window.remove_window();
    }

    fn dismiss(&mut self, _: &Dismiss, window: &mut Window, _: &mut Context<Self>) {
        window.remove_window();
    }

    fn render_row(&self, ix: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let app = &self.apps[self.results[ix]];
        let name: SharedString = app.name.clone().into();
        let initial: SharedString = name
            .chars()
            .next()
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_default()
            .into();
        let selected = ix == self.selected;
        div()
            .id(ix)
            .h(px(ROW_HEIGHT))
            .w_full()
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .rounded_lg()
            .cursor_pointer()
            .when(selected, |row| row.bg(rgba(colors::SELECTED)))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = ix;
                this.confirm(&Confirm, window, cx);
            }))
            .child(
                div()
                    .size(px(26.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_md()
                    .bg(rgb(colors::TILE))
                    .text_color(rgb(colors::ACCENT))
                    .text_sm()
                    .child(initial),
            )
            .child(div().flex_1().truncate().child(name))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(colors::MUTED))
                    .child("Application"),
            )
    }
}

impl Focusable for Launcher {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Launcher {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let count = self.results.len();
        let list = if count == 0 {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(colors::MUTED))
                .child(if self.apps.is_empty() {
                    "Looking for apps…"
                } else {
                    "No matches"
                })
                .into_any_element()
        } else {
            uniform_list(
                "results",
                count,
                cx.processor(|this, range: std::ops::Range<usize>, _window, cx| {
                    range.map(|ix| this.render_row(ix, cx)).collect()
                }),
            )
            .track_scroll(&self.scroll)
            .flex_1()
            .p_2()
            .into_any_element()
        };

        div()
            .key_context(CONTEXT)
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_xl()
            .border_1()
            .border_color(rgb(colors::BORDER))
            .bg(rgba(colors::PANEL))
            .text_color(rgb(colors::TEXT))
            .text_sm()
            .child(
                div()
                    .px_4()
                    .py_3()
                    .text_size(px(20.))
                    .line_height(px(28.))
                    .child(self.input.clone()),
            )
            .child(div().h(px(1.)).bg(rgb(colors::BORDER)))
            .child(list)
            .child(
                div()
                    .px_4()
                    .py_2()
                    .flex()
                    .justify_between()
                    .border_t_1()
                    .border_color(rgb(colors::BORDER))
                    .text_xs()
                    .text_color(rgb(colors::MUTED))
                    .child(format!("{count} results"))
                    .child("↵ open   ↑↓ move   esc close"),
            )
    }
}
