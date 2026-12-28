//! The conversation with the AI, in the place of the rows. The search field is where the
//! next thing is said.

use std::sync::OnceLock;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, ClipboardItem, Context, Entity, FontStyle,
    FontWeight, HighlightStyle, MouseButton, MouseDownEvent, Pixels, Point, SharedString,
    StyledText, Window, div, point, prelude::*, px, rgb, rgba,
};
use lamhix_core::ai::markdown::{self, Block, Kind, Style};
use lamhix_core::ai::{Provider, commands};
use lamhix_core::commands::Command;
use lamhix_core::{Action, Item};

use super::panel::{ActionPanel, PanelMode};
use super::view::{keycap, mark};
use super::{Launcher, NewChat, PLACEHOLDER};
use crate::chat::{Chat, State};
use crate::theme;

const CHAT_LIST_WIDTH: f32 = 190.;
#[cfg(target_os = "macos")]
const NEW_CHAT_KEY: &str = "⌘N";
#[cfg(not(target_os = "macos"))]
const NEW_CHAT_KEY: &str = "Ctrl N";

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
    /// The commands for a text that is selected in the app in front.
    pub(super) fn open_text(&mut self, text: String, cx: &mut Context<Self>) {
        self.on_text = Some(text);
        self.output = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder("Pick one, or say what to do with it…");
            input.clear(cx);
        });
        self.refresh(cx);
    }

    pub(super) fn leave_text(&mut self, cx: &mut Context<Self>) {
        if self.on_text.take().is_some() {
            self.input
                .update(cx, |input, _| input.set_placeholder(PLACEHOLDER));
        }
    }

    /// Above the commands: the text they are for.
    pub(super) fn render_text(&self) -> Option<AnyElement> {
        let text = self.on_text.as_ref()?;
        let t = theme::get();
        // One line of it is enough to know it by.
        let start: String = text.trim().chars().take(200).collect();
        let start = start.split_whitespace().collect::<Vec<_>>().join(" ");
        let rtl = markdown::right_to_left(&start);
        Some(
            div()
                .flex_none()
                .mx_3()
                .mt_2p5()
                .px_3()
                .py_2()
                .rounded(px(10.))
                .bg(rgba(t.selected))
                .border_l_2()
                .border_color(rgb(t.accent))
                .child(
                    div()
                        .truncate()
                        .when(rtl, |line| line.text_right())
                        .child(start),
                )
                .into_any_element(),
        )
    }

    pub(super) fn open_chat(&mut self, chat: Entity<Chat>, cx: &mut Context<Self>) {
        let watch = cx.observe(&chat, |_, _, cx| cx.notify());
        if self.chat.as_ref().is_some_and(|(open, _)| *open != chat) {
            self.close_chat(cx);
        }
        let empty = chat.update(cx, |chat, _| {
            chat.draw();
            chat.scroll.scroll_to_bottom();
            chat.turns.is_empty()
        });
        let at = crate::chat::all(cx).iter().position(|one| *one == chat);
        self.chats.scroll_to_item(at.unwrap_or(0));
        self.chat = Some((chat, watch));
        self.on_text = None;
        self.copied_answer = None;
        self.panel = None;
        self.armed = None;
        self.output = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(if empty {
                "Ask anything…"
            } else {
                "Ask more…"
            });
            input.clear(cx);
        });
        log::info!("conversation opened");
        cx.notify();
    }

    pub(super) fn new_chat(&mut self, _: &NewChat, _: &mut Window, cx: &mut Context<Self>) {
        let chat = crate::chat::new(cx);
        self.open_chat(chat, cx);
    }

    /// Tab: the next conversation of the list, while one is open.
    pub(super) fn step_chat(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        let Some((chat, _)) = &self.chat else {
            return false;
        };
        let all = crate::chat::all(cx);
        if self.panel.is_none() && !all.is_empty() {
            let next = match all.iter().position(|one| one == chat) {
                Some(at) => (at as isize + by).rem_euclid(all.len() as isize) as usize,
                None if by < 0 => all.len() - 1,
                None => 0,
            };
            self.open_chat(all[next].clone(), cx);
        }
        true
    }

    /// Delete the open conversation, and show the one that takes its place.
    pub(super) fn delete_chat(&mut self, cx: &mut Context<Self>) {
        let Some((chat, _)) = self.chat.take() else {
            return;
        };
        let at = crate::chat::all(cx).iter().position(|one| *one == chat);
        crate::chat::delete(&chat, cx);
        log::info!("conversation deleted");
        let all = crate::chat::all(cx);
        let next = all.get(at.unwrap_or(0)).or(all.last()).cloned();
        let next = next.unwrap_or_else(|| crate::chat::new(cx));
        self.open_chat(next, cx);
    }

    /// Back to the search field and its rows.
    pub(super) fn close_chat(&mut self, cx: &mut Context<Self>) {
        if let Some((chat, _)) = self.chat.take() {
            chat.update(cx, |chat, _| chat.in_place = false);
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
        if chat.read(cx).in_place {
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
        let Some(chat) = crate::chat::all(cx).first() else {
            return;
        };
        if crate::config::get(cx).ai_provider().is_some() {
            let title = format!("Go on: {}", chat.read(cx).title());
            let item = Item::new("ai-last", title, Action::Ask(String::new()));
            self.items
                .push(item.kind("AI").glyph(commands::icon("chats")));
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
        } else if chat.turns.is_empty() || !self.input.read(cx).text().trim().is_empty() {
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
        let chat = self.chat.as_ref()?.0.read(cx);
        // Nothing was asked yet: who will be.
        let (provider, model) = match chat.provider {
            Some(provider) => (provider, chat.model.clone().unwrap_or_default()),
            None => {
                let provider = crate::config::get(cx).ai_provider()?;
                (provider, crate::ai::model_shown(provider, cx))
            }
        };
        let who = match provider {
            Provider::ChatGpt => "Using ChatGPT plan",
            other => other.title(),
        };
        Some(match model.as_str() {
            "" => who.into(),
            model => format!("{who} · {model}").into(),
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
            self.input.update(cx, |input, cx| {
                input.set_placeholder("Ask more…");
                input.clear(cx);
            });
            chat.update(cx, |chat, cx| chat.say(text, cx));
            return;
        }
        match chat_actions(chat.read(cx)).into_iter().next() {
            Some((_, action @ (Action::Replace(_) | Action::Copy(_)))) => {
                self.perform(answer_item(&action), action, window, cx)
            }
            _ if chat.read(cx).turns.is_empty() => {}
            _ => chat.update(cx, |chat, cx| chat.again(cx)),
        }
    }

    /// Ctrl+K / Cmd+K: what can be done with the answer.
    /// A right-click in the list opens it `at` the mouse.
    pub(super) fn open_chat_panel(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let mut actions = chat_actions(chat.read(cx));
        actions.push((
            "Change who answers…".into(),
            Action::Run(Command::OpenSettings(Some("ai"))),
        ));
        if !chat.read(cx).turns.is_empty() {
            actions.push(("Delete this chat".into(), Action::DeleteChat));
        }
        self.panel = Some(ActionPanel {
            item: answer_item(&actions[0].1),
            actions,
            mode: PanelMode::Actions,
            error: None,
            selected: 0,
            armed: false,
            at,
        });
        cx.notify();
    }

    pub(super) fn render_chat(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.chat.as_ref()?.0.clone();
        let list = self.render_chat_list(cx).into_any_element();
        let chat = chat.read(cx);
        let t = theme::get();
        let (count, busy) = (chat.turns.len(), chat.is_busy());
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
                    .when(ix + 1 < count || !busy, |answer| {
                        answer.child(self.render_answer_buttons(ix, count, cx))
                    })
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
                        .max_w(px(400.))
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
        let empty = chat.turns.is_empty().then(|| {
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
                        .text_color(rgb(t.muted))
                        .child("Type a question and press Enter"),
                )
        });
        Some(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(list)
                .child(
                    div()
                        .id("chat")
                        .flex_1()
                        .min_w_0()
                        .overflow_y_scroll()
                        .track_scroll(&chat.scroll)
                        .px_5()
                        .py_4()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .line_height(px(21.))
                        .children(empty)
                        .children(turns)
                        .children(below),
                )
                .into_any_element(),
        )
    }

    /// Under an answer: put it in the place of the selected text, or copy it.
    fn render_answer_buttons(
        &self,
        ix: usize,
        count: usize,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let t = theme::get();
        let button = |id: &'static str| {
            div()
                .id((id, ix))
                .flex()
                .items_center()
                .gap_1p5()
                .px_2()
                .py_0p5()
                .rounded(px(7.))
                .border_1()
                .text_size(px(12.))
                .cursor_pointer()
        };
        let chat = self.chat.as_ref().map(|(chat, _)| chat.read(cx));
        let replaces = ix + 1 == count && chat.is_some_and(|chat| chat.replacement().is_some());
        let copied = self.copied_answer == Some(ix);
        div()
            .flex()
            .gap_2()
            .when(replaces, |row| {
                row.child(
                    button("replace-answer")
                        .bg(rgba(t.selected))
                        .border_color(rgba(t.selected_border))
                        .text_color(rgb(t.accent))
                        .child("Replace the selected text")
                        .child(keycap("enter"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            let chat = this.chat.as_ref().map(|(chat, _)| chat.read(cx));
                            if let Some(text) = chat.and_then(|chat| chat.replacement()) {
                                let action = Action::Replace(text);
                                this.perform(answer_item(&action), action, window, cx);
                            }
                        })),
                )
            })
            .child(
                button("copy-answer")
                    .border_color(rgba(t.border))
                    .text_color(rgb(if copied { t.accent } else { t.muted }))
                    .hover(|button| button.bg(rgba(theme::get().hover)))
                    .child(if copied { "Copied ✓" } else { "Copy" })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let chat = this.chat.as_ref().map(|(chat, _)| chat.read(cx));
                        if let Some(turn) = chat.and_then(|chat| chat.turns.get(ix)) {
                            let text = turn.text.trim().to_string();
                            cx.write_to_clipboard(ClipboardItem::new_string(text));
                            this.copied_answer = Some(ix);
                            cx.notify();
                        }
                    })),
            )
    }

    /// The conversations beside the open one, with a button for another.
    fn render_chat_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::get();
        let open = self.chat.as_ref().map(|(chat, _)| chat.clone());
        let all = crate::chat::all(cx).to_vec();
        let is_new = open.as_ref().is_some_and(|open| !all.contains(open));
        let row = |on: bool| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap_2()
                .h(px(30.))
                .px_2p5()
                .rounded(px(8.))
                .cursor_pointer()
                .when(on, |row| row.bg(rgba(t.selected)))
                .when(!on, |row| row.hover(|row| row.bg(rgba(theme::get().hover))))
        };
        let rows = all.into_iter().enumerate().map(|(ix, chat)| {
            let one = chat.read(cx);
            let on = open.as_ref() == Some(&chat);
            let title = one.title().to_string();
            let busy = one.is_busy();
            let clicked = chat.clone();
            row(on)
                .id(("one-chat", ix))
                .text_color(rgb(if on { t.text } else { t.muted }))
                .child(div().flex_1().min_w_0().truncate().child(title))
                // Its answer is being written.
                .when(busy, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(t.accent)),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.open_chat(clicked.clone(), cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.open_chat(chat.clone(), cx);
                        this.open_chat_panel(Some(event.position), cx);
                    }),
                )
        });
        let rows: Vec<_> = rows.collect();
        div()
            .w(px(CHAT_LIST_WIDTH))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .border_r_1()
            .border_color(rgba(t.divider))
            .text_size(px(13.))
            .child(
                row(is_new)
                    .id("new-chat")
                    .text_color(rgb(t.text))
                    .child(div().text_color(rgb(t.accent)).child("+"))
                    .child(div().flex_1().child("New chat"))
                    .child(keycap(NEW_CHAT_KEY))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.new_chat(&NewChat, window, cx)),
                    ),
            )
            .child(
                div()
                    .id("chats")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.chats)
                    .flex()
                    .flex_col()
                    .gap_0p5()
                    .children(rows),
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
