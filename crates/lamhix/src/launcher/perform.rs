//! What Enter does: open, copy, paste, run, with the window or from a hotkey without it.

use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, ClipboardItem, Context, ScrollStrategy, SharedString, Window};
use lamhix_core::adjust::Plan as Adjusting;
use lamhix_core::ai::commands;
use lamhix_core::clipboard::{self, Clip, ClipImage};
use lamhix_core::commands::Command;
use lamhix_core::preferences as prefs;
use lamhix_core::tasks::{Plan, TaskDo};
use lamhix_core::undo::Kind;
use lamhix_core::{Action, Glyph, Item, plugins};

use super::{Launcher, UndoHere, find_item, hide, is_visible, search, typed, with_launcher};
use crate::app_control::{Then, failed};
use crate::catalog::{self, Catalog};
use crate::native;
use crate::plugin_host;
use crate::screen_text::For;
use crate::selection::{self, Selected};
use crate::welcome_view::Page;

impl Launcher {
    /// Do an AI command with the text that is selected, and show the answer.
    fn do_with_text(&mut self, command: commands::AiCommand, cx: &mut Context<Self>) {
        if let Some(text) = self.on_text.take() {
            log::info!("{} with {} characters", command.name, text.chars().count());
            let chat = crate::chat::about(command, text, cx);
            self.open_chat(chat, cx);
        }
    }

    /// Have the AI make a scheduled task of `text`, and show it in place of the results.
    fn plan(&mut self, text: String, cx: &mut Context<Self>) {
        if matches!(self.plan, Some((_, Plan::Waiting))) {
            return;
        }
        let typed = self.input.read(cx).text().to_owned();
        self.plan = Some((typed, Plan::Waiting));
        let asked = crate::tasks::work_out(&text, cx);
        self.planning = Some(cx.spawn(async move |this, cx| {
            let plan = match asked.await {
                Ok(asked) => Plan::Understood(asked),
                Err(problem) => Plan::Problem(problem),
            };
            this.update(cx, |this, cx| {
                if let Some((_, now)) = &mut this.plan {
                    *now = plan;
                    this.refresh(cx);
                }
            })
            .ok();
        }));
        self.refresh(cx);
    }

    /// Have the AI work out which settings `text` changes, and show it in place of the results.
    fn adjust(&mut self, text: String, cx: &mut Context<Self>) {
        if matches!(self.adjusting, Some((_, Adjusting::Waiting))) {
            return;
        }
        let typed = self.input.read(cx).text().to_owned();
        self.adjusting = Some((typed, Adjusting::Waiting));
        let asked = crate::adjust::work_out(&text, cx);
        self.adjustment = Some(cx.spawn(async move |this, cx| {
            let plan = asked.await;
            this.update(cx, |this, cx| {
                if let Some((_, now)) = &mut this.adjusting {
                    *now = plan;
                    this.refresh(cx);
                }
            })
            .ok();
        }));
        self.refresh(cx);
    }

