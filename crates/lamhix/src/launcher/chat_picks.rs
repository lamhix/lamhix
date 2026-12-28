//! Choosing who answers without leaving the conversation: a model of any AI that is set
//! up, and how hard it thinks; and the same for one AI command.

use gpui::{Context, Window};
use lamhix_core::ai::{self, Choice, Model, Provider};
use lamhix_core::items::ChatDo;
use lamhix_core::preferences as prefs;
use lamhix_core::{Action, Item};

use super::Launcher;
use super::panel::{ActionPanel, PanelMode};
use crate::app_control::failed;

/// Ids of the panels, to know which is open.
const MODELS: &str = "ai-models";
const EFFORTS: &str = "ai-efforts";

/// What a model is picked for.
#[derive(Clone, PartialEq)]
pub(super) enum For {
    /// Everything asked from now on.
    Usual,
    /// Another answer to the last question, and the rest of this conversation.
    Again,
    Command(String),
}

fn panel(id: &str, title: &str, actions: Vec<(String, Action)>) -> ActionPanel {
    // The first is not special here: no Enter beside it.
    let item = Item::new(id, title, Action::Copy(String::new()));
    ActionPanel::new(item, actions, PanelMode::Actions)
}

impl Launcher {
    /// Who answers next in the open conversation.
    pub(super) fn who_answers(&self, cx: &gpui::App) -> Option<Choice> {
        let chat = self.chat.as_ref().map(|(chat, _)| chat.read(cx));
        chat.and_then(|chat| chat.choice.clone())
            .or_else(|| crate::ai::usual(cx))
    }

