//! The extension whose keyword starts the search: what it is asked and what it answers.

use gpui::{Context, ScrollStrategy};
use lamhix_core::plugins::{self, Plugin};
use lamhix_core::{Action, Item};

use super::{Launcher, hide};
use crate::plugin_host;

impl Launcher {
    /// Pass the search to the extension `plugin` (starting it if it isn't running); its
    /// rows replace these when it answers.
    pub(super) fn ask_plugin(&mut self, plugin: Plugin, query: &str, cx: &mut Context<Self>) {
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
}
