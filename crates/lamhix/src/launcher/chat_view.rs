use std::path::Path;
use std::sync::OnceLock;

use gpui::{
    Animation, AnimationExt as _, AnyElement, ClipboardItem, Context, FontStyle, FontWeight,
    HighlightStyle, IndentAdjustment, InteractiveText, LineFragment, MouseButton, MouseDownEvent,
    SharedString, StrikethroughStyle, UnderlineStyle, Window, div, img, prelude::*, px, rgb, rgba,
};
use lamhix_core::Action;
use lamhix_core::ai::changes::{Change, Changes};
use lamhix_core::ai::markdown::{self, Block, Kind, Style};
use lamhix_core::ai::{self, Turn, files};
use lamhix_core::items::ChatDo;

use super::chat::{WISHES, answer_item};
use super::chat_select::{Key, Selection};
use super::view::{keycap, mark};
use super::{FindChat, Launcher, NewChat};
use crate::chat::{Chat, State};
use crate::theme;

const CHAT_LIST_WIDTH: f32 = 190.;
#[cfg(target_os = "macos")]
const KEYS: [&str; 2] = ["⌘N", "⌘F"];
#[cfg(not(target_os = "macos"))]
const KEYS: [&str; 2] = ["Ctrl N", "Ctrl F"];
const MOST_SOURCES: usize = 8;
const QUESTION_WIDTH: f32 = 400.;
const QUESTION_PADDING: f32 = 12.;

