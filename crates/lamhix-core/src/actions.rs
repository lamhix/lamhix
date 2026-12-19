//! The action panel (Ctrl+K / Cmd+K): everything you can do with a result besides Enter.

use crate::apps::Launch;
use crate::frecency::Frecency;
use crate::items::{Action, Item};

/// Actions for `item`, its Enter action first.
pub fn for_item(item: &Item, frecency: &Frecency) -> Vec<(String, Action)> {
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
            if item.id == "clip" {
                actions.push((
                    "Delete from history".into(),
                    Action::DeleteClip(text.clone()),
                ));
            }
        }
        Action::Copy(text) => actions.push(("Paste".into(), Action::Paste(text.clone()))),
        Action::Focus(id) => actions.push(("Close window".into(), Action::CloseWindow(*id))),
        _ => {}
    }
    // Things you can come back to can be pinned and have their ranking reset.
    if matches!(
        item.action,
        Action::Launch(_) | Action::Open(_) | Action::Run(_) | Action::Script(_)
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
        for_item(item, frecency)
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
            vec!["Open", "Show in folder", "Copy name", "Pin to top"]
        );
        frecency.toggle_pin(&steam.id);
        frecency.record(&steam.id, 1);
        assert_eq!(
            labels(&steam, &frecency)[3..],
            ["Unpin".to_string(), "Reset ranking".to_string()]
        );

        let file = Item::new("file:x", "x.pdf", Action::Open("/home/me/x.pdf".into()));
        assert_eq!(
            labels(&file, &frecency),
            vec!["Open", "Show in folder", "Copy path", "Pin to top"]
        );
        let clip = Item::new("clip", "hello", Action::Paste("hello".into()));
        assert_eq!(
            labels(&clip, &frecency),
            vec!["Paste", "Copy without pasting", "Delete from history"]
        );
    }
}
