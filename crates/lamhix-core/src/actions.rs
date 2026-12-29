//! The action panel (Ctrl+K / Cmd+K): everything you can do with a result besides Enter.

use crate::apps::Launch;
use crate::frecency::Frecency;
use crate::items::{Action, Item};
use crate::shortcuts::{self, Shortcuts};
use crate::uninstall::Uninstall;

/// What can be done with an app right now, looked up when its actions open.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppState {
    /// It runs, and can be told to quit.
    pub running: bool,
    /// Windows can start it as administrator.
    pub admin: bool,
    pub uninstall: Option<Uninstall>,
}

/// Actions for `item`, its Enter action first. `state` is for an app's; with an AI it can be
/// scheduled.
pub fn for_item(
    item: &Item,
    frecency: &Frecency,
    shortcuts: Shortcuts,
    state: &AppState,
    has_ai: bool,
) -> Vec<(String, Action)> {
    let mut actions = vec![(title_case(item.action.verb()), item.action.clone())];
    // Its own come from the app, which has the task.
    if matches!(item.action, Action::Task(..)) {
        return actions;
    }
    match &item.action {
        Action::Launch(app) => {
            if state.admin {
                let action = Action::RunAsAdmin(app.clone());
                actions.push(("Run as administrator".into(), action));
            }
            if state.running {
                actions.push(("Quit completely".into(), Action::Quit(app.clone())));
                actions.push(("Restart".into(), Action::Relaunch(app.clone())));
                actions.push(("Force quit".into(), Action::ForceQuit(app.clone())));
            }
            if let Launch::Open(path) = &app.launch {
                let path = path.to_string_lossy();
                // Windows' own list of apps isn't a folder, but the program is in one.
                let file = match &app.program {
                    _ if !path.starts_with("shell:") => Some(path.into_owned()),
                    Some(program) if !app.packaged => Some(program.clone()),
                    _ => None,
                };
                if let Some(file) = file {
                    actions.push(("Show in folder".into(), Action::Reveal(file)));
                }
            }
            actions.push(("Copy name".into(), Action::Copy(app.name.clone())));
        }
        Action::Open(target) if target.contains("://") || target.starts_with("ms-settings:") => {
            actions.push(("Copy link".into(), Action::Copy(target.clone())));
        }
        Action::Open(path) => {
            actions.push(("Show in folder".into(), Action::Reveal(path.clone())));
            actions.push(("Copy path".into(), Action::Copy(path.clone())));
        }
        Action::Paste(text) => {
            actions.push(("Copy without pasting".into(), Action::Copy(text.clone())));
        }
        Action::PasteClip(clip) => {
            let copy = Action::CopyClip(clip.clone());
            actions.push(("Copy without pasting".into(), copy));
            if let Some(path) = clip.image.as_ref().and_then(|image| image.full()) {
                let path = path.to_string_lossy().into_owned();
                actions.push(("Open image".into(), Action::Open(path)));
            }
            // Files on another computer have no place here.
            if let Some(path) = clip.files.first()
                && clip.remote.is_none()
            {
                actions.push(("Show in folder".into(), Action::Reveal(path.clone())));
                actions.push(("Copy path".into(), Action::Copy(clip.files.join("\n"))));
            }
        }
        Action::Undo(Some(_)) => {
            actions.push(("Clear this list".into(), Action::ForgetChanges));
        }
        Action::Copy(text) => actions.push(("Paste".into(), Action::Paste(text.clone()))),
        Action::OpenWorkspace(name) => {
            actions.push((
                "Save the windows open now".into(),
                Action::SaveWorkspace(name.clone()),
            ));
            actions.push(("Rename…".into(), Action::RenameWorkspace(name.clone())));
            actions.push(("Delete".into(), Action::DeleteWorkspace(name.clone())));
        }
        Action::Focus(id) => actions.push(("Close window".into(), Action::CloseWindow(*id))),
        _ => {}
    }
    // From the store, in its list or in a search.
    let extension = match item.kind {
        "Installed" | "Update" => item.id.strip_prefix("store:"),
        _ => None,
    };
    if let Some(id) = extension {
        actions.push((
            "Remove (what it saved stays)".into(),
            Action::RemoveExtension(id.into()),
        ));
    }
    if item.id.starts_with("clip:") {
        let pin = if item.pinned { "Unpin" } else { "Pin to top" };
        actions.push((pin.into(), Action::PinClip(item.id.clone(), !item.pinned)));
        actions.push((
            "Delete from history".into(),
            Action::DeleteClip(item.id.clone()),
        ));
    }
    if has_ai && crate::tasks::allowed(item) {
        let query = format!("{}{} tomorrow at 9:00", crate::tasks::PREFIX, item.title);
        actions.push(("Schedule…".into(), Action::SetQuery(query)));
    }
    // Things you can come back to can be pinned and have their ranking reset.
    if matches!(
        item.action,
        Action::Launch(_)
            | Action::Open(_)
            | Action::Run(_)
            | Action::Script(_)
            | Action::OpenWorkspace(_)
    ) {
        let pin = if frecency.is_pinned(&item.id) {
            "Unpin"
        } else {
            "Pin to top"
        };
        actions.push((pin.into(), Action::TogglePin(item.id.clone())));
        if frecency.usage(&item.id).is_some() {
            actions.push(("Reset ranking".into(), Action::Forget(item.id.clone())));
        }
    }
    if shortcuts::allowed(item) {
        let id = item.id.clone();
        match shortcuts.hotkeys.get(&id) {
            Some(keys) => {
                actions.push((
                    format!("Change hotkey ({keys})…"),
                    Action::SetHotkey(id.clone()),
                ));
                if !keys.contains(shortcuts::THEN) {
                    actions.push((
                        format!("Add a second key ({keys} then…)"),
                        Action::AddHotkeyStep(id.clone()),
                    ));
                }
                actions.push(("Remove hotkey".into(), Action::RemoveHotkey(id.clone())));
            }
            None => actions.push(("Set hotkey…".into(), Action::SetHotkey(id.clone()))),
        }
        let name = match shortcuts.names.get(&id) {
            Some(name) => format!("Change short name ({name})…"),
            None => "Set short name…".into(),
        };
        actions.push((name, Action::SetName(id)));
    }
    // Last, away from what you use every day.
    if let (Action::Launch(app), Some(how)) = (&item.action, &state.uninstall) {
        let label = match how {
            Uninstall::Program { name, .. } if *name != app.name => format!("Uninstall {name}…"),
            Uninstall::Trash { .. } => "Move to Trash".into(),
            _ => "Uninstall…".into(),
        };
        actions.push((label, Action::Uninstall(app.clone(), how.clone())));
    }
    actions
}