    /// Without an AI its settings come first: true then.
    fn needs_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let missing = crate::config::get(cx).ai_provider().is_none();
        if missing {
            self.open_settings(Some("ai"), window, cx);
        }
        missing
    }

    /// The conversations, at the latest one.
    pub(super) fn open_ai(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.needs_ai(window, cx) {
            let chat = crate::chat::latest(cx);
            self.open_chat(chat, cx);
        }
    }

    pub(super) fn launch(&mut self, ix: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.is_some() || self.chat.is_some() || self.conversion.is_some() {
            return;
        }
        let Some(item) = self.items.get(ix).cloned() else {
            return;
        };
        if item.confirm && self.armed != Some(ix) {
            self.selected = ix;
            self.armed = Some(ix);
            cx.notify();
            return;
        }
        self.armed = None;
        let action = item.action.clone();
        self.perform(item, action, window, cx);
    }

    /// Take back a change from the list of them, or the last one.
    fn undo(&mut self, id: Option<u64>, window: &mut Window, cx: &mut Context<Self>) {
        crate::undo::gather(cx);
        if crate::undo::list(cx).is_empty() {
            self.hide(window, cx);
            let hint = "What you delete, replace, move or set can be taken back for a day.";
            native::notify(lamhix_core::undo::NOTHING.into(), hint.into());
            return;
        }
        let elsewhere = crate::undo::is_elsewhere(id, cx);
        if id.is_none() || elsewhere {
            self.hide(window, cx);
        }
        let undone = crate::undo::run(id, cx);
        if id.is_some() {
            let selected = self.selected;
            self.refresh(cx);
            self.selected = selected.min(self.items.len().saturating_sub(1));
        } else if let Some(undone) = undone.filter(|_| !elsewhere) {
            // Nothing on the screen shows it.
            native::notify("Undone".into(), undone);
        }
    }

    /// Ctrl+Z / Cmd+Z: take back what was last changed since the launcher is open.
    pub(super) fn undo_here(&mut self, _: &UndoHere, _window: &mut Window, cx: &mut Context<Self>) {
        let place = match crate::undo::last_here(self.shown_at, cx).map(|change| &change.kind) {
            Some(Kind::Chat(_, place)) => Some(*place),
            _ => None,
        };
        if crate::undo::run_here(self.shown_at, cx).is_none() {
            return;
        }
        // What it says was changed isn't any more.
        self.adjusting = None;
        let all = crate::chat::all(cx);
        match place
            .and_then(|place| all.get(place).or(all.last()))
            .cloned()
        {
            Some(chat) if self.chat.is_some() => self.open_chat(chat, cx),
            _ if self.chat.is_some() => cx.notify(),
            _ => self.refresh_in_place(cx),
        }
    }

    /// Do `action` for `item` (its Enter action, or one from the action panel).
    pub(super) fn perform(
        &mut self,
        item: Item,
        action: Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let result = match &action {
            Action::Reveal(path) => lamhix_core::reveal(path),
            Action::TogglePin(id) => {
                let id = id.clone();
                self.catalog.update(cx, |catalog, _| {
                    catalog.change_frecency(|f| {
                        let pinned = f.toggle_pin(&id);
                        log::info!("{} {id}", if pinned { "pinned" } else { "unpinned" });
                    })
                });
                crate::sync::look(cx);
                self.refresh(cx);
                return;
            }
            Action::Forget(id) => {
                let id = id.clone();
                let usage = self.catalog.read(cx).frecency.usage(&id);
                self.catalog
                    .update(cx, |catalog, _| catalog.change_frecency(|f| f.forget(&id)));
                if let Some(usage) = usage {
                    let title = format!("Reset the ranking of {}", item.title);
                    crate::undo::add(title, Kind::Ranking(id, usage), cx);
                }
                self.refresh(cx);
                return;
            }
            Action::SetHotkey(_) => {
                self.record_hotkey(item, None, cx);
                return;
            }
            Action::AddHotkeyStep(id) => {
                let first = crate::config::get(cx).hotkeys.get(id).cloned();
                self.record_hotkey(item, first, cx);
                return;
            }
            Action::RemoveHotkey(id) => {
                match crate::config::change(cx, |doc| prefs::remove_entry(doc, "hotkeys", id)) {
                    Ok(()) => log::info!("hotkey for {id} removed"),
                    Err(err) => failed("Could not save the settings".into(), &err),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::SetName(_) => {
                self.edit_name(item, window, cx);
                return;
            }
            Action::OpenWorkspace(name) => crate::workspace::open(name, cx),
            Action::SaveWorkspace(name) => {
                self.save_workspace(name, window, cx);
                return;
            }
            Action::RenameWorkspace(_) => {
                self.edit_workspace_name(item, window, cx);
                return;
            }
            Action::DeleteWorkspace(name) => {
                match crate::config::change(cx, |doc| prefs::remove_workspace(doc, name)) {
                    Ok(()) => log::info!("workspace {name} deleted"),
                    Err(err) => failed("Could not save the settings".into(), &err),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::InstallExtension(id) => {
                if let Err(err) = plugin_host::install(id, cx) {
                    failed(format!("Could not install {}", item.title), &err);
                    return;
                }
                let typed = self.input.read(cx).text().trim().to_owned();
                if item.kind == "Store" && !typed.contains(' ') {
                    // Found by what it is for: go on with that.
                    self.input
                        .update(cx, |input, cx| input.set_text(&format!("{typed} "), cx));
                } else {
                    self.refresh_in_place(cx);
                }
                return;
            }
            Action::RemoveExtension(id) => {
                match plugin_host::remove(id, cx) {
                    Ok(()) => {
                        let title = format!("Removed the extension {}", item.title);
                        crate::undo::add(title, Kind::Extension(id.clone()), cx);
                    }
                    Err(err) => failed(format!("Could not remove {}", item.title), &err),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::CloseWindow(id) => {
                native::close_window(*id);
                self.windows.retain(|w| w.id != *id);
                self.refresh(cx);
                return;
            }
            Action::DeleteClip(id) => {
                if clipboard::is_from_device(id) {
                    crate::devices::remove_clip(id, cx);
                } else {
                    crate::clipboard_watch::remove(id, cx);
                }
                let selected = self.selected;
                self.refresh(cx);
                // Stay where it was, to go through a list.
                self.selected = selected.min(self.items.len().saturating_sub(1));
                self.scroll
                    .scroll_to_item(self.selected, ScrollStrategy::Nearest);
                return;
            }
            Action::PinClip(id, pinned) => {
                if clipboard::is_from_device(id) {
                    crate::devices::set_pinned(id, *pinned, cx);
                } else {
                    crate::clipboard_watch::set_pinned(id, *pinned, cx);
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::PasteClip(clip) | Action::CopyClip(clip) => {
                let paste = matches!(action, Action::PasteClip(_));
                if !clipboard::is_from_device(clip.id()) {
                    self.hide(window, cx);
                    copy_clip(clip, paste, cx);
                } else if crate::devices::stop(clip.id(), cx) {
                    self.refresh_in_place(cx);
                } else {
                    self.hide(window, cx);
                    crate::devices::take(clip, paste, cx);
                }
                return;
            }
            Action::Kill(pids, name) => {
                match lamhix_core::processes::kill_listed(pids, name) {
                    Ok(()) => log::info!("ended {} ({pids:?})", item.title),
                    Err(err) => failed(format!("Could not end {}", item.title), &err),
                }
                // Look again, so what was ended leaves the list.
                self.processes = None;
                self.refresh(cx);
                return;
            }
            Action::Quit(app) => {
                crate::app_control::quit((**app).clone(), Then::Nothing, cx);
                Ok(())
            }
            Action::Relaunch(app) => {
                crate::app_control::quit((**app).clone(), Then::Launch, cx);
                Ok(())
            }
            Action::ForceQuit(app) => {
                crate::app_control::force_quit(app);
                Ok(())
            }
            Action::RunAsAdmin(app) => {
                crate::app_control::run_as_admin((**app).clone());
                Ok(())
            }
            Action::Uninstall(app, how) => {
                crate::app_control::uninstall((**app).clone(), how.clone(), cx);
                Ok(())
            }
            Action::Launch(app) => lamhix_core::launch(app),
            Action::Open(target) => lamhix_core::open_target(target),
            Action::Copy(text) => {
                if clipboard::is_from_device(&item.id) || item.id == "tool:password" {
                    crate::clipboard_watch::stays_here(&Clip::text(text.clone(), 0), cx);
                }
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                Ok(())
            }
            Action::SetQuery(text) => {
                let text = text.clone();
                self.close_chat(cx);
                self.input.update(cx, |input, cx| input.set_text(&text, cx));
                return;
            }
            Action::Run(command) if command.is_system() => {
                // Hide first: locking or sleeping with the launcher up looks broken.
                self.hide(window, cx);
                lamhix_core::commands::run_system(*command)
            }
            Action::Run(command) => {
                self.run_own(*command, window, cx);
                return;
            }
            Action::Focus(id) => {
                native::focus_window(*id);
                Ok(())
            }
            Action::StartTimer(seconds, label) => {
                crate::timers::start(*seconds, label.clone(), cx);
                Ok(())
            }
            Action::CancelTimer(id) => {
                crate::timers::cancel(*id, cx);
                self.input.update(cx, |input, cx| input.clear(cx));
                return;
            }
            Action::Plugin { action: id, .. } => {
                let query = self.input.read(cx).text().to_owned();
                if let Some((session, _)) = &mut self.plugin {
                    let rest = plugins::mode(&query, std::slice::from_ref(&session.plugin))
                        .map_or(String::new(), |(_, rest)| rest.to_string());
                    if let Err(err) = session.act(id, &rest) {
                        self.items = vec![plugins::problem(&session.plugin, &format!("{err:#}"))];
                        cx.notify();
                    }
                }
                return;
            }
            Action::Ask(wish) if self.on_text.is_some() => {
                self.do_with_text(commands::typed(wish), cx);
                return;
            }
            Action::Ask(question) => {
                let chat = match question.as_str() {
                    "" => crate::chat::latest(cx),
                    _ => crate::chat::ask(question.clone(), cx),
                };
                self.open_chat(chat, cx);
                return;
            }
            Action::Chat(what) => {
                self.do_in_chat(what.clone(), window, cx);
                return;
            }
            Action::AskFiles(files) => {
                let chat = crate::chat::with_files(Vec::new(), cx);
                self.open_chat(chat, cx);
                self.attach(files.clone(), cx);
                return;
            }
            Action::Convert(files, wish) => {
                let open = match files.is_empty() {
                    true => crate::convert::working(cx),
                    false => None,
                };
                let open = open.unwrap_or_else(|| crate::convert::new(files.clone(), *wish, cx));
                self.open_conversion(open, cx);
                return;
            }
            Action::ConvertSelected(wish) => {
                self.hide(window, cx);
                convert_selected(*wish, true, cx);
                return;
            }
            Action::ChooseAi(name) => {
                self.list_models(super::chat_picks::For::Command(name.clone()), cx);
                return;
            }
            Action::SetAi(name, choice) => {
                self.set_command_ai(name, choice.as_ref(), cx);
                return;
            }
            Action::AskAbout(name) => {
                let theirs = &crate::config::get(cx).ai_commands;
                match commands::find(name, theirs).filter(|_| self.on_text.is_some()) {
                    Some(command) => self.do_with_text(command, cx),
                    None => {
                        self.hide(window, cx);
                        ask_about(name.clone(), true, cx);
                    }
                }
                self.catalog
                    .update(cx, |catalog, _| catalog.record_launch(&item.id));
                return;
            }
            Action::Undo(id) => {
                self.undo(*id, window, cx);
                return;
            }
            Action::Plan(text) => {
                self.plan(text.clone(), cx);
                return;
            }
            Action::Adjust(text) => {
                self.adjust(text.clone(), cx);
                return;
            }
            Action::Change(changes) => {
                let made = crate::adjust::make(changes.clone(), cx);
                if let Some((_, plan)) = self.adjusting.as_mut().filter(|_| !made.is_empty()) {
                    *plan = Adjusting::Done(made);
                }
                self.refresh(cx);
                return;
            }
            Action::Schedule(task) => {
                crate::tasks::add((**task).clone(), self.changing.take(), cx);
                // In sight, with its time.
                let list = lamhix_core::tasks::PREFIX;
                self.input.update(cx, |input, cx| input.set_text(list, cx));
                return;
            }
            Action::Task(id, what) => {
                let id = *id;
                match what {
                    TaskDo::Run => {
                        self.hide(window, cx);
                        crate::tasks::run_now(id, cx);
                        return;
                    }
                    TaskDo::Read => {
                        match crate::chat::of_task(id, cx) {
                            Some(chat) => self.open_chat(chat, cx),
                            None => log::info!("the answers of task {id} are gone"),
                        }
                        return;
                    }
                    TaskDo::Change(query) => {
                        let query = query.clone();
                        self.input
                            .update(cx, |input, cx| input.set_text(&query, cx));
                        self.changing = Some(id);
                        return;
                    }
                    TaskDo::Pause(paused) => crate::tasks::pause(id, *paused, cx),
                    TaskDo::SkipLate(skip) => crate::tasks::skip_late(id, *skip, cx),
                    TaskDo::Delete => crate::tasks::delete(id, cx),
                }
                self.refresh_in_place(cx);
                return;
            }
            Action::ForgetChanges => {
                crate::undo::forget(cx);
                self.refresh(cx);
                return;
            }
            Action::Replace(text) => {
                let chat = self.chat.as_ref().map(|(chat, _)| chat.read(cx));
                if let Some(before) = chat.and_then(|chat| chat.selected()) {
                    crate::undo::replaced(before, text.clone(), cx);
                }
                self.hide(window, cx);
                replace_selection(text.clone(), cx);
                return;
            }
            Action::Script(run) => {
                self.run_script(run.clone(), window, cx);
                self.catalog
                    .update(cx, |catalog, _| catalog.record_launch(&item.id));
                return;
            }
            Action::Paste(text) if clipboard::is_from_device(&item.id) => {
                self.hide(window, cx);
                let text = Clip::text(text.clone(), 0);
                crate::devices::take(&text, true, cx);
                return;
            }
            Action::Paste(text) => {
                cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                self.hide(window, cx);
                paste_soon(cx);
                Ok(())
            }
        };
        match result {
            Ok(()) => {
                log::info!("{} {}", action.verb(), item.id);
                // Remember what was picked, not one-off answers (a password, a clip).
                let remember = action == item.action
                    && matches!(
                        item.action,
                        Action::Launch(_)
                            | Action::Open(_)
                            | Action::Run(_)
                            | Action::OpenWorkspace(_)
                    )
                    || item.id.starts_with("emoji:")
                    || item.id.starts_with("snippet:");
                if remember {
                    self.catalog
                        .update(cx, |catalog, _| catalog.record_launch(&item.id));
                }
            }
            Err(err) => failed(format!("Could not {} {}", action.verb(), item.title), &err),
        }
        self.hide(window, cx);
    }

    /// Run a script command; what happens to its output depends on the script.
    fn run_script(
        &mut self,
        run: lamhix_core::script_commands::Run,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if run.output != lamhix_core::script_commands::Output::Show {
            self.hide(window, cx);
            run_script_hidden(run, cx);
            return;
        }
        log::info!("run script {}", run.path.display());
        let task = crate::script_runner::run(&run, cx);
        // Show: the rows become its output once it finishes.
        let title: SharedString = run.title.clone().into();
        self.output = Some(title.clone());
        self.panel = None;
        self.items = vec![
            Item::new(
                "script:running",
                format!("Running {title}…"),
                Action::Copy(String::new()),
            )
            .kind("Script")
            .glyph(Glyph::Text("›_".into())),
        ];
        self.selected = 0;
        cx.notify();
        self.script = Some(cx.spawn(async move |this, cx| {
            let finished = task.await;
            this.update(cx, |this, cx| {
                let mut items: Vec<Item> = finished
                    .lines()
                    .into_iter()
                    .take(500)
                    .enumerate()
                    .map(|(i, line)| {
                        Item::new(format!("output:{i}"), &line, Action::Copy(line.clone()))
                            .kind("Output")
                    })
                    .collect();
                // It may be anything, a password too: only for the test runners.
                log::debug!(
                    "script output: {}",
                    items.first().map_or("(none)", |item| item.title.as_str())
                );
                if !finished.ok {
                    let error = finished.error();
                    items.push(
                        Item::new(
                            "output:error",
                            &error,
                            Action::Copy(finished.stderr.clone()),
                        )
                        .subtitle(format!("{} stopped with an error", run.title))
                        .kind("Error")
                        .glyph(Glyph::Text("!".into())),
                    );
                } else if items.is_empty() {
                    items.push(
                        Item::new(
                            "output:none",
                            "Finished, with nothing to show",
                            Action::Copy(String::new()),
                        )
                        .kind("Script")
                        .glyph(Glyph::Text("✓".into())),
                    );
                }
                this.items = items;
                this.selected = 0;
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        }));
    }

    /// Commands that act on Lamhix itself.
    fn run_own(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        log::info!("run {command:?}");
        match command {
            Command::Quit => cx.quit(),
            Command::Rescan => {
                self.catalog.update(cx, |_, cx| Catalog::rescan(cx));
                self.input.update(cx, |input, cx| input.clear(cx));
            }
            Command::ToggleAutostart => {
                let enable = !crate::autostart::is_enabled();
                match crate::autostart::set_enabled(enable) {
                    Ok(()) => log::info!("start at login: {enable}"),
                    Err(err) => failed("Could not change start at login".into(), &err),
                }
                crate::tray::sync(cx);
                self.hide(window, cx);
            }
            Command::OpenSettings(at) => self.open_settings(at, window, cx),
            Command::OpenScriptsFolder => {
                if let Err(err) = crate::script_runner::open_dir(cx) {
                    failed("Could not open the scripts folder".into(), &err);
                }
                self.hide(window, cx);
            }
            Command::OpenExtensionsFolder => {
                if let Err(err) = crate::plugin_host::open_dir(cx) {
                    failed("Could not open the extensions folder".into(), &err);
                }
                self.hide(window, cx);
            }
            Command::PlaceOnGrid => self.open_grid(window, cx),
            Command::SavePlace => self.open_settings(Some("place"), window, cx),
            Command::Place(placement) => {
                self.hide(window, cx);
                crate::move_windows::run(crate::move_windows::order(placement, false, cx));
            }
            Command::FixLayout => {
                self.hide(window, cx);
                // Give focus a moment to return to the app the text is in.
                cx.spawn(async move |_, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(150))
                        .await;
                    cx.update(crate::fix_layout::run);
                })
                .detach();
            }
            Command::SelectedText => {
                self.hide(window, cx);
                pick_for_text(true, cx);
            }
            Command::ConvertFiles => {
                self.hide(window, cx);
                convert_selected(None, true, cx);
            }
            Command::ScreenText => {
                self.hide(window, cx);
                pick_screen(For::Text, true, cx);
            }
            Command::AskScreen => {
                if self.needs_ai(window, cx) {
                    return;
                }
                self.hide(window, cx);
                pick_screen(For::Ai(None), true, cx);
            }
            Command::AiWrite => {
                if self.needs_ai(window, cx) {
                    return;
                }
                let chat = crate::chat::write(cx);
                self.open_chat(chat, cx);
            }
            Command::UndoLast => self.undo(None, window, cx),
            Command::ClearClipboard => {
                crate::clipboard_watch::clear(cx);
                self.input.update(cx, |input, cx| input.clear(cx));
            }
            Command::PasteFromDevice => {
                self.hide(window, cx);
                crate::devices::paste_latest(cx);
            }
            Command::ToggleSharing => {
                self.hide(window, cx);
                crate::devices::toggle_sharing(cx);
            }
            Command::ExportSettings => self.export_settings(window, cx),
            Command::ImportSettings => self.import_settings(window, cx),
            Command::AllowWindows => {
                native::allow_windows();
                self.hide(window, cx);
            }
            Command::ApplyImport => self.apply_import(cx),
            Command::WelcomeTour => self.open_intro(Page::Tour(0), window, cx),
            Command::CheckForUpdates => {
                crate::updater::check_now(cx);
                self.hide(window, cx);
            }
            other => log::warn!("{other:?} is not available yet"),
        }
    }
}

/// A result's own hotkey was pressed: do what Enter does on it, showing the launcher only
/// when there is something to see.
pub fn run_hotkey(id: &str, pressed_at: Instant, cx: &mut App) {
    let Some(item) = find_item(id, cx) else {
        log::warn!("hotkey for {id}, which is gone");
        native::notify(
            "Nothing to open".into(),
            "What this hotkey was for is gone. Change it in Lamhix's settings, under Hotkeys."
                .into(),
        );
        return;
    };
    log::info!("hotkey for {id}");
    let result = match &item.action {
        Action::SetQuery(text) => {
            // Pressed again, it closes, as the launcher's own hotkey does.
            if is_visible(cx) && typed(cx).as_deref() == Some(text) {
                hide(cx);
            } else {
                search(text.clone(), pressed_at, cx);
            }
            Ok(())
        }
        // Restart, shut down…: still ask, with the first Enter already given.
        _ if item.confirm => {
            search(item.title.clone(), pressed_at, cx);
            with_launcher(cx, move |launcher, _, cx| launcher.arm(&item.id, cx));
            return;
        }
        Action::Run(Command::Place(placement)) => {
            if !is_visible(cx) {
                native::remember_front_window();
            }
            hide(cx);
            crate::move_windows::run(crate::move_windows::order(*placement, true, cx));
            Ok(())
        }
        Action::Run(command) if command.is_system() => {
            hide(cx);
            lamhix_core::commands::run_system(*command)
        }
        Action::Run(Command::PasteFromDevice) => {
            hide(cx);
            crate::devices::paste_latest(cx);
            Ok(())
        }
        Action::Run(Command::ToggleSharing) => {
            crate::devices::toggle_sharing(cx);
            Ok(())
        }
        Action::Run(Command::ScreenText) => {
            let shown = is_visible(cx);
            hide(cx);
            pick_screen(For::Text, shown, cx);
            Ok(())
        }
        Action::Run(Command::AskScreen) => {
            let shown = is_visible(cx);
            if has_ai(cx) {
                // Into the conversation in sight, if there is one.
                let open = super::left_chat(cx).filter(|_| shown);
                hide(cx);
                pick_screen(For::Ai(open), shown, cx);
            }
            Ok(())
        }
        Action::Run(Command::AiWrite) => {
            if has_ai(cx) {
                let chat = crate::chat::write(cx);
                super::show_chat(chat, cx);
            }
            Ok(())
        }
        Action::Run(Command::SelectedText) => {
            let shown = is_visible(cx);
            hide(cx);
            pick_for_text(shown, cx);
            Ok(())
        }
        Action::Run(Command::ConvertFiles) => {
            let shown = is_visible(cx);
            hide(cx);
            convert_selected(None, shown, cx);
            Ok(())
        }
        Action::Run(Command::FixLayout) => {
            // In Lamhix itself, what is typed there is what needs fixing.
            match typed(cx).filter(|_| is_visible(cx)) {
                Some(text) => {
                    let installed = native::keyboards_installed();
                    if let Some(fixed) = lamhix_core::layouts::fix(&text, &installed) {
                        search(fixed, pressed_at, cx);
                    }
                }
                None => crate::fix_layout::run(cx),
            }
            Ok(())
        }
        Action::Script(run) if run.output != lamhix_core::script_commands::Output::Show => {
            hide(cx);
            run_script_hidden(run.clone(), cx);
            Ok(())
        }
        Action::Run(_) | Action::Script(_) => {
            search(String::new(), pressed_at, cx);
            with_launcher(cx, move |launcher, window, cx| {
                let action = item.action.clone();
                launcher.perform(item, action, window, cx)
            });
            return;
        }
        Action::AskAbout(name) => {
            let shown = is_visible(cx);
            hide(cx);
            ask_about(name.clone(), shown, cx);
            Ok(())
        }
        Action::Ask(_) => {
            let chat = crate::chat::latest(cx);
            super::show_chat(chat, cx);
            Ok(())
        }
        Action::OpenWorkspace(name) => {
            hide(cx);
            crate::workspace::open(name, cx)
        }
        Action::Launch(app) => {
            hide(cx);
            // Already open: go to it rather than open it again. macOS does that itself.
            let windows = if cfg!(target_os = "macos") {
                Vec::new()
            } else {
                native::list_windows(&catalog::get(cx).read(cx).apps)
            };
            match lamhix_core::open_windows::of_app(&app.name, &windows) {
                Some(window) => {
                    native::focus_window(window.id);
                    Ok(())
                }
                None => lamhix_core::launch(app),
            }
        }
        Action::Open(target) => {
            hide(cx);
            lamhix_core::open_target(target)
        }
        Action::Paste(text) => {
            hide(cx);
            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
            paste_soon(cx);
            Ok(())
        }
        other => Err(anyhow::anyhow!("{} has no hotkey", other.verb())),
    };
    match result {
        Ok(()) => catalog::get(cx).update(cx, |catalog, _| catalog.record_launch(id)),
        Err(err) => failed(
            format!("Could not {} {}", item.action.verb(), item.title),
            &err,
        ),
    }
}

/// Pick a part of the screen, once the launcher (if it was `shown`) is no longer on it.
pub(super) fn pick_screen(purpose: For, shown: bool, cx: &mut App) {
    cx.spawn(async move |cx| {
        if shown {
            cx.background_executor()
                .timer(Duration::from_millis(150))
                .await;
        }
        cx.update(|cx| crate::screen_text::run(purpose, cx));
    })
    .detach();
}

/// Do an AI command with the text selected in the app in front, and show the answer.
fn ask_about(name: String, shown: bool, cx: &mut App) {
    let theirs = &crate::config::get(cx).ai_commands;
    let Some(command) = commands::find(&name, theirs) else {
        return;
    };
    with_selection(shown, cx, move |selected, cx| {
        let text = match selected {
            Some(Selected::Text(text)) => text,
            Some(Selected::Files(files)) => return ask_about_files(files, cx),
            None => {
                native::notify("Nothing selected".into(), "Select some text first.".into());
                return;
            }
        };
        log::info!("{} with {} characters", command.name, text.chars().count());
        let chat = crate::chat::about(command, text, cx);
        super::show_chat(chat, cx);
    });
}

/// Files selected in a file manager: what to ask about them is typed next.
fn ask_about_files(files: Vec<std::path::PathBuf>, cx: &mut App) {
    log::info!("files to ask about: {}", files.len());
    let chat = crate::chat::new(cx);
    super::show_chat(chat, cx);
    with_launcher(cx, |launcher, _, cx| launcher.attach(files, cx));
}

/// Whether an AI was chosen. If not, that comes first: its settings are shown.
fn has_ai(cx: &mut App) -> bool {
    if crate::config::get(cx).ai_provider().is_some() {
        return true;
    }
    search(String::new(), Instant::now(), cx);
    with_launcher(cx, |launcher, window, cx| {
        launcher.open_settings(Some("ai"), window, cx)
    });
    false
}

/// Show the AI commands for the text selected in the app in front.
fn pick_for_text(shown: bool, cx: &mut App) {
    if !has_ai(cx) {
        return;
    }
    with_selection(shown, cx, |selected, cx| match selected {
        Some(Selected::Text(text)) => {
            log::info!("commands for {} characters", text.chars().count());
            super::show_for_text(text, cx);
        }
        Some(Selected::Files(files)) => ask_about_files(files, cx),
        // Then something new is written there.
        None => {
            let chat = crate::chat::write(cx);
            super::show_chat(chat, cx);
        }
    });
}

/// Turn the files selected in the file manager into another kind.
fn convert_selected(wish: Option<lamhix_core::convert::Wish>, shown: bool, cx: &mut App) {
    if !selection::begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        if shown {
            selection::pause(cx, 150).await;
        }
        let files = selection::files(cx).await;
        cx.update(|cx| {
            selection::end(cx);
            Launcher::show_conversion(files, wish, cx);
        });
    })
    .detach();
}

/// Read what is selected in the app in front, once the launcher (if it was `shown`) is out
/// of the way, and go on with it.
fn with_selection(
    shown: bool,
    cx: &mut App,
    then: impl FnOnce(Option<Selected>, &mut App) + 'static,
) {
    if !selection::begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        if shown {
            selection::pause(cx, 150).await;
        }
        let selected = selection::read(cx).await;
        cx.update(|cx| {
            selection::end(cx);
            if selected.is_none() {
                log::info!("nothing is selected");
            }
            then(selected, cx);
        });
    })
    .detach();
}

/// Paste `text` over what is selected in the app that gets the focus back.
fn replace_selection(text: String, cx: &mut App) {
    if !selection::begin(cx) {
        return;
    }
    cx.spawn(async move |cx| {
        selection::pause(cx, 120).await;
        log::info!(
            "replaced the selection with {} characters",
            text.chars().count()
        );
        selection::replace(text, cx).await;
        cx.update(selection::end);
    })
    .detach();
}

/// Wait until the keys of the hotkey that got us here are up (at most a second).
pub(crate) async fn keys_released(cx: &gpui::AsyncApp) {
    for _ in 0..100 {
        if !native::modifiers_held() {
            break;
        }
        cx.background_executor()
            .timer(Duration::from_millis(10))
            .await;
    }
}

/// Paste into the app in front, once it has the focus back and no hotkey is held down.
pub(crate) fn paste_soon(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        keys_released(cx).await;
        native::paste_keystroke();
    })
    .detach();
}

/// Put a copied image or files on the clipboard again, and paste them if `paste`.
fn copy_clip(clip: &Clip, paste: bool, cx: &mut App) {
    if let Some(path) = clip.image.as_ref().and_then(ClipImage::full) {
        let ready = cx.background_spawn(async move { crate::clip_images::load(&path) });
        cx.spawn(async move |cx| match ready.await {
            Ok(ready) => cx.update(|cx| {
                crate::clip_images::copy(ready, cx);
                if paste {
                    paste_soon(cx);
                }
            }),
            Err(err) => {
                failed("Could not paste the image".into(), &err);
            }
        })
        .detach();
        return;
    }
    let there: Vec<String> = clip
        .files
        .iter()
        .filter(|file| Path::new(file).exists())
        .cloned()
        .collect();
    if there.is_empty() {
        native::notify(
            "Nothing to paste".into(),
            "The files you copied were moved or deleted.".into(),
        );
        return;
    }
    native::write_files(&there, cx);
    if paste {
        paste_soon(cx);
    }
}

/// Run a script whose output isn't listed; copy or paste what it prints if it asks to.
fn run_script_hidden(run: lamhix_core::script_commands::Run, cx: &mut App) {
    use lamhix_core::script_commands::Output;
    log::info!("run script {}", run.path.display());
    let task = crate::script_runner::run(&run, cx);
    cx.spawn(async move |cx| {
        let finished = task.await;
        if !finished.ok {
            log::error!("script {} failed: {}", run.title, finished.stderr.trim());
            crate::script_runner::notify(format!("{} failed", run.title), finished.error());
            return;
        }
        let text = finished.stdout.trim_end().to_string();
        log::info!("script {} finished", run.title);
        match run.output {
            Output::Copy if !text.is_empty() => {
                cx.update(|cx| native::copy_text(text.clone(), cx));
                let preview: String = text.chars().take(120).collect();
                crate::script_runner::notify(format!("Copied: {}", run.title), preview);
            }
            Output::Paste if !text.is_empty() => {
                cx.update(|cx| native::copy_text(text, cx));
                keys_released(cx).await;
                native::paste_keystroke();
            }
            _ => {}
        }
    })
    .detach();
}