    pub(super) fn list_models(&mut self, what: For, cx: &mut Context<Self>) {
        self.panel = Some(panel(MODELS, "Looking for models…", Vec::new()));
        cx.notify();
        let models = crate::ai::all_models(cx);
        cx.spawn(async move |this, cx| {
            let models = models.await;
            this.update(cx, |this, cx| {
                let waiting = this.panel.as_ref();
                if waiting.is_some_and(|panel| panel.item.id == MODELS) {
                    this.show_models(&what, models, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn show_models(
        &mut self,
        what: &For,
        all: Vec<(Provider, Vec<Model>)>,
        cx: &mut Context<Self>,
    ) {
        let settings = crate::config::get(cx);
        let now = match what {
            For::Command(name) => {
                let choices = &settings.ai_command_models;
                choices.get(name).and_then(|text| Choice::parse(text))
            }
            _ => self.who_answers(cx),
        };
        let mut actions = Vec::new();
        let mut selected = 0;
        if let For::Command(name) = what {
            let label = "The one that answers everything else";
            actions.push((label.to_string(), Action::SetAi(name.clone(), None)));
        }
        let several = all.len() > 1;
        for (provider, models) in all {
            for (ix, model) in models.iter().enumerate() {
                let choice = Choice {
                    provider,
                    model: Some(model.id.clone()).filter(|id| !id.is_empty()),
                    effort: None,
                };
                let is_now = now.as_ref().is_some_and(|now| {
                    let first = provider.default_model().is_none() && ix == 0;
                    let same = now.model.as_deref().unwrap_or(match first {
                        true => &model.id,
                        false => provider.default_model().unwrap_or_default(),
                    });
                    now.provider == provider && same == model.id
                });
                if is_now {
                    selected = actions.len();
                }
                let mut label = match several {
                    true => format!("{} · {}", provider.title(), model.title),
                    false => model.title.clone(),
                };
                if is_now {
                    label.push_str("  ✓");
                }
                let action = match what {
                    For::Command(name) => Action::SetAi(name.clone(), Some(choice)),
                    For::Usual => Action::Chat(ChatDo::Model(choice, false)),
                    For::Again => Action::Chat(ChatDo::Model(choice, true)),
                };
                actions.push((label, action));
            }
        }
        let title = match what {
            _ if actions.is_empty() => "No AI is set up yet: Settings › AI",
            For::Usual => "Who answers from now on",
            For::Again => "Answer again with",
            For::Command(_) => "Who answers this command",
        };
        let mut panel = panel(MODELS, title, actions);
        panel.selected = selected;
        panel.scroll.scroll_to_item(selected);
        self.panel = Some(panel);
        cx.notify();
    }

    /// How hard `choice` thinks, where its model can be told.
    pub(super) fn show_efforts(
        &mut self,
        choice: &Choice,
        action: impl Fn(Option<String>) -> Action,
        cx: &mut Context<Self>,
    ) {
        let model = choice.model.as_deref();
        let model = model.or(choice.provider.default_model()).unwrap_or("");
        let efforts = crate::ai::efforts(choice.provider, model, cx);
        if efforts.is_empty() {
            return;
        }
        let mark = |on: bool| if on { "  ✓" } else { "" };
        let own = format!("Set by the model{}", mark(choice.effort.is_none()));
        let mut actions = vec![(own, action(None))];
        let mut selected = 0;
        for effort in efforts {
            let is_now = choice.effort.as_ref() == Some(&effort);
            if is_now {
                selected = actions.len();
            }
            let label = format!("{}{}", ai::effort_name(&effort), mark(is_now));
            actions.push((label, action(Some(effort))));
        }
        let mut panel = panel(EFFORTS, "How hard it thinks", actions);
        panel.selected = selected;
        self.panel = Some(panel);
        cx.notify();
    }

    /// The efforts to choose from in the open conversation. They come with the models.
    pub(super) fn list_efforts(&mut self, cx: &mut Context<Self>) {
        let Some(choice) = self.who_answers(cx) else {
            return;
        };
        let models = crate::ai::models(choice.provider, cx);
        cx.spawn(async move |this, cx| {
            let _ = models.await;
            this.update(cx, |this, cx| {
                this.show_efforts(&choice, |effort| Action::Chat(ChatDo::Effort(effort)), cx)
            })
            .ok();
        })
        .detach();
    }

    /// `choice` answers from now on: in this conversation, where one was picked for it, and
    /// everywhere otherwise.
    pub(super) fn answer_with(&mut self, choice: Choice, cx: &mut Context<Self>) {
        log::info!("{} answers from now on", choice.to_text());
        let chat = self.chat.as_ref().map(|(chat, _)| chat.clone());
        let own = chat.filter(|chat| chat.read(cx).choice.is_some());
        match own {
            Some(chat) => chat.update(cx, |chat, cx| {
                chat.choice = Some(choice);
                cx.notify();
            }),
            None => {
                if let Err(err) = crate::ai::set_usual(&choice, cx) {
                    failed("Could not save the settings".into(), &err);
                }
            }
        }
        cx.notify();
    }

    /// Who answers the AI command `name`, and then how hard it thinks.
    pub(super) fn set_command_ai(
        &mut self,
        name: &str,
        choice: Option<&Choice>,
        from: Item,
        cx: &mut Context<Self>,
    ) {
        let saved = crate::config::change(cx, |doc| match choice {
            Some(choice) => {
                prefs::set_entry(doc, "ai_command_models", None, name, &choice.to_text())
            }
            None => prefs::remove_entry(doc, "ai_command_models", name),
        });
        if let Err(err) = saved {
            failed("Could not save the settings".into(), &err);
            return;
        }
        let who = choice.map_or("the usual one".into(), Choice::to_text);
        log::info!("{who} answers {name}");
        if let Some(choice) = choice.filter(|_| from.id == MODELS) {
            let action = |effort: Option<String>| {
                let choice = Choice {
                    effort,
                    ..choice.clone()
                };
                Action::SetAi(name.to_string(), Some(choice))
            };
            self.show_efforts(choice, action, cx);
        }
        self.refresh_behind_panel(cx);
    }

    /// Build the rows again, with the panel over them left open.
    fn refresh_behind_panel(&mut self, cx: &mut Context<Self>) {
        let panel = self.panel.take();
        self.refresh_in_place(cx);
        self.panel = panel;
    }

    pub(super) fn do_in_chat(&mut self, what: ChatDo, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, _)) = &self.chat else { return };
        let chat = chat.clone();
        match what {
            ChatDo::Delete => self.delete_chat(cx),
            ChatDo::Pin(pinned) => {
                crate::chat::pin(&chat, pinned, cx);
                log::info!(
                    "conversation {}",
                    if pinned { "pinned" } else { "unpinned" }
                );
            }
            ChatDo::Rename => self.edit_chat_name(window, cx),
            ChatDo::AddFiles => self.pick_files(cx),
            ChatDo::Say(text) => chat.update(cx, |chat, cx| chat.say(text.into(), cx)),
            ChatDo::Models(again) => {
                self.list_models(if again { For::Again } else { For::Usual }, cx)
            }
            ChatDo::Model(choice, true) => {
                log::info!("asking {} again", choice.to_text());
                chat.update(cx, |chat, cx| {
                    chat.choice = Some(choice);
                    chat.again(cx);
                });
            }
            ChatDo::Model(choice, false) => {
                self.answer_with(choice.clone(), cx);
                self.show_efforts(&choice, |effort| Action::Chat(ChatDo::Effort(effort)), cx);
            }
            ChatDo::Efforts => self.list_efforts(cx),
            ChatDo::Effort(effort) => {
                if let Some(choice) = self.who_answers(cx) {
                    self.answer_with(Choice { effort, ..choice }, cx);
                }
            }
            ChatDo::Web(on) => {
                let saved = crate::config::change(cx, |doc| prefs::set_bool(doc, "ai_web", on));
                match saved {
                    Ok(()) => log::info!("web search: {on}"),
                    Err(err) => failed("Could not save the settings".into(), &err),
                }
            }
        }
        cx.notify();
    }
}
