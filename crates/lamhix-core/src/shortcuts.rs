//! Your own ways to reach a result without searching for it: a hotkey that works in any
//! app, and a short name that puts it first when typed.
//!
//! Both are kept in settings.toml by the result's id (`[hotkeys]` and `[short_names]`),
//! and [`find`] turns an id back into the result when its hotkey is pressed.

use std::collections::BTreeMap;

use crate::items::{Action, Item};
use crate::results::Sources;

/// Hotkeys and short names, by result id.
#[derive(Debug, Clone, Copy)]
pub struct Shortcuts<'a> {
    pub hotkeys: &'a BTreeMap<String, String>,
    pub names: &'a BTreeMap<String, String>,
}

static NONE: BTreeMap<String, String> = BTreeMap::new();

impl Shortcuts<'_> {
    pub const NONE: Shortcuts<'static> = Shortcuts {
        hotkeys: &NONE,
        names: &NONE,
    };
}

/// Between the steps of a hotkey in settings.toml: "Alt+O then W".
pub const THEN: &str = " then ";

/// The commands that are best with a hotkey, and the one each has from the start. Not Ctrl+Alt
/// or Alt+Shift outside macOS: with the first many keyboards type letters, and the second
/// changes the layout.
pub const READY: &[(&str, &str)] = if cfg!(target_os = "macos") {
    &[
        ("mode:clipboard", "Ctrl+Option+V"),
        ("cmd:screentext", "Ctrl+Option+S"),
        ("cmd:aiscreen", "Ctrl+Option+A"),
        ("cmd:fixlayout", "Ctrl+Option+F"),
    ]
} else if cfg!(windows) {
    &[
        ("mode:clipboard", "Alt+Super+V"),
        ("cmd:screentext", "Alt+Super+S"),
        ("cmd:aiscreen", "Alt+Super+A"),
        ("cmd:fixlayout", "Alt+Super+F"),
    ]
} else {
    &[
        ("mode:clipboard", "Alt+Super+V"),
        ("cmd:aiscreen", "Alt+Super+A"),
        ("cmd:fixlayout", "Alt+Super+F"),
    ]
};

/// The keys that move windows with the mouse from the start.
pub const READY_MOUSE: &str = if cfg!(target_os = "macos") {
    "Ctrl+Option"
} else {
    "Ctrl+Alt"
};

/// Whether `item` is something you come back to, not a one-off answer (a sum, a clip).
pub fn allowed(item: &Item) -> bool {
    match &item.action {
        Action::Launch(_) | Action::Script(_) | Action::Run(_) | Action::OpenWorkspace(_) => true,
        Action::AskAbout(_) => true,
        Action::Ask(_) => item.id == crate::ai::commands::CHATS,
        Action::Paste(_) => item.id.starts_with("snippet:"),
        Action::SetQuery(_) => ["mode:", "alias:", "script:"]
            .iter()
            .any(|kind| item.id.starts_with(kind)),
        Action::Open(_) => ["file:", "bookmark:", "project:", "alias:", "settings:"]
            .iter()
            .any(|kind| item.id.starts_with(kind)),
        _ => false,
    }
}

/// The result with this id, wherever it comes from; `None` once it is gone (an app that
/// was removed, a renamed snippet).
pub fn find(id: &str, sources: &Sources) -> Option<Item> {
    if let Some(app) = sources.apps.iter().find(|app| app.id == id) {
        return Some(Item::app(app));
    }
    if let Some(spec) = crate::commands::all().find(|spec| spec.id == id) {
        return Some(crate::commands::item(spec));
    }
    let (kind, rest) = id.split_once(':')?;
    match kind {
        "snippet" => {
            let clip = sources.latest_text();
            crate::snippets::get(rest, sources.snippets, clip)
        }
        "alias" => crate::settings::alias(rest, sources.aliases),
        "ai" if id == crate::ai::commands::CHATS => {
            sources.ai.map(|_| crate::ai::commands::chats())
        }
        "ai" => sources
            .ai
            .and_then(|_| crate::ai::commands::find(rest, sources.ai_commands))
            .map(|command| crate::ai::commands::item(&command)),
        "settings" => crate::system_settings::find(rest),
        "place" => crate::placement::own(rest, sources.places.get(rest)?),
        "workspace" => crate::workspaces::find(rest, sources.workspaces),
        "script" => sources
            .scripts
            .iter()
            .find(|script| script.id() == id)
            .map(crate::script_commands::entry),
        "bookmark" => sources
            .bookmarks
            .iter()
            .find(|bookmark| bookmark.url == rest)
            .map(crate::bookmarks::item),
        "project" => sources
            .projects
            .iter()
            .find(|project| project.path == rest)
            .map(crate::projects::item),
        // Not looked up: the index may still be loading, and the path is all it takes.
        "file" => std::path::Path::new(rest)
            .exists()
            .then(|| crate::files::entry(rest)),
        _ => None,
    }
}

/// Results whose short name is exactly `query`, to put first.
pub fn named(query: &str, names: &BTreeMap<String, String>, sources: &Sources) -> Vec<Item> {
    let query = crate::lang::fold(query);
    if query.is_empty() {
        return Vec::new();
    }
    names
        .iter()
        .filter(|(_, name)| crate::lang::fold(name) == query)
        .filter_map(|(id, _)| find(id, sources))
        .collect()
}

