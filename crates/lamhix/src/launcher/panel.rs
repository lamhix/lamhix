//! The action panel (Ctrl+K / Cmd+K), also while it takes a hotkey or a name.

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, Pixels, Point, ScrollHandle,
    ScrollStrategy, Subscription, Window, anchored, deferred, div, prelude::*, px, rgb, rgba,
};
use lamhix_core::preferences as prefs;
use lamhix_core::shortcuts::Shortcuts;
use lamhix_core::{Action, Item, workspaces};

use super::view::keycap;
use super::{Confirm, Launcher, ToggleActions, item_title};
use crate::hotkey::Recorded;
use crate::native;
use crate::settings_view::{SECOND_STEP_HELP, first_step};
use crate::text_input::TextInput;
use crate::theme;

/// What the action panel is showing.
pub(super) enum PanelMode {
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
pub(super) struct ActionPanel {
    pub(super) item: Item,
    pub(super) actions: Vec<(String, Action)>,
    pub(super) mode: PanelMode,
    /// Why the last key press or name was turned down.
    pub(super) error: Option<String>,
    pub(super) selected: usize,
    /// The selected action asks first, and got its first Enter.
    pub(super) armed: bool,
    /// Where it was right-clicked (window coordinates); `None` for Ctrl+K / Cmd+K, which
    /// opens it at the bottom right.
    pub(super) at: Option<Point<Pixels>>,
    pub(super) scroll: ScrollHandle,
}

impl ActionPanel {
    pub(super) fn new(item: Item, actions: Vec<(String, Action)>, mode: PanelMode) -> Self {
        Self {
            item,
            actions,
            mode,
            error: None,
            selected: 0,
            armed: false,
            at: None,
            scroll: ScrollHandle::new(),
        }
    }

    /// Go to another action, `by` rows from this one.
    pub(super) fn step(&mut self, by: isize) {
        let count = self.actions.len().max(1) as isize;
        self.selected = (self.selected as isize + by).rem_euclid(count) as usize;
        self.armed = false;
        self.scroll.scroll_to_item(self.selected);
    }
}

impl Launcher {
    /// Close the action panel; false if it wasn't open.
    pub(super) fn close_panel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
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
    pub(super) fn record_hotkey(
        &mut self,
        item: Item,
        first: Option<String>,
        cx: &mut Context<Self>,
    ) {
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
        self.panel = Some(ActionPanel::new(
            item,
            Vec::new(),
            PanelMode::Hotkey(recording, first),
        ));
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
    pub(super) fn edit_name(&mut self, item: Item, window: &mut Window, cx: &mut Context<Self>) {
        let current = crate::config::get(cx).short_names.get(&item.id).cloned();
        let name = cx.new(|cx| {
            let mut input = TextInput::new("for example: v", input_colours, cx);
            input.set_text(current.as_deref().unwrap_or_default(), cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        self.panel = Some(ActionPanel::new(item, Vec::new(), PanelMode::Name(name)));
        cx.notify();
    }

    /// Save the short name being typed (an empty one removes it).
    pub(super) fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
    pub(super) fn save_workspace(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
    pub(super) fn edit_workspace_name(
        &mut self,
        item: Item,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = cx.new(|cx| {
            let mut input = TextInput::new("for example: work", input_colours, cx);
            input.set_text(&item.title, cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        self.panel = Some(ActionPanel::new(item, Vec::new(), PanelMode::Rename(name)));
        cx.notify();
    }

    pub(super) fn rename_workspace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn toggle_actions(
        &mut self,
        _: &ToggleActions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.is_some() {
            return;
        }
        if self.close_panel(window, cx) {
        } else if self.conversion.is_some() {
            self.open_conversion_panel(cx);
        } else if self.chat.is_some() {
            self.open_chat_panel(cx);
        } else {
            self.open_panel(self.selected, None, cx);
        }
        cx.notify();
    }

    /// The action panel for row `ix`, at a right-click's position or the usual corner.
    pub(super) fn open_panel(
        &mut self,
        ix: usize,
        at: Option<Point<Pixels>>,
        cx: &mut Context<Self>,
    ) {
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
        let has_ai = settings.ai_provider().is_some();
        let mut actions =
            lamhix_core::actions::for_item(&item, frecency, shortcuts, &state, has_ai);
        // After what is chosen without looking: a copy's second action copies it again.
        let place = match &item.action {
            Action::PasteClip(_) => 2.min(actions.len()),
            _ => 1,
        };
        if has_ai && let Some(more) = lamhix_core::ai::commands::action_for(&item) {
            actions.insert(place, more);
        }
        if let Action::Task(id, _) = item.action
            && let Some(task) = crate::tasks::list(cx).iter().find(|task| task.id == id)
        {
            actions.extend(task.actions(lamhix_core::now_secs() as i64));
        }
        if let Some(more) = lamhix_core::convert::action_for(&item) {
            actions.insert(place, more);
        }
        self.panel = Some(ActionPanel {
            at,
            ..ActionPanel::new(item, actions, PanelMode::Actions)
        });
        cx.notify();
    }

    pub(super) fn render_panel(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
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
                match panel.item.id.as_str() {
                    super::chat::THIS_CHAT => "Leave it empty for the name it had by itself.",
                    _ => "Its hotkey and short name stay with it.",
                },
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
                    .flex_none()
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
            .when(setting.is_none(), |card| {
                card.child(
                    div()
                        .id("actions")
                        .max_h(px(300.))
                        .overflow_y_scroll()
                        .track_scroll(&panel.scroll)
                        .flex()
                        .flex_col()
                        .children(rows),
                )
            })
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

pub(super) fn input_colours() -> [gpui::Hsla; 3] {
    let t = theme::get();
    [
        rgb(t.muted).into(),
        rgb(t.accent).into(),
        rgba(t.selection).into(),
    ]
}