fn needs_more_rows(text: &str, most: usize, window: &Window) -> bool {
    const LONGEST_LOOK: usize = 4000;
    let font = window.text_style().font();
    let size = window.rem_size() * 0.875;
    let width = px(QUESTION_WIDTH - 2. * QUESTION_PADDING);
    let mut wrapper = window.text_system().line_wrapper(font, size);
    let mut rows = 0;
    for line in text.split('\n') {
        let end = line.char_indices().nth(LONGEST_LOOK);
        let start = [LineFragment::text(
            &line[..end.map_or(line.len(), |(at, _)| at)],
        )];
        rows += 1 + wrapper
            .wrap_line(&start, width, IndentAdjustment::NoIndent)
            .take(most)
            .count();
        if rows > most {
            return true;
        }
    }
    false
}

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
    pub(super) fn render_chat(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let chat = self.chat.as_ref()?.0.clone();
        let list = self.render_chat_list(cx).into_any_element();
        let id = chat.entity_id();
        let chat = chat.read(cx);
        let t = theme::get();
        let mut selection = self.selection.borrow_mut();
        selection.begin(id);
        let (count, busy) = (chat.turns.len(), chat.is_busy());
        let turns = chat.turns.iter().zip(&chat.drawn).enumerate();
        let turns: Vec<_> = turns
            .map(|(ix, (turn, blocks))| {
                if !turn.mine {
                    return div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .children(match chat.changes.as_ref().filter(|_| ix + 1 == count) {
                            Some(changes) if chat.show_changes => {
                                vec![render_changes([ix, usize::MAX, 0], changes, &mut selection)]
                            }
                            _ => blocks
                                .iter()
                                .enumerate()
                                .map(|(at, block)| render_block([ix, at, 0], block, &mut selection))
                                .collect(),
                        })
                        .when(!turn.sources.is_empty(), |answer| {
                            answer.child(render_sources(ix, turn))
                        })
                        .when(ix + 1 < count || !busy, |answer| {
                            answer.child(self.render_answer_buttons(ix, count, cx))
                        })
                        .into_any_element();
                }
                let (above, text) = match &chat.command {
                    Some((command, text)) if ix == 0 && !text.is_empty() => {
                        (Some(command.title.clone()), text.trim())
                    }
                    _ => (None, turn.text.as_str()),
                };
                let most_rows = match &chat.command {
                    Some(_) if ix == 0 => 3,
                    _ => 8,
                };
                let whole = self.whole_question == Some(ix);
                let more = needs_more_rows(text, most_rows, window).then(|| {
                    div()
                        .id(("whole-question", ix))
                        .mt_1()
                        .text_xs()
                        .text_color(rgb(t.accent))
                        .cursor_pointer()
                        .child(if whole { "Show less" } else { "Show all" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.whole_question = (!whole).then_some(ix);
                            cx.notify();
                        }))
                });
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_1p5()
                    .children(turn.files.iter().map(|file| self.render_file(file)))
                    .child(
                        div()
                            .max_w(px(QUESTION_WIDTH))
                            .px(px(QUESTION_PADDING))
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
                                    .when(!whole, |text| text.line_clamp(most_rows))
                                    .when(markdown::right_to_left(text), |text| text.text_right())
                                    .cursor_text()
                                    .child(selection.draw(
                                        [ix, 0, 0],
                                        &Kind::Paragraph,
                                        text.to_string(),
                                        [],
                                    )),
                            )
                            .children(more),
                    )
                    .into_any_element()
            })
            .collect();
        drop(selection);
        let below = match &chat.state {
            State::Waiting | State::Searching => Some(
                div()
                    .text_color(rgb(t.muted))
                    .child(match chat.state {
                        State::Searching => "Searching the web…",
                        _ => "Thinking…",
                    })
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
                .child(
                    match chat.files.iter().find(|file| files::is_picture(file)) {
                        Some(picture) => self.render_file(picture),
                        None => div().opacity(0.5).child(mark(48.)).into_any_element(),
                    },
                )
                .child(div().text_color(rgb(t.muted)).child(
                    match (chat.is_writing(), chat.files.is_empty()) {
                        (true, _) => "Say what you need. It goes where your cursor is.",
                        (_, false) => "Ask about it, or press Enter to hear what it is",
                        _ => "Type a question and press Enter",
                    },
                ))
        });
        Some(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(list)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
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
                                .on_mouse_down(MouseButton::Left, cx.listener(Self::press_in_chat))
                                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                                    this.unselect_chat(cx);
                                }))
                                .on_mouse_move(cx.listener(|this, event, _, cx| {
                                    this.drag_in_chat(event, cx);
                                }))
                                .on_mouse_up(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, _| this.release_in_chat()),
                                )
                                .on_mouse_up_out(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, _| this.release_in_chat()),
                                )
                                .children(empty)
                                .children(turns)
                                .children(below),
                        )
                        .child(self.render_chat_bar(chat, cx)),
                )
                .into_any_element(),
        )
    }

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
        let is_last = ix + 1 == count && chat.is_some_and(|chat| chat.answer().is_some());
        let changes = chat.filter(|chat| is_last && chat.changes.is_some());
        let changes = changes.map(|chat| chat.show_changes);
        let plain = |id: &'static str| {
            button(id)
                .border_color(rgba(t.border))
                .text_color(rgb(t.muted))
                .hover(|button| button.bg(rgba(theme::get().hover)))
        };
        div()
            .flex()
            .flex_wrap()
            .gap_1p5()
            .when(replaces, |row| {
                row.child(
                    button("replace-answer")
                        .bg(rgba(t.selected))
                        .border_color(rgba(t.selected_border))
                        .text_color(rgb(t.accent))
                        .child(match chat.is_some_and(|chat| chat.is_writing()) {
                            true => "Put it at the cursor",
                            false => "Replace the selected text",
                        })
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
                plain("copy-answer")
                    .when(copied, |button| button.text_color(rgb(t.accent)))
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
            .children(changes.map(|shown| {
                let label = if shown {
                    "Hide the changes"
                } else {
                    "Show the changes"
                };
                let toggle = cx.listener(|this, _, _, cx| {
                    if let Some((chat, _)) = &this.chat {
                        chat.update(cx, |chat, _| chat.show_changes = !chat.show_changes);
                        cx.notify();
                    }
                });
                plain("show-changes").child(label).on_click(toggle)
            }))
            .when(is_last, |row| {
                let wishes = WISHES.map(|(label, wish)| {
                    plain(label)
                        .child(label)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.do_in_chat(ChatDo::Say(wish), window, cx);
                        }))
                });
                row.children(wishes)
                    .child(
                        plain("another-model")
                            .child("Another model…")
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.do_in_chat(ChatDo::Models(true), window, cx);
                            })),
                    )
            })
    }

    fn render_chat_bar(&self, chat: &Chat, cx: &Context<Self>) -> impl IntoElement + use<> {
        let t = theme::get();
        let chip = |id: &'static str, on: bool| {
            div()
                .id(id)
                .flex_none()
                .px_2()
                .py_0p5()
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(rgb(if on { t.accent } else { t.muted }))
                .when(on, |chip| chip.bg(rgba(t.selected)))
                .hover(|chip| chip.bg(rgba(theme::get().hover)))
        };
        let does = |what: ChatDo| {
            cx.listener(move |this, _, window, cx| this.do_in_chat(what.clone(), window, cx))
        };
        let choice = self.who_answers(cx);
        let settings = crate::config::get(cx);
        let web = settings.ai_web.unwrap_or(false);
        let has_web = choice
            .as_ref()
            .is_some_and(|choice| choice.provider.has_web());
        let (model, effort) = match &choice {
            Some(choice) => {
                let model = crate::ai::chosen_model(choice, cx);
                let effort = choice.effort.as_deref().map(ai::effort_name);
                (model, effort.unwrap_or("Effort"))
            }
            None => (String::new(), "Effort"),
        };
        let answered = chat
            .model
            .as_deref()
            .and_then(|name| name.split(" · ").next());
        let model = match model.is_empty() {
            true => answered.unwrap_or("Model").to_string(),
            false => model,
        };
        let waiting = chat.files.iter().enumerate().map(|(ix, file)| {
            div()
                .id(("attached", ix))
                .flex()
                .items_center()
                .gap_1p5()
                .max_w(px(220.))
                .px_2()
                .py_0p5()
                .rounded(px(7.))
                .border_1()
                .border_color(rgba(t.selected_border))
                .bg(rgba(t.selected))
                .cursor_pointer()
                .child(div().min_w_0().truncate().child(files::name(file)))
                .child(div().flex_none().text_color(rgb(t.muted)).child("×"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((chat, _)) = &this.chat {
                        chat.update(cx, |chat, _| {
                            chat.files.remove(ix);
                        });
                        cx.notify();
                    }
                }))
        });
        let waiting: Vec<_> = waiting.collect();
        div()
            .flex_none()
            .px_3()
            .py_1p5()
            .flex()
            .flex_col()
            .gap_1p5()
            .border_t_1()
            .border_color(rgba(t.divider))
            .text_size(px(12.))
            .children(
                self.attach_problem
                    .clone()
                    .map(|problem| div().px_2().text_color(rgb(t.warn)).child(problem)),
            )
            .when(!waiting.is_empty(), |bar| {
                bar.child(div().flex().flex_wrap().gap_1p5().children(waiting))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(chat.command.is_none(), |bar| {
                        bar.child(
                            chip("add-file", false)
                                .child("+ File")
                                .on_click(does(ChatDo::AddFiles)),
                        )
                        .when(has_web, |bar| {
                            let label = if web { "Web ✓" } else { "Web" };
                            bar.child(
                                chip("web", web)
                                    .child(label)
                                    .on_click(does(ChatDo::Web(!web))),
                            )
                        })
                    })
                    .child(div().flex_1())
                    .child(
                        chip("model", false)
                            .child(format!("{model} ▾"))
                            .on_click(does(ChatDo::Models(false))),
                    )
                    .child(
                        chip("effort", false)
                            .child(format!("{effort} ▾"))
                            .on_click(does(ChatDo::Efforts)),
                    ),
            )
    }

    fn render_file(&self, file: &Path) -> AnyElement {
        let t = theme::get();
        if files::is_picture(file) && file.exists() {
            return div()
                .rounded(px(10.))
                .overflow_hidden()
                .border_1()
                .border_color(rgba(t.border))
                .child(
                    img(file.to_path_buf())
                        .h(px(150.))
                        .max_w(px(300.))
                        .object_fit(gpui::ObjectFit::ScaleDown)
                        .image_cache(&self.pictures),
                )
                .into_any_element();
        }
        div()
            .max_w(px(300.))
            .px_2p5()
            .py_1()
            .rounded(px(8.))
            .border_1()
            .border_color(rgba(t.border))
            .text_size(px(12.))
            .text_color(rgb(t.muted))
            .truncate()
            .child(files::name(file))
            .into_any_element()
    }

    fn render_chat_list(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = theme::get();
        let open = self.chat.as_ref().map(|(chat, _)| chat.clone());
        let is_new = open
            .as_ref()
            .is_some_and(|open| !crate::chat::all(cx).contains(open));
        let has_any = !crate::chat::all(cx).is_empty();
        let all = self.listed_chats(cx);
        let nothing_found = has_any && all.is_empty();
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
            let pinned = one.pinned;
            let clicked = chat.clone();
            row(on)
                .id(("one-chat", ix))
                .text_color(rgb(if on { t.text } else { t.muted }))
                .child(div().flex_1().min_w_0().truncate().child(title))
                .when(pinned, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .text_size(px(10.))
                            .text_color(rgb(t.accent))
                            .child("▲"),
                    )
                })
                .when(busy, |row| {
                    row.child(
                        div()
                            .flex_none()
                            .size(px(6.))
                            .rounded_full()
                            .bg(rgb(t.accent)),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.stop_finding(window, cx);
                    this.open_chat(clicked.clone(), cx)
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.open_chat(chat.clone(), cx);
                        this.open_chat_menu(event.position, cx);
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
                    .child(keycap(KEYS[0]))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.new_chat(&NewChat, window, cx)),
                    ),
            )
            .when(has_any, |list| {
                let field = match &self.chat_filter {
                    Some((input, _)) => row(false)
                        .id("finding")
                        .border_1()
                        .border_color(rgb(t.accent))
                        .child(div().flex_1().min_w_0().child(input.clone())),
                    None => row(false)
                        .id("find-chat")
                        .text_color(rgb(t.muted))
                        .child(div().flex_1().child("Find a chat"))
                        .child(keycap(KEYS[1]))
                        .on_click(cx.listener(|this, _, window: &mut Window, cx| {
                            this.find_chat(&FindChat, window, cx)
                        })),
                };
                list.child(field)
            })
            .when(nothing_found, |list| {
                list.child(
                    div()
                        .px_2p5()
                        .py_1()
                        .text_color(rgb(t.muted))
                        .child("None has these words"),
                )
            })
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

