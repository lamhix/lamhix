//! What was changed last, to take it back: something deleted, a setting, a text that was
//! replaced, a window that was moved. `undo ` lists it.
//!
//! It is kept in memory only: what someone deletes must not stay on the disk.

use crate::ai::chats::Saved;
use crate::clipboard::Clip;
use crate::frecency::Usage;
use crate::items::{Action, Glyph, Item};
use crate::placement::Rect;
use crate::preferences::{self as prefs, Document};
use crate::search::Searcher;
use crate::timers::Timer;

pub const PREFIX: &str = "undo ";
/// Older changes are let go.
const MOST: usize = 50;
/// Windows are moved often, and would leave no place for the rest.
const MOST_WINDOWS: usize = 10;
/// Seconds after which a change is let go.
const KEPT: u64 = 24 * 60 * 60;
/// Changes of one setting within so many seconds are one.
const ONE_CHANGE: u64 = 60;

/// What it takes to take a change back.
#[derive(Debug, Clone)]
pub enum Kind {
    /// Deleted from the clipboard history.
    Clips(Vec<Clip>),
    /// A deleted conversation, and which one it was.
    Chat(Box<Saved>, usize),
    /// Text that was replaced in another app.
    Text {
        before: String,
        after: String,
    },
    /// Where a window was.
    Window {
        id: u64,
        at: Rect,
        maximized: bool,
    },
    Settings(Vec<Difference>),
    /// How often something was used, before that was forgotten.
    Ranking(String, Usage),
    /// The id of an extension that was removed.
    Extension(String),
    /// A timer that was cancelled.
    Timer(Timer),
    /// A scheduled task that was deleted.
    Task(Box<crate::tasks::Task>),
}

#[derive(Debug, Clone)]
pub struct Change {
    pub id: u64,
    /// Seconds since the Unix epoch.
    pub at: u64,
    pub title: String,
    pub kind: Kind,
}

/// The changes, newest first.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    list: Vec<Change>,
    next: u64,
}

impl Changes {
    pub fn list(&self) -> &[Change] {
        &self.list
    }

    /// Remember a change. Returns those that are let go for it.
    pub fn push(&mut self, title: String, kind: Kind, now: u64) -> Vec<Change> {
        let (kind, title) = match (kind, self.list.first()) {
            (Kind::Settings(new), Some(last)) => match last.with(&new, now) {
                // Picked one after the other: back to the one before the first.
                Some(both) => {
                    self.list.remove(0);
                    if both.is_empty() {
                        return Vec::new();
                    }
                    let title = one_change(&both).unwrap_or(title);
                    (Kind::Settings(both), title)
                }
                None => (Kind::Settings(new), title),
            },
            (kind, _) => (kind, title),
        };
        self.next += 1;
        self.list.insert(
            0,
            Change {
                id: self.next,
                at: now,
                title,
                kind,
            },
        );
        self.let_go(now)
    }

    /// Remove those that are too old or too many.
    pub fn let_go(&mut self, now: u64) -> Vec<Change> {
        let (mut all, mut windows) = (0, 0);
        let mut gone = Vec::new();
        self.list.retain(|change| {
            let window = matches!(change.kind, Kind::Window { .. });
            windows += usize::from(window);
            let keep = all < MOST
                && !(window && windows > MOST_WINDOWS)
                && now.saturating_sub(change.at) < KEPT;
            if keep {
                all += 1;
            } else {
                gone.push(change.clone());
            }
            keep
        });
        gone
    }

    /// Take a change out, to take it back: the one with this id, or the last one.
    pub fn take(&mut self, id: Option<u64>) -> Option<Change> {
        let at = match id {
            Some(id) => self.list.iter().position(|change| change.id == id)?,
            None => 0,
        };
        (at < self.list.len()).then(|| self.list.remove(at))
    }

    /// It couldn't be taken back: it stays where it was.
    pub fn put_back(&mut self, change: Change) {
        let newer = self.list.iter().take_while(|one| one.id > change.id);
        let place = newer.count();
        self.list.insert(place, change);
    }

    pub fn clear(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.list)
    }
}

