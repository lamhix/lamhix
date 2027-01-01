use gpui::{
    AnyElement, Context, Focusable as _, FontWeight, SharedString, Window, div, prelude::*, px,
    rgb, rgba,
};

use super::Launcher;
use super::view::{keycap, mark};
use crate::theme;
use crate::updater::{self, State};

const BAR: f32 = 320.;

impl Launcher {
    pub(super) fn open_updates(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.take().is_some() {
            self.fit(window, cx);
        }
        self.close_chat(cx);
        self.close_conversion(window, cx);
        self.leave_text(cx);
        self.panel = None;
        self.armed = None;
        self.output = None;
        self.updates = true;
        self.input.update(cx, |input, cx| input.clear(cx));
        window.focus(&self.input.focus_handle(cx), cx);
        log::info!("updates opened");
        cx.notify();
    }

    pub(super) fn close_updates(&mut self, cx: &mut Context<Self>) -> bool {
        if !std::mem::take(&mut self.updates) {
            return false;
        }
        self.refresh(cx);
        true
    }

    pub(super) fn updates_label(&self) -> Option<SharedString> {
        self.updates.then(|| "Updates".into())
    }

    pub(super) fn updates_verb(&self, cx: &gpui::App) -> Option<&'static str> {
        self.updates.then(|| updater::state(cx).verb()).flatten()
    }

    pub(super) fn confirm_updates(&mut self, cx: &mut Context<Self>) -> bool {
        if self.updates {
            updater::go_on(cx);
        }
        self.updates
    }

    pub(super) fn render_update_chip(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let t = theme::get();
        let text = updater::state(cx).in_short().filter(|_| !self.updates)?;
        Some(
            div()
                .id("update-chip")
                .px_2()
                .py_0p5()
                .rounded(px(6.))
                .border_1()
                .border_color(rgba(t.selected_border))
                .bg(rgba(t.selected))
                .text_color(rgb(t.accent))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, window, cx| this.open_updates(window, cx)))
                .child(text)
                .into_any_element(),
        )
    }

    pub(super) fn render_updates(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.updates {
            return None;
        }
        let t = theme::get();
        let state = updater::state(cx);
        let sign = match state {
            State::Latest => Some(("✓", t.fast)),
            State::Failed { .. } => Some(("!", t.warn)),
            _ => None,
        };
        let sign = match sign {
            Some((sign, colour)) => div()
                .size(px(52.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(rgb(colour))
                .text_size(px(26.))
                .text_color(rgb(colour))
                .child(sign)
                .into_any_element(),
            None => mark(52.).into_any_element(),
        };
        let bar = state.part().map(|part| {
            div()
                .w(px(BAR))
                .h(px(8.))
                .rounded_full()
                .bg(rgba(t.keycap))
                .border_1()
                .border_color(rgba(t.border))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(part))
                        .rounded_full()
                        .bg(rgb(t.accent)),
                )
        });
        let button = state.verb().map(|verb| {
            div()
                .id("update-go-on")
                .px_3()
                .py_1()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(8.))
                .border_1()
                .border_color(rgba(t.selected_border))
                .bg(rgba(t.selected))
                .text_color(rgb(t.accent))
                .cursor_pointer()
                .on_click(cx.listener(|_, _, _, cx| updater::go_on(cx)))
                .child(verb)
                .child(keycap("enter"))
        });
        Some(
            div()
                .flex_1()
                .px_8()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap_4()
                .child(sign)
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(state.title()),
                        )
                        .child(
                            div()
                                .max_w(px(460.))
                                .text_center()
                                .text_color(rgb(t.muted))
                                .child(state.detail()),
                        ),
                )
                .children(bar)
                .children(button)
                .into_any_element(),
        )
    }
}