fn render_changes(key: Key, changes: &Changes, selection: &mut Selection) -> AnyElement {
    let t = theme::get();
    let rtl = markdown::right_to_left(&changes.text);
    let marks = changes.marks.iter().map(|(range, change)| {
        let style = match change {
            Change::Added => HighlightStyle {
                color: Some(rgb(t.added).into()),
                background_color: Some(rgba(t.added_soft).into()),
                ..Default::default()
            },
            Change::Removed => HighlightStyle {
                color: Some(rgb(t.removed).into()),
                background_color: Some(rgba(t.removed_soft).into()),
                strikethrough: Some(StrikethroughStyle {
                    thickness: px(1.),
                    color: None,
                }),
                ..Default::default()
            },
        };
        (range.clone(), style)
    });
    div()
        .when(rtl, |text| text.text_right())
        .cursor_text()
        .child(selection.draw(key, &Kind::Paragraph, changes.text.clone(), marks))
        .into_any_element()
}

fn render_sources(ix: usize, turn: &Turn) -> impl IntoElement + use<> {
    let t = theme::get();
    let sources = turn.sources.iter().take(MOST_SOURCES).enumerate();
    let sources = sources.map(|(at, source)| {
        let url = source.url.clone();
        div()
            .id(("source", (ix << 16) + at))
            .max_w(px(200.))
            .px_2()
            .rounded(px(7.))
            .bg(rgba(t.keycap))
            .text_color(rgb(t.muted))
            .cursor_pointer()
            .truncate()
            .hover(|source| source.text_color(rgb(theme::get().text)))
            .child(source.site().to_string())
            .on_click(move |_, _, cx| cx.open_url(&url))
    });
    let more = turn.sources.len().saturating_sub(MOST_SOURCES);
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_1p5()
        .text_size(px(12.))
        .child(div().text_color(rgb(t.faint)).child("From"))
        .children(sources)
        .when(more > 0, |row| {
            row.child(div().text_color(rgb(t.faint)).child(format!("+{more}")))
        })
}