impl Change {
    /// This change of settings and `new` as one, when they are of the same setting.
    fn with(&self, new: &[Difference], now: u64) -> Option<Vec<Difference>> {
        let Kind::Settings(old) = &self.kind else {
            return None;
        };
        let ([old], [new]) = (&old[..], new) else {
            return None;
        };
        let same = old.path == new.path && old.after == new.before;
        // Something added and removed again are two.
        let changed = old.before.is_some() || prefs::is_field(&old.path);
        if !same || !changed || now.saturating_sub(self.at) > ONE_CHANGE {
            return None;
        }
        let both = Difference {
            path: old.path.clone(),
            before: old.before.clone(),
            after: new.after.clone(),
        };
        Some(if both.before == both.after {
            Vec::new()
        } else {
            vec![both]
        })
    }

    /// The names of the pictures it needs, in the folder of the clipboard history.
    pub fn images(&self) -> impl Iterator<Item = &crate::clipboard::ClipImage> {
        let clips = match &self.kind {
            Kind::Clips(clips) => &clips[..],
            _ => &[],
        };
        clips.iter().filter_map(|clip| clip.image.as_ref())
    }

    fn glyph(&self) -> &'static str {
        match self.kind {
            Kind::Clips(_) => "⎘",
            Kind::Chat(..) => "✦",
            Kind::Text { .. } => "¶",
            Kind::Window { .. } => "▣",
            Kind::Settings(_) => "⚙",
            Kind::Ranking(..) => "★",
            Kind::Extension(_) => "◆",
            Kind::Timer(_) | Kind::Task(_) => "◷",
        }
    }

    pub fn item(&self, now: u64) -> Item {
        let ago = crate::clipboard::ago(now.saturating_sub(self.at));
        Item::new(
            format!("undo:{}", self.id),
            self.title.clone(),
            Action::Undo(Some(self.id)),
        )
        .kind("Undo")
        .glyph(Glyph::Text(self.glyph().into()))
        .subtitle(match &self.kind {
            Kind::Text { before, .. } => format!("{ago} · it was “{}”", short(before)),
            _ => ago,
        })
    }
}

/// The changes, for "undo" and what is typed after it.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    changes: &[Change],
    now: u64,
) -> Option<Vec<Item>> {
    let rest = query.trim_start().to_lowercase();
    let rest = rest.strip_prefix(PREFIX)?.trim().to_string();
    // On the way to typing the name of the command.
    let command = (!rest.is_empty() && "last change".starts_with(&rest)).then(|| {
        let mut all = crate::commands::all();
        let spec = all.find(|spec| spec.id == crate::commands::UNDO);
        crate::commands::item(spec.expect("a command of ours")).subtitle(last(changes))
    });
    if changes.is_empty() {
        if let Some(command) = command {
            return Some(vec![command]);
        }
        let nothing = Item::new("undo:none", NOTHING, Action::SetQuery(String::new()))
            .kind("Undo")
            .glyph(Glyph::Text("↶".into()))
            .subtitle("What you delete, replace, move or set can be taken back here for a day");
        return Some(vec![nothing]);
    }
    let rows = changes.iter().map(|change| change.item(now));
    let mut rows: Vec<Item> = rows.collect();
    if !rest.is_empty() {
        let none = crate::frecency::Frecency::default();
        rows.retain(|item| {
            let title = [item.title.as_str()];
            searcher.score(&rest, title, &item.id, &none, now).is_some()
        });
    }
    rows.splice(0..0, command);
    Some(rows)
}

pub const NOTHING: &str = "Nothing to undo";

/// What would be taken back now.
pub fn last(changes: &[Change]) -> String {
    let last = changes.first();
    last.map_or(NOTHING, |change| &change.title).into()
}

/// The start of a text, on one line.
pub fn short(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if line.chars().count() <= 40 {
        return line;
    }
    let start: String = line.chars().take(39).collect();
    format!("{}…", start.trim_end())
}

/// What deleting `clips` is called.
pub fn deleted(clips: &[Clip]) -> String {
    match clips {
        [one] if one.image.is_some() => "Deleted a copied image".into(),
        [one] if !one.files.is_empty() => match &one.files[..] {
            [file] => format!("Deleted the copy of {}", crate::clipboard::file_name(file)),
            files => format!("Deleted the copy of {} files", files.len()),
        },
        [one] => format!("Deleted “{}” from what you copied", short(&one.text)),
        many => format!("Cleared {} things you copied", many.len()),
    }
}

