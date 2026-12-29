//! What the window looks like around the rows.

use std::ops::Range;

use gpui::{
    Animation, AnimationExt as _, App, Context, Div, ElementId, SharedString, Stateful, Window,
    div, ease_out_quint, prelude::*, px, rgb, rgba, svg, uniform_list,
};
use lamhix_core::clipboard;

use super::clips::CLIP_LIST_WIDTH;
use super::{
    ACTIONS_KEY, CONTEXT, ChatScreen, Launcher, OPEN_ANIMATION, OpenSettings, Quick1, Quick2,
    Quick3, Quick4, Quick5, Quick6, Quick7, Quick8, Quick9, SCREEN_KEY, UNDO_KEYS,
};
use crate::theme;
use crate::welcome_view::{self, Page};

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
                        this.tour_paused = None;
                        cx.notify();
                    }))
                    .child("×"),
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
}

impl Render for Launcher {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rest = self.completion(cx);
        self.input.update(cx, |input, _| input.set_completion(rest));
        let preview = self.render_preview(window, cx);
        let count = self.row_count();
        let query = self.input.read(cx).text().to_owned();
        let instead = self.render_chat(cx).or_else(|| self.render_conversion(cx));
        let list = if let Some(instead) = instead {
            instead
        } else if count == 0 {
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
        let verb = self.chat_verb(cx).or_else(|| self.conversion_verb(cx));
        let primary = match verb {
            Some(verb) => Some(verb.to_string()),
            None if self.on_text.is_some() => Some("Run on selection".into()),
            None => primary,
        };
        let mode = self
            .chat_label(cx)
            .or_else(|| self.conversion_label())
            .or_else(|| self.on_text.as_ref().map(|_| "Selected text".into()))
            .or_else(|| self.output.clone())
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
            .child(if self.is_on_a_page(cx) {
                // Its middle is where that of the magnifier is, so what is typed stays put.
                back_arrow("back")
                    .mx(px(-6.))
                    .on_click(cx.listener(|this, _, window, cx| this.go_back(window, cx)))
                    .into_any_element()
            } else {
                // Vector, drawn at the screen's resolution (an img would be a bitmap).
                svg()
                    .path(crate::assets::SEARCH_ICON)
                    .size(px(20.))
                    .flex_none()
                    .text_color(rgb(theme::get().muted))
                    .into_any_element()
            })
            .child(
                div()
                    .flex_1()
                    .text_size(px(19.))
                    .line_height(px(28.))
                    .child(self.input.clone()),
            )
            .children(mode)
            .when(!self.is_on_a_page(cx), |header| {
                header.child(
                    header_button("open-ai", crate::assets::AI_ICON)
                        .mr(px(-8.))
                        .on_click(cx.listener(|this, _, window, cx| this.open_ai(window, cx))),
                )
            })
            .child(
                header_button("open-settings", crate::assets::SETTINGS_ICON).on_click(
                    cx.listener(|this, _, window, cx| this.open_settings(None, window, cx)),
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
                    .when(self.left_chat(cx).is_some(), |footer| {
                        footer.child(
                            div()
                                .id("chat-screen")
                                .px_1p5()
                                .py_1()
                                .rounded(px(6.))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .hover(|button| button.bg(rgba(theme::get().hover)))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.chat_screen(&ChatScreen, window, cx)
                                }))
                                .child("Screen")
                                .child(keycap(SCREEN_KEY)),
                        )
                    })
                    .children(primary.map(|label| {
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(div().text_color(rgb(theme::get().text)).child(label))
                            .child(keycap("enter"))
                    }))
                    .when(crate::undo::is_here(self.shown_at, cx), |footer| {
                        footer.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child("Undo")
                                .child(keycap(UNDO_KEYS)),
                        )
                    })
                    .when(self.has_actions(cx), |footer| {
                        let line = div().w(px(1.)).h(px(14.)).bg(rgba(theme::get().border));
                        footer.child(line).child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child("Actions")
                                .child(keycap(ACTIONS_KEY)),
                        )
                    }),
            );

        let root = div()
            .key_context(match self.chat {
                Some(_) => "Launcher Chat",
                None => CONTEXT,
            })
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(Self::select_next))
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::next_list))
            .on_action(cx.listener(Self::prev_list))
            .on_action(cx.listener(Self::confirm))
            .on_action(cx.listener(Self::dismiss))
            .on_action(cx.listener(Self::rescan))
            .on_action(cx.listener(Self::choose_files))
            .on_action(cx.listener(Self::undo_here))
            .on_action(cx.listener(Self::toggle_actions))
            .on_action(cx.listener(Self::new_chat))
            .on_action(cx.listener(Self::find_chat))
            .on_action(cx.listener(Self::chat_screen))
            .capture_action(cx.listener(Self::paste_files))
            .capture_action(cx.listener(Self::copy_selected))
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
        #[cfg(target_os = "linux")]
        let root = {
            let mut root = root;
            crate::emoji_font::apply(root.text_style());
            root
        };
        let instead = match (&self.intro, &self.settings, &self.grid) {
            (Some((intro, _)), ..) => Some(intro.clone().into_any_element()),
            (_, Some((settings, _)), _) => Some(settings.clone().into_any_element()),
            (.., Some((grid, _))) => Some(grid.clone().into_any_element()),
            _ => None,
        };
        let root = match instead {
            Some(instead) => root.child(instead),
            None => root
                .child(header)
                .child(div().h(px(1.)).bg(rgba(theme::get().divider)))
                .children(self.render_lists(cx))
                .children(self.render_text())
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

/// The arrow at the top left of a page, back to where it was opened.
pub(crate) fn back_arrow(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|button| button.bg(rgba(theme::get().hover)))
        .child(
            svg()
                .path(crate::assets::BACK_ICON)
                .size(px(20.))
                .text_color(rgb(theme::get().muted)),
        )
}

/// The words of a button or a link. A "↗" at the end, for one that leaves Lamhix, is drawn: some
/// fonts on Linux make a coloured emoji of it.
pub(crate) fn link_text(text: impl Into<SharedString>, color: u32) -> gpui::Div {
    let text = text.into();
    let row = div().flex().items_center().gap_1().text_color(rgb(color));
    match text.strip_suffix(" ↗") {
        Some(words) => row.child(words.to_string()).child(
            svg()
                .path(crate::assets::LEAVE_ICON)
                .size(px(14.))
                .flex_none()
                .text_color(rgb(color)),
        ),
        None => row.child(text),
    }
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

/// The mode a prefix switched on, shown as a chip in the search field.
pub(super) fn mode_label(query: &str) -> Option<&'static str> {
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
        (lamhix_core::undo::PREFIX, "Undo"),
        (lamhix_core::tasks::PREFIX, "Schedule"),
        (lamhix_core::adjust::PREFIX, "Settings"),
    ]
    .into_iter()
    .find(|(prefix, _)| query.starts_with(prefix))
    .map(|(_, label)| label)
}

/// A picture to click at the right of the search field.
fn header_button(id: &'static str, icon: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(30.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|button| button.bg(rgba(theme::get().hover)))
        .child(
            svg()
                .path(icon)
                .size(px(18.))
                .text_color(rgb(theme::get().faint)),
        )
}

/// "open" → "Open".
fn title_case(word: &str) -> String {
    let mut chars = word.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}