fn title_case(verb: &str) -> String {
    let mut chars = verb.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::tests::app;

    fn labels(item: &Item, frecency: &Frecency) -> Vec<String> {
        for_item(item, frecency, Shortcuts::NONE, &AppState::default(), true)
            .into_iter()
            .map(|(l, _)| l)
            .collect()
    }

    #[test]
    fn apps_files_and_clips_get_their_own_actions() {
        let mut frecency = Frecency::default();
        let steam = Item::app(&app("Steam"));
        assert_eq!(
            labels(&steam, &frecency),
            vec![
                "Open",
                "Show in folder",
                "Copy name",
                "Schedule…",
                "Pin to top",
                "Set hotkey…",
                "Set short name…"
            ]
        );
        frecency.toggle_pin(&steam.id);
        frecency.record(&steam.id, 1);
        assert_eq!(
            labels(&steam, &frecency)[4..6],
            ["Unpin".to_string(), "Reset ranking".to_string()]
        );

        let file = Item::new("file:x", "x.pdf", Action::Open("/home/me/x.pdf".into()));
        assert_eq!(
            labels(&file, &frecency),
            vec![
                "Open",
                "Show in folder",
                "Copy path",
                "Schedule…",
                "Pin to top",
                "Set hotkey…",
                "Set short name…"
            ]
        );
        let clip = Item::new("clip:1", "hello", Action::Paste("hello".into()));
        assert_eq!(
            labels(&clip, &frecency),
            vec![
                "Paste",
                "Copy without pasting",
                "Pin to top",
                "Delete from history"
            ]
        );
    }

    #[test]
    fn a_running_app_can_be_quit_and_an_installed_one_uninstalled() {
        let steam = Item::app(&app("Steam"));
        let state = AppState {
            running: true,
            admin: true,
            uninstall: Some(Uninstall::Program {
                name: "Steam 2".into(),
                file: "u.exe".into(),
                arguments: String::new(),
            }),
        };
        let actions = for_item(&steam, &Frecency::default(), Shortcuts::NONE, &state, true);
        let labels: Vec<&str> = actions.iter().map(|(label, _)| label.as_str()).collect();
        assert_eq!(
            labels[..5],
            [
                "Open",
                "Run as administrator",
                "Quit completely",
                "Restart",
                "Force quit"
            ]
        );
        assert_eq!(labels.last(), Some(&"Uninstall Steam 2…"));
        // Only what can't be taken back asks first.
        let asking: Vec<&str> = actions
            .iter()
            .filter(|(_, action)| action.warning().is_some())
            .map(|(label, _)| label.as_str())
            .collect();
        assert_eq!(asking, ["Force quit", "Uninstall Steam 2…"]);
    }

    #[test]
    fn shortcuts_can_be_changed_once_set() {
        let set = |text: &str| std::collections::BTreeMap::from([("steam".into(), text.into())]);
        let (hotkeys, names) = (set("Ctrl+Alt+S"), set("st"));
        let shortcuts = Shortcuts {
            hotkeys: &hotkeys,
            names: &names,
        };
        let steam = Item::app(&app("Steam"));
        let state = AppState::default();
        let labels: Vec<String> = for_item(&steam, &Frecency::default(), shortcuts, &state, true)
            .into_iter()
            .map(|(label, _)| label)
            .collect();
        assert_eq!(
            labels[5..],
            [
                "Change hotkey (Ctrl+Alt+S)…",
                "Add a second key (Ctrl+Alt+S then…)",
                "Remove hotkey",
                "Change short name (st)…"
            ]
        );
    }
}
