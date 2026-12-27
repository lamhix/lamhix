//! The conversation with the AI, in the place of the rows. The search field is where the
//! next thing is said.

use std::sync::OnceLock;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClipboardItem, Context, Entity, FontStyle,
    FontWeight, HighlightStyle, SharedString, StyledText, Window, div, point, prelude::*, px, rgb,
    rgba,
};
use lamhix_core::ai::Provider;
use lamhix_core::ai::markdown::{self, Block, Kind, Style};
use lamhix_core::commands::Command;
use lamhix_core::{Action, Glyph, Item};

use super::panel::{ActionPanel, PanelMode};
use super::{Launcher, PLACEHOLDER};
use crate::chat::{Chat, State};
use crate::theme;

/// The font for code. On Linux it is the one chosen for "monospace", a name that GPUI
/// doesn't look up itself.
fn code_font() -> SharedString {
    static FONT: OnceLock<SharedString> = OnceLock::new();
    let find = || {
        if cfg!(target_os = "macos") {
            return "Menlo".into();
        }
        if cfg!(windows) {
            return "Consolas".into();
        }
        let found = std::process::Command::new("fc-match")
            .args(["--format=%{family[0]}", "monospace"])
            .output();
        let name = found.map(|found| String::from_utf8_lossy(&found.stdout).into_owned());
        name.ok()
            .filter(|name| !name.is_empty())
            .map_or("DejaVu Sans Mono".into(), SharedString::from)
    };
    FONT.get_or_init(find).clone()
}