/// `typed` with a short name and a space in front written out, for what takes text after
/// it: a page such as the clipboard history, a quicklink, a script. "h invoice" becomes
/// "clip invoice". Only as the space is typed: `before` is the text until then.
pub fn written_out(
    before: &str,
    typed: &str,
    names: &BTreeMap<String, String>,
    sources: &Sources,
) -> Option<String> {
    let text = typed.trim_start();
    names.iter().find_map(|(id, name)| {
        let words = name.split_whitespace().count().checked_sub(1)?;
        let (at, _) = text.match_indices(' ').nth(words)?;
        let (head, rest) = text.split_at(at + 1);
        if crate::lang::fold(head) != crate::lang::fold(name)
            || before.trim_start().starts_with(head)
        {
            return None;
        }
        match find(id, sources)?.action {
            Action::SetQuery(query) => Some(query + rest.trim_start()).filter(|q| q != text),
            _ => None,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frecency::Frecency;
    use crate::results::{build, tests::app};
    use crate::search::Searcher;

    fn map(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn finds_results_again_by_their_id() {
        let apps = [app("Steam")];
        let frecency = Frecency::default();
        let snippets = map(&[("sig", "Best,\nSam")]);
        let aliases = map(&[("gh", "https://github.com"), ("jira", "https://j/{query}")]);
        let places = map(&[("Reading", "20 0 60 100")]);
        let sources = Sources {
            places: &places,
            snippets: &snippets,
            aliases: &aliases,
            ..Sources::new(&apps, &frecency, 0)
        };
        let title = |id: &str| find(id, &sources).map(|item| item.title);
        assert_eq!(title("steam").as_deref(), Some("Steam"));
        assert_eq!(title("cmd:lock").as_deref(), Some("Lock Screen"));
        assert_eq!(title("layout:left").as_deref(), Some("Left Half"));
        assert_eq!(title("place:Reading").as_deref(), Some("Reading"));
        assert_eq!(title("place:Gone"), None);
        assert_eq!(title("settings:Wi-Fi").as_deref(), Some("Wi-Fi"));
        assert!(matches!(
            find("snippet:sig", &sources).unwrap().action,
            Action::Paste(text) if text == "Best,\nSam"
        ));
        assert!(matches!(
            find("alias:jira", &sources).unwrap().action,
            Action::SetQuery(query) if query == "jira "
        ));
        for gone in ["snippet:none", "nothing", "app that left", "file:/no/such"] {
            assert_eq!(title(gone), None, "{gone}");
        }
    }

    #[test]
    fn what_find_returns_can_have_a_shortcut_and_answers_cannot() {
        let frecency = Frecency::default();
        let sources = Sources::new(&[], &frecency, 0);
        for (id, _) in READY {
            assert!(allowed(&find(id, &sources).unwrap()), "{id}");
        }
        for spec in crate::commands::all() {
            let item = find(spec.id, &sources).unwrap();
            assert_eq!(item.id, spec.id);
            assert!(allowed(&item), "{}", spec.id);
        }
        assert!(!allowed(&Item::new("calc", "4", Action::Copy("4".into()))));
        assert!(!allowed(&Item::new(
            "clip:1",
            "x",
            Action::Paste("x".into())
        )));
        let web = Item::new("web:g", "Search", Action::Open("https://x".into()));
        assert!(!allowed(&web));
    }

    #[test]
    fn a_short_name_puts_its_result_first_once() {
        let apps = [app("Visual Studio Code"), app("Discord")];
        let frecency = Frecency::default();
        let names = map(&[("visual studio code", "d"), ("cmd:lock", "قف")]);
        let sources = Sources {
            names: &names,
            ..Sources::new(&apps, &frecency, 0)
        };
        let titles = |query: &str| -> Vec<String> {
            build(&mut Searcher::default(), query, &sources)
                .into_iter()
                .map(|item| item.title)
                .collect()
        };
        let found = titles("D");
        assert_eq!(found[0], "Visual Studio Code");
        assert_eq!(
            found.iter().filter(|t| *t == "Visual Studio Code").count(),
            1
        );
        assert!(found.contains(&"Discord".to_string()));
        assert_eq!(titles("قف")[0], "Lock Screen");
    }

    #[test]
    fn a_short_name_and_a_space_open_what_takes_text() {
        let apps = [app("Discord")];
        let frecency = Frecency::default();
        let aliases = map(&[("jira", "https://j/{query}"), ("gh", "https://github.com")]);
        let names = map(&[
            ("mode:clipboard", "h"),
            ("mode:emoji", "face"),
            ("mode:files", "my files"),
            ("mode:projects", "شغل"),
            ("mode:windows", "clip"),
            ("mode:undo", "undo"),
            ("alias:jira", "j"),
            ("alias:gh", "g"),
            ("discord", "d"),
            ("mode:kill", ""),
        ]);
        let sources = Sources {
            names: &names,
            aliases: &aliases,
            ..Sources::new(&apps, &frecency, 0)
        };
        let out = |before: &str, typed: &str| written_out(before, typed, &names, &sources);
        assert_eq!(out("h", "h ").as_deref(), Some("clip "));
        assert_eq!(out("H", "H ").as_deref(), Some("clip "));
        assert_eq!(out("", "h invoice").as_deref(), Some("clip invoice"));
        assert_eq!(out("face", "face ").as_deref(), Some(":"));
        assert_eq!(out("my files", "my files ").as_deref(), Some("f "));
        assert_eq!(out("شغل", "شغل ").as_deref(), Some("p "));
        assert_eq!(out("j", "j ").as_deref(), Some("jira "));
        // Already there, or opened by a hotkey: what is typed next stays as it is.
        assert_eq!(out("clip ", "clip a"), None);
        assert_eq!(out("h ", "h i"), None);
        // Nothing to type after these, no name, or the word itself.
        for (before, typed) in [("d", "d "), ("g", "g "), ("x", "x "), ("undo", "undo ")] {
            assert_eq!(out(before, typed), None, "{typed}");
        }
        assert_eq!(out("", " "), None);
        assert_eq!(out("my", "my "), None);
    }
}
