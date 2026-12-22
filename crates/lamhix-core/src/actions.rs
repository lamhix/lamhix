//! The action panel (Ctrl+K / Cmd+K): everything you can do with a result besides Enter.

use crate::apps::Launch;
use crate::frecency::Frecency;
use crate::items::{Action, Item};
use crate::shortcuts::{self, Shortcuts};

/// Actions for `item`, its Enter action first.
pub fn for_item(item: &Item, frecency: &Frecency, shortcuts: Shortcuts) -> Vec<(String, Action)> {
    let mut actions = vec![(title_case(item.action.verb()), item.action.clone())];
    match &item.action {
        Action::Launch(app) => {
            if let Launch::Open(path) = &app.launch {
                let path = path.to_string_lossy();
                if !path.starts_with("shell:") {
                    actions.push(("Show in folder".into(), Action::Reveal(path.into_owned())));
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
            if let Some(path) = clip.files.first() {
                actions.push(("Show in folder".into(), Action::Reveal(path.clone())));
                actions.push(("Copy path".into(), Action::Copy(clip.files.join("\n"))));
            }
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
    if item.id.starts_with("clip:") {
        let pin = if item.pinned { "Unpin" } else { "Pin to top" };
        actions.push((pin.into(), Action::PinClip(item.id.clone(), !item.pinned)));
        actions.push((
            "Delete from history".into(),
            Action::DeleteClip(item.id.clone()),
        ));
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
        for_item(item, frecency, Shortcuts::NONE)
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
                "Pin to top",
                "Set hotkey…",
                "Set short name…"
            ]
        );
        frecency.toggle_pin(&steam.id);
        frecency.record(&steam.id, 1);
        assert_eq!(
            labels(&steam, &frecency)[3..5],
            ["Unpin".to_string(), "Reset ranking".to_string()]
        );

        let file = Item::new("file:x", "x.pdf", Action::Open("/home/me/x.pdf".into()));
        assert_eq!(
            labels(&file, &frecency),
            vec![
                "Open",
                "Show in folder",
                "Copy path",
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
    fn shortcuts_can_be_changed_once_set() {
        let set = |text: &str| std::collections::BTreeMap::from([("steam".into(), text.into())]);
        let (hotkeys, names) = (set("Ctrl+Alt+S"), set("st"));
        let shortcuts = Shortcuts {
            hotkeys: &hotkeys,
            names: &names,
        };
        let labels: Vec<String> =
            for_item(&Item::app(&app("Steam")), &Frecency::default(), shortcuts)
                .into_iter()
                .map(|(label, _)| label)
                .collect();
        assert_eq!(
            labels[4..],
            [
                "Change hotkey (Ctrl+Alt+S)…",
                "Remove hotkey",
                "Change short name (st)…"
            ]
        );
    }
}