impl Launcher {
    pub(super) fn open_chat(&mut self, chat: Entity<Chat>, cx: &mut Context<Self>) {
        let watch = cx.observe(&chat, |_, _, cx| cx.notify());
        self.chat = Some((chat, watch));
        self.panel = None;
        self.armed = None;
        self.output = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder("Ask more…");
            input.clear(cx);
        });
        log::info!("conversation opened");
        cx.notify();
    }

    /// Back to the search field and its rows.
    pub(super) fn close_chat(&mut self, cx: &mut Context<Self>) {
        if self.chat.take().is_some() {
            self.input
                .update(cx, |input, _| input.set_placeholder(PLACEHOLDER));
            cx.notify();
        }
    }

    /// Esc: back to the search a question was typed in. A command on selected text came
    /// from another app; false, to go back there.
    pub(super) fn leave_chat(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((chat, _)) = &self.chat else {
            return false;
        };
        if chat.read(cx).command.is_some() {
            return false;
        }
        self.close_chat(cx);
        self.input.update(cx, |input, cx| input.clear(cx));
        self.refresh(cx);
        true
    }

    /// A row that goes on with the last conversation, where a new one is typed.
    pub(super) fn offer_last_chat(&mut self, query: &str, cx: &Context<Self>) {
        if query.trim() != lamhix_core::ai::PREFIX.trim() || !query.ends_with(' ') {
            return;
        }
        let Some(chat) = crate::chat::latest(cx) else {
            return;
        };
        if crate::config::get(cx).ai_provider().is_some() {
            let title = format!("Go on: {}", chat.read(cx).title());
            let item = Item::new("ai-last", title, Action::Ask(String::new()));
            self.items
                .push(item.kind("AI").glyph(Glyph::Text("✦".into())));
        }
    }

    pub(super) fn scroll_chat(&mut self, by: f32, cx: &mut Context<Self>) {
        if let Some((chat, _)) = &self.chat {
            let scroll = &chat.read(cx).scroll;
            let lowest = -scroll.max_offset().y;
            let y = (scroll.offset().y - px(64. * by)).clamp(lowest, px(0.));
            scroll.set_offset(point(px(0.), y));
            cx.notify();
        }
    }

    /// What Enter does now.
    pub(super) fn chat_verb(&self, cx: &App) -> Option<&'static str> {
        let chat = self.chat.as_ref()?.0.read(cx);
        Some(if chat.is_busy() {
            "Stop"
        } else if !self.input.read(cx).text().trim().is_empty() {
            "Ask"
        } else if chat.replacement().is_some() {
            "Replace"
        } else if chat.answer().is_some() {
            "Copy"
        } else {
            "Try again"
        })
    }

    pub(super) fn chat_label(&self, cx: &App) -> Option<SharedString> {
        let provider = self.chat.as_ref()?.0.read(cx).provider?;
        Some(match provider {
            Provider::ChatGpt => "Using ChatGPT plan".into(),
            other => other.title().into(),
        })
    }

    pub(super) fn confirm_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let chat = chat.clone();
        if chat.read(cx).is_busy() {
            chat.update(cx, |chat, cx| chat.stop(cx));
            return;
        }
        let text = self.input.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.input.update(cx, |input, cx| input.clear(cx));
            chat.update(cx, |chat, cx| chat.say(text, cx));
            return;
        }
        match chat_actions(chat.read(cx)).into_iter().next() {
            Some((_, action @ (Action::Replace(_) | Action::Copy(_)))) => {
                self.perform(answer_item(&action), action, window, cx)
            }
            _ => chat.update(cx, |chat, cx| chat.again(cx)),
        }
    }

    /// Ctrl+K / Cmd+K: what can be done with the answer.
    pub(super) fn open_chat_panel(&mut self, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let mut actions = chat_actions(chat.read(cx));
        actions.push((
            "New question".into(),
            Action::SetQuery(lamhix_core::ai::PREFIX.into()),
        ));
        actions.push((
            "Change who answers…".into(),
            Action::Run(Command::OpenSettings(Some("ai"))),
        ));
        self.panel = Some(ActionPanel {
            item: answer_item(&actions[0].1),
            actions,
            mode: PanelMode::Actions,
            error: None,
            selected: 0,
            armed: false,
            at: None,
        });
        cx.notify();
    }

    pub(super) fn render_chat(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat.as_ref()?.0.clone();
        let chat = chat.read(cx);
        let t = theme::get();
        let turns = chat.turns.iter().zip(&chat.drawn).enumerate();
        let turns = turns.map(|(ix, (turn, blocks))| {
            if !turn.mine {
                return div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(
                        blocks
                            .iter()
                            .enumerate()
                            .map(|(at, block)| render_block((ix << 16) + at, block)),
                    )
                    .into_any_element();
            }
            // The selected text goes with what is done to it.
            let (above, text) = match &chat.command {
                Some((command, text)) if ix == 0 => (Some(command.title.clone()), text.trim()),
                _ => (None, turn.text.as_str()),
            };
            div()
                .flex()
                .justify_end()
                .child(
                    div()
                        .max_w(px(540.))
                        .px_3()
                        .py_2()
                        .rounded(px(12.))
                        .bg(rgba(t.selected))
                        .children(above.map(|title| {
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(t.accent))
                                .child(title)
                        }))
                        .child(
                            div()
                                .line_clamp(if ix == 0 && chat.command.is_some() {
                                    3
                                } else {
                                    8
                                })
                                .when(markdown::right_to_left(text), |text| text.text_right())
                                .child(text.to_string()),
                        ),
                )
                .into_any_element()
        });
        let below = match &chat.state {
            State::Waiting => Some(
                div()
                    .text_color(rgb(t.muted))
                    .child("Thinking…")
                    .with_animation(
                        "thinking",
                        Animation::new(std::time::Duration::from_millis(1400)).repeat(),
                        |text, at| text.opacity(0.45 + 0.55 * (at * std::f32::consts::PI).sin()),
                    )
                    .into_any_element(),
            ),
            State::Cut => Some(
                div()
                    .text_xs()
                    .text_color(rgb(t.muted))
                    .child("It ends here. Say “go on” for the rest.")
                    .into_any_element(),
            ),
            State::Problem(problem) => Some(
                div()
                    .px_3()
                    .py_2()
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(t.warn_border))
                    .bg(rgba(t.warn_soft))
                    .text_color(rgb(t.warn))
                    .child(problem.clone())
                    .into_any_element(),
            ),
            State::Answering | State::Done => None,
        };
        Some(
            div()
                .id("chat")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .track_scroll(&chat.scroll)
                .px_5()
                .py_4()
                .flex()
                .flex_col()
                .gap_4()
                .line_height(px(21.))
                .children(turns)
                .children(below)
                .into_any_element(),
        )
    }
}