// ---- settings ----------------------------------------------------------------------------

/// One thing in settings.toml that isn't what it was; `None`: it wasn't there.
#[derive(Debug, Clone, PartialEq)]
pub struct Difference {
    pub path: Vec<String>,
    /// As written in the file.
    pub before: Option<String>,
    pub after: Option<String>,
}

/// What a difference in one of the lists of settings.toml is about.
const LISTS: &[(&str, &str)] = &[
    ("workspaces", "workspace"),
    ("snippets", "snippet"),
    ("aliases", "alias"),
    ("ai_commands", "AI command"),
    ("places", "place"),
    ("hotkeys", "hotkey of"),
    ("short_names", "short name of"),
];

/// What a change of the settings is called. `name` gives the title of a result by its id.
pub fn settings_title(differences: &[Difference], name: impl Fn(&str) -> String) -> String {
    if let Some(title) = one_change(differences) {
        return title;
    }
    // A workspace goes with its hotkey: that is what it is about.
    for (list, called) in LISTS {
        let mut of_list = differences.iter().filter(|one| one.path[0] == *list);
        let Some(first) = of_list.next() else {
            continue;
        };
        let count = 1 + of_list.count();
        if count > 1 && matches!(*list, "hotkeys") {
            return format!("Changed {count} hotkeys");
        }
        let Some(key) = first.path.get(1) else {
            continue;
        };
        let what = match *list {
            "hotkeys" | "short_names" => name(key),
            _ => format!("“{key}”"),
        };
        let done = match (&first.before, &first.after) {
            // Under another name: one goes, one comes.
            _ if count > 1 => "Renamed",
            (None, _) => "Added",
            (_, None) => "Removed",
            _ => "Changed",
        };
        return format!("{done} the {called} {what}");
    }
    match differences {
        [one] => format!("Changed the setting {}", one.path.join(".")),
        many => format!("Changed {} settings", many.len()),
    }
}

