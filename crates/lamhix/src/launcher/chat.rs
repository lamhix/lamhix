//! The conversation with the AI, in the place of the rows. The search field is where the
//! next thing is said.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, AppContext as _, ClipboardEntry, Context, Entity, Focusable as _,
    PathPromptOptions, Pixels, Point, SharedString, Window, div, point, prelude::*, px, rgb, rgba,
};
use lamhix_core::ai::{Provider, commands, files, markdown};
use lamhix_core::commands::Command;
use lamhix_core::items::ChatDo;
use lamhix_core::{Action, Item};

use super::panel::{ActionPanel, PanelMode, input_colours};
use super::{FindChat, Launcher, NewChat, PLACEHOLDER};
use crate::ai::attach;
use crate::chat::Chat;
use crate::text_input::{InputEdited, Paste, TextInput};
use crate::theme;

/// Id of the panel in which the open conversation gets a name.
pub(super) const THIS_CHAT: &str = "ai-chat";

/// What can be said about an answer at the press of a button.
pub(super) const WISHES: [(&str, &str); 3] = [
    ("Shorter", "Make it shorter, in the same language."),
    ("Friendlier", "Make it friendlier, in the same language."),
    (
        "Another version",
        "Write another version, in the same language.",
    ),
];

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
        let (empty, writing) = chat.update(cx, |chat, _| {
            chat.draw();
            chat.scroll.scroll_to_bottom();
            (chat.turns.is_empty(), chat.is_writing())
        });
        let at = crate::chat::all(cx).iter().position(|one| *one == chat);
        self.chats.scroll_to_item(at.unwrap_or(0));
        self.chat = Some((chat, watch));
        self.on_text = None;
        self.copied_answer = None;
        self.attach_problem = None;
        self.panel = None;
        self.armed = None;
        self.output = None;
        self.input.update(cx, |input, cx| {
            input.set_placeholder(match (empty, writing) {
                (true, true) => "What should it write?",
                (true, false) => "Ask anything…",
                _ => "Ask more…",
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
        let all = self.listed_chats(cx);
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
            self.chat_filter = None;
            self.attach_problem = None;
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
        } else if chat.turns.is_empty()
            || !chat.files.is_empty()
            || !self.input.read(cx).text().trim().is_empty()
        {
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
                let choice = self.who_answers(cx)?;
                (choice.provider, crate::ai::chosen_model(&choice, cx))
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
        let mut text = self.input.read(cx).text().trim().to_string();
        if text.is_empty() && !chat.read(cx).files.is_empty() {
            text = files::WORDLESS.into();
        }
        if !text.is_empty() {
            self.attach_problem = None;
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

    /// A right-click on the open chat in the list: only what is about all of it. What is
    /// about an answer has its buttons under the answer.
    pub(super) fn open_chat_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let chat = chat.read(cx);
        let mut actions = whole_chat_actions(chat);
        // Before the one that deletes it.
        actions.insert(actions.len().saturating_sub(1), ai_settings());
        let title = chat.title().to_string();
        let item = Item::new(THIS_CHAT, title, actions[0].1.clone());
        self.panel = Some(ActionPanel {
            at: Some(at),
            ..ActionPanel::new(item, actions, PanelMode::Actions)
        });
        cx.notify();
    }

    /// Ctrl+K / Cmd+K: what can be done with the answer and the chat.
    pub(super) fn open_chat_panel(&mut self, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let chat = chat.read(cx);
        let mut actions = chat_actions(chat);
        let mut add = |label: &str, what| actions.push((label.to_string(), Action::Chat(what)));
        if chat.answer().is_some() {
            for (label, wish) in WISHES {
                add(label, ChatDo::Say(wish));
            }
            add("Answer again with…", ChatDo::Models(true));
        }
        add("Change the model…", ChatDo::Models(false));
        add("Change the effort…", ChatDo::Efforts);
        if chat.command.is_none() {
            let who = self.who_answers(cx);
            if who.is_some_and(|who| who.provider.has_web()) {
                let web = crate::config::get(cx).ai_web.unwrap_or(false);
                let label = match web {
                    true => "Stop searching the web",
                    false => "Search the web",
                };
                add(label, ChatDo::Web(!web));
            }
            add("Add a file…", ChatDo::AddFiles);
        }
        actions.push(ai_settings());
        if !chat.turns.is_empty() {
            actions.extend(whole_chat_actions(chat));
        }
        let item = answer_item(&actions[0].1);
        self.panel = Some(ActionPanel::new(item, actions, PanelMode::Actions));
        cx.notify();
    }

    /// Have files go with the next question; one that can't is told about.
    pub(super) fn attach(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        self.attach_problem = chat.update(cx, |chat, cx| chat.attach(files, cx));
        match &self.attach_problem {
            Some(problem) => log::warn!("not attached: {problem}"),
            None => log::info!("files attached: {}", chat.read(cx).files.len()),
        }
        cx.notify();
    }

    /// Ask for files to go with the next question. The dialog takes the focus, so Lamhix
    /// closes under it and comes back with them.
    pub(super) fn pick_files(&mut self, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let chat = chat.clone();
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add".into()),
        });
        // Not a task of the window: on Linux that is gone while it is hidden.
        let app: &mut App = cx;
        app.spawn(async move |cx| {
            let picked = picked.await;
            cx.update(|cx| {
                super::show_chat(chat, cx);
                if let Ok(Ok(Some(files))) = picked {
                    super::with_launcher(cx, |launcher, _, cx| launcher.attach(files, cx));
                }
            });
        })
        .detach();
    }

    /// Pasting where a question is typed: copied files and pictures go with it.
    pub(super) fn paste_files(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if self.chat.is_none() || self.panel.is_some() || self.chat_filter.is_some() {
            return;
        }
        let Some(item) = crate::native::read_copied(cx) else {
            return;
        };
        let mut picture = None;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(paths) => {
                    cx.stop_propagation();
                    self.attach(paths.paths().to_vec(), cx);
                    return;
                }
                // Copied text may come with a picture of itself.
                ClipboardEntry::String(text) if !text.text.trim().is_empty() => return,
                ClipboardEntry::Image(image) => {
                    picture.get_or_insert(image);
                }
                ClipboardEntry::String(_) => {}
            }
        }
        let Some(picture) = picture.cloned() else {
            return;
        };
        cx.stop_propagation();
        let kept = cx.background_spawn(async move {
            let png = crate::clip_images::prepare(&picture.bytes)?.into_png();
            attach::keep(&png, "Picture")
        });
        cx.spawn(async move |this, cx| {
            let kept = kept.await;
            this.update(cx, |this, cx| match kept {
                Ok(path) => this.attach(vec![path], cx),
                Err(err) => log::warn!("could not paste a picture: {err:#}"),
            })
            .ok();
        })
        .detach();
    }

    /// The conversations in the list: all, or those in which the words looked for are.
    pub(super) fn listed_chats(&self, cx: &App) -> Vec<Entity<Chat>> {
        let all = crate::chat::all(cx).iter();
        let query = self.chat_filter.as_ref();
        let query = query.map_or("", |(input, _)| input.read(cx).text().trim());
        all.filter(|chat| query.is_empty() || chat.read(cx).is_found(query))
            .cloned()
            .collect()
    }

    /// Ctrl+F / Cmd+F: look for a conversation.
    pub(super) fn find_chat(&mut self, _: &FindChat, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat.is_none() || self.panel.is_some() {
            return;
        }
        if self.chat_filter.is_none() {
            let input = cx.new(|cx| TextInput::new("Find a chat…", input_colours, cx));
            let typed = cx.subscribe(&input, |this, _, _: &InputEdited, cx| {
                // The test runners in scripts/test read this line.
                log::debug!("{} conversations found", this.listed_chats(cx).len());
                cx.notify();
            });
            self.chat_filter = Some((input, typed));
        }
        if let Some((input, _)) = &self.chat_filter {
            window.focus(&input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Back from looking for a conversation; false if that wasn't going on.
    pub(super) fn stop_finding(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let found = self.chat_filter.take().is_some();
        if found {
            window.focus(&self.input.focus_handle(cx), cx);
            cx.notify();
        }
        found
    }

    /// Enter while looking for a conversation: the first one found.
    pub(super) fn open_found_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((input, _)) = &self.chat_filter else {
            return false;
        };
        if !input.focus_handle(cx).is_focused(window) {
            return false;
        }
        let first = self.listed_chats(cx).into_iter().next();
        self.stop_finding(window, cx);
        if let Some(chat) = first {
            self.open_chat(chat, cx);
        }
        true
    }

    pub(super) fn edit_chat_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let title = chat.read(cx).title().to_string();
        let name = cx.new(|cx| {
            let mut input = TextInput::new("for example: trip", input_colours, cx);
            input.set_text(&title, cx);
            input
        });
        window.focus(&name.focus_handle(cx), cx);
        let item = Item::new(THIS_CHAT, title, Action::Copy(String::new()));
        self.panel = Some(ActionPanel::new(item, Vec::new(), PanelMode::Rename(name)));
        cx.notify();
    }

    pub(super) fn rename_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let (Some(panel), Some((chat, _))) = (&self.panel, &self.chat)
            && let PanelMode::Rename(input) = &panel.mode
        {
            let name = input.read(cx).text().to_string();
            // Left as it was: it goes on being named after what is said in it.
            if name != panel.item.title {
                crate::chat::rename(chat, &name, cx);
                log::info!("conversation renamed");
            }
        }
        self.close_panel(window, cx);
    }
}

/// What can be done with the last answer, the likeliest first.
pub(super) fn chat_actions(chat: &Chat) -> Vec<(String, Action)> {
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

/// What can be done with a chat as a whole.
fn whole_chat_actions(chat: &Chat) -> Vec<(String, Action)> {
    let pin = if chat.pinned { "Unpin" } else { "Pin to top" };
    [
        ("Rename this chat…", ChatDo::Rename),
        (pin, ChatDo::Pin(!chat.pinned)),
        ("Delete this chat", ChatDo::Delete),
    ]
    .map(|(label, what)| (label.to_string(), Action::Chat(what)))
    .into()
}

fn ai_settings() -> (String, Action) {
    let settings = Action::Run(Command::OpenSettings(Some("ai")));
    ("AI settings…".into(), settings)
}

/// What the action is for, as a row would be.
pub(super) fn answer_item(action: &Action) -> Item {
    Item::new("ai-answer", "the answer", action.clone())
}