/// What can be done with the last answer, the likeliest first.
fn chat_actions(chat: &Chat) -> Vec<(String, Action)> {
    let Some(answer) = chat.answer().map(|answer| answer.trim().to_string()) else {
        return Vec::new();
    };
    let replace = chat.replacement().map(|text| {
        let label = "Replace the selected text".to_string();
        (label, Action::Replace(text))
    });
    let copy = ("Copy answer".into(), Action::Copy(answer.clone()));
    let paste = ("Paste answer".into(), Action::Paste(answer));
    replace.into_iter().chain([copy, paste]).collect()
}

/// What the action is for, as a row would be.
fn answer_item(action: &Action) -> Item {
    Item::new("ai-answer", "the answer", action.clone())
}

fn render_block(id: usize, block: &Block) -> AnyElement {
    let t = theme::get();
    let rtl = markdown::right_to_left(&block.text);
    let styles = block.styles.iter().map(|(range, style)| {
        let style = match style {
            Style::Bold => HighlightStyle {
                font_weight: Some(FontWeight::SEMIBOLD),
                ..Default::default()
            },
            Style::Italic => HighlightStyle {
                font_style: Some(FontStyle::Italic),
                ..Default::default()
            },
            Style::Code => HighlightStyle {
                color: Some(rgb(t.accent).into()),
                background_color: Some(rgba(t.keycap).into()),
                ..Default::default()
            },
        };
        (range.clone(), style)
    });
    let text = StyledText::new(block.text.clone()).with_highlights(styles);
    let line = div()
        .flex_1()
        .min_w_0()
        .when(rtl, |line| line.text_right())
        .child(text);
    match &block.kind {
        Kind::Paragraph => line.into_any_element(),
        Kind::Heading => line
            .text_size(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .into_any_element(),
        Kind::Quote => line
            .pl_3()
            .border_l_2()
            .border_color(rgba(t.border))
            .text_color(rgb(t.muted))
            .into_any_element(),
        Kind::Entry(mark, depth) => {
            let mark = div()
                .flex_none()
                .min_w(px(16.))
                .text_color(rgb(t.accent))
                .child(mark.clone());
            let indent = px(4. + 18. * (*depth).min(5) as f32);
            let row = div().flex().gap_1p5();
            if rtl {
                row.pr(indent).child(line).child(mark).into_any_element()
            } else {
                row.pl(indent).child(mark).child(line).into_any_element()
            }
        }
        Kind::Code => {
            let code = block.text.clone();
            div()
                .relative()
                .rounded(px(10.))
                .border_1()
                .border_color(rgba(t.border))
                .bg(rgba(t.keycap))
                .child(
                    div()
                        .id(("code", id))
                        .px_3()
                        .py_2()
                        .overflow_x_scroll()
                        .font_family(code_font())
                        .text_size(px(13.))
                        .children(block.text.lines().map(|line| {
                            // An empty line has no height of its own.
                            let line = if line.is_empty() { " " } else { line };
                            div().whitespace_nowrap().child(line.replace('\t', "    "))
                        })),
                )
                .child(
                    div()
                        .id(("copy-code", id))
                        .absolute()
                        .top_1()
                        .right_1()
                        .px_2()
                        .rounded(px(6.))
                        .bg(rgb(t.panel_solid))
                        .text_xs()
                        .text_color(rgb(t.muted))
                        .cursor_pointer()
                        .hover(|button| button.text_color(rgb(theme::get().text)))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                        })
                        .child("Copy"),
                )
                .into_any_element()
        }
    }
}