/// "Theme: Dark → Light", for one option of the settings screen.
fn one_change(differences: &[Difference]) -> Option<String> {
    let [one] = differences else { return None };
    let field = prefs::field(&one.path)?;
    let label = |text: &Option<String>| {
        let mut doc = Document::new();
        prefs::put_text(&mut doc, &one.path, text.as_deref());
        match (field.kind, prefs::current_label(&doc, field).as_str()) {
            (prefs::Kind::Toggle { .. }, "true") => "On".to_string(),
            (prefs::Kind::Toggle { .. }, "false") => "Off".to_string(),
            (_, "") => "None".to_string(),
            (_, label) => label.to_string(),
        }
    };
    let (before, after) = (label(&one.before), label(&one.after));
    Some(format!("{}: {before} → {after}", field.label))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(text: &str) -> Document {
        text.parse().unwrap()
    }

    fn changed(before: &str, after: &str) -> Vec<Difference> {
        prefs::differences(&doc(before), &doc(after))
    }

    fn title(before: &str, after: &str) -> String {
        settings_title(&changed(before, after), |id| id.to_uppercase())
    }

    #[test]
    fn settings_say_what_was_changed() {
        assert_eq!(
            title("theme = \"dark\"", "theme = \"light\""),
            "Theme: Dark → Light"
        );
        let kept = "[snippets]\nsig = \"Best\"\n";
        assert_eq!(title(kept, "[snippets]\n"), "Removed the snippet “sig”");
        assert_eq!(title("", kept), "Added the snippet “sig”");
        assert_eq!(
            title(kept, "[snippets]\nsig = \"Bye\"\n"),
            "Changed the snippet “sig”"
        );
        assert_eq!(
            title(kept, "[snippets]\nend = \"Best\"\n"),
            "Renamed the snippet “sig”"
        );
        assert_eq!(
            title("[hotkeys]\n\"app:x\" = \"alt+x\"\n", ""),
            "Removed the hotkey of APP:X"
        );
        let workspace = "[workspaces]\nwork = []\n[hotkeys]\n\"workspace:work\" = \"alt+w\"\n";
        assert_eq!(title(workspace, ""), "Removed the workspace “work”");
        // Only the layout of the file.
        assert_eq!(changed("theme='dark' # mine", "\ntheme = \"dark\""), []);
    }

    #[test]
    fn settings_go_back_and_leave_the_rest() {
        let before = "# my file\ntheme = \"dark\"\n\n[snippets]\nsig = \"Best\"\nbye = \"Bye\"\n";
        let after = "# my file\ntheme = \"dark\"\n\n[snippets]\nbye = \"Bye\"\n";
        let differences = changed(before, after);
        let mut now = doc("# my file\ntheme = \"light\"\n\n[snippets]\nbye = \"Bye now\"\n");
        prefs::take_back(&mut now, &differences);
        let text = now.to_string();
        assert!(text.contains("# my file\ntheme = \"light\""), "{text}");
        assert!(text.contains("sig = \"Best\"") && text.contains("bye = \"Bye now\""));
        // Something that wasn't there goes again, with nothing left of it.
        let differences = changed("", "[places]\nmine = \"left\"\n");
        let mut now = doc("theme = \"dark\"\n[places]\nmine = \"left\"\n");
        prefs::take_back(&mut now, &differences);
        assert_eq!(prefs::entries(&now, "places"), []);
        let workspaces = "[workspaces]\nwork = [\n  { app = \"Zed\", display = 0 },\n]\n";
        let mut now = doc("[workspaces]\n");
        prefs::take_back(&mut now, &changed(workspaces, "[workspaces]\n"));
        assert_eq!(changed(workspaces, &now.to_string()), []);
    }

    #[test]
    fn picking_a_setting_again_is_one_change() {
        let mut changes = Changes::default();
        let mut set = |from: &str, to: &str, at: u64| {
            let differences = changed(&format!("theme = \"{from}\""), &format!("theme = \"{to}\""));
            let title = settings_title(&differences, str::to_string);
            changes.push(title, Kind::Settings(differences), at);
            changes
                .list()
                .iter()
                .map(|c| c.title.clone())
                .collect::<Vec<_>>()
        };
        set("system", "dark", 10);
        assert_eq!(set("dark", "light", 20), ["Theme: System → Light"]);
        // Back to where it was: nothing to take back.
        assert_eq!(set("light", "system", 30), Vec::<String>::new());
        set("system", "dark", 40);
        assert_eq!(set("dark", "light", 500).len(), 2);
    }

    #[test]
    fn old_changes_and_many_windows_are_let_go() {
        let mut changes = Changes::default();
        let text = |text: &str| Kind::Clips(vec![Clip::text(text, 0)]);
        changes.push("first".into(), text("a"), 0);
        for id in 0..30 {
            let at = Rect::new(0, 0, 10, 10);
            let window = Kind::Window {
                id,
                at,
                maximized: false,
            };
            changes.push("window".into(), window, 1);
        }
        assert_eq!(changes.list().len(), MOST_WINDOWS + 1);
        let gone = changes.push("last".into(), text("b"), KEPT);
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].title, "first");
        assert_eq!(changes.take(None).unwrap().title, "last");
        // One that couldn't be taken back is where it was.
        let second = changes.list()[1].id;
        let taken = changes.take(Some(second)).unwrap();
        changes.put_back(taken);
        assert_eq!(changes.list()[1].id, second);
        assert!(changes.take(Some(999)).is_none());
    }

    #[test]
    fn typing_undo_lists_them() {
        let mut searcher = Searcher::default();
        let mut changes = Changes::default();
        let mut rows = |query: &str, changes: &Changes| {
            search(&mut searcher, query, changes.list(), 100)
                .map(|rows| rows.into_iter().map(|row| row.title).collect::<Vec<_>>())
        };
        assert_eq!(rows("undo", &changes), None);
        assert_eq!(rows("undo ", &changes).unwrap(), [NOTHING]);
        assert_eq!(rows("undo last", &changes).unwrap(), ["Undo Last Change"]);
        for text in ["a list of things\nto do", "hello"] {
            let clips = vec![Clip::text(text, 0)];
            changes.push(deleted(&clips), Kind::Clips(clips), 50);
        }
        let hello = "Deleted “hello” from what you copied";
        let list = "Deleted “a list of things to do” from what you copied";
        assert_eq!(rows("undo ", &changes).unwrap(), [hello, list]);
        assert_eq!(rows("Undo things", &changes).unwrap(), [list]);
        let named = rows("undo last ch", &changes).unwrap();
        assert_eq!(named, ["Undo Last Change"]);
    }
}