fn render_block(key: Key, block: &Block, selection: &mut Selection) -> AnyElement {
    let t = theme::get();
    let id = (key[0] << 16) + key[1];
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
            Style::Link => HighlightStyle {
                color: Some(rgb(t.accent).into()),
                underline: Some(UnderlineStyle {
                    thickness: px(1.),
                    ..Default::default()
                }),
                ..Default::default()
            },
        };
        (range.clone(), style)
    });
    if block.kind == Kind::Code {
        return render_code(key, id, block, selection);
    }
    let text = selection.draw(key, &block.kind, block.text.clone(), styles);
    let text = if block.links.is_empty() {
        text.into_any_element()
    } else {
        let (places, pages): (Vec<_>, Vec<_>) = block.links.iter().cloned().unzip();
        InteractiveText::new(("links", id), text)
            .on_click(places, move |link, _, cx| cx.open_url(&pages[link]))
            .into_any_element()
    };
    let line = div()
        .flex_1()
        .min_w_0()
        .cursor_text()
        .when(rtl, |line| line.text_right())
        .child(text);
    match &block.kind {
        Kind::Paragraph | Kind::Code => line.into_any_element(),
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
    }
}

fn render_code(key: Key, id: usize, block: &Block, selection: &mut Selection) -> AnyElement {
    let t = theme::get();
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
                .cursor_text()
                .children(block.text.lines().enumerate().map(|(at, line)| {
                    let line = if line.is_empty() { " " } else { line };
                    let line = line.replace('\t', "    ");
                    let key = [key[0], key[1], at];
                    div()
                        .whitespace_nowrap()
                        .child(selection.draw(key, &block.kind, line, []))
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
