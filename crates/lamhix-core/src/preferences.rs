//! What the settings screen shows: every option, where it lives in `settings.toml`, and how
//! to read and change it there without losing the file's comments or layout.
//!
//! To add a setting: add its field to [`crate::settings::Settings`] and a [`Field`] here.
//! The settings screen draws whatever this list holds.

use std::path::Path;

use toml_edit::{DocumentMut, Item, Table};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Clipboard,
    Snippets,
    Aliases,
    Extensions,
}

impl Section {
    pub const ALL: [Section; 5] = [
        Section::General,
        Section::Clipboard,
        Section::Snippets,
        Section::Aliases,
        Section::Extensions,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Clipboard => "Clipboard",
            Section::Snippets => "Snippets",
            Section::Aliases => "Aliases",
            Section::Extensions => "Extensions",
        }
    }

    /// One-line explanation under the section title.
    pub fn help(self) -> &'static str {
        match self {
            Section::General => "How Lamhix opens and searches.",
            Section::Clipboard => {
                "History of the text you copy. Type clip and a space to search it."
            }
            Section::Snippets => {
                "Text you paste often. Type its name, or ; to list them, and Enter pastes it. \
                 Placeholders: {date} {time} {datetime} {clipboard} {uuid}."
            }
            Section::Aliases => {
                "Type the name, press Enter, and the target opens: a web address, a file or a folder."
            }
            Section::Extensions => "Add only what you use.",
        }
    }

    /// The table of name → text pairs this section edits, if it is a list.
    pub fn table(self) -> Option<&'static str> {
        match self {
            Section::Snippets => Some("snippets"),
            Section::Aliases => Some("aliases"),
            _ => None,
        }
    }
}

/// Options of a choice: (value written to the file, label shown). An empty value means
/// "not set" (the key is removed, so the default applies).
pub type Options = fn() -> Vec<(String, String)>;

pub enum Kind {
    Toggle {
        default: bool,
    },
    Choice {
        options: Options,
    },
    /// A key combination, recorded by pressing it.
    Hotkey {
        default: &'static str,
    },
}

pub struct Field {
    pub section: Section,
    /// Dotted path in settings.toml, e.g. "prayer.method". Keys starting with "@" are not
    /// in the file; the app handles them (e.g. "@autostart").
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub kind: Kind,
    /// Shown only while this extension is on.
    pub extension: Option<&'static str>,
}

fn engines() -> Vec<(String, String)> {
    [
        ("google", "Google"),
        ("ddg", "DuckDuckGo"),
        ("bing", "Bing"),
        ("brave", "Brave Search"),
        ("kagi", "Kagi"),
    ]
    .map(|(v, l)| (v.to_string(), l.to_string()))
    .to_vec()
}

fn prayer_cities() -> Vec<(String, String)> {
    let mut options = vec![(String::new(), "Automatic (from your time zone)".to_string())];
    options.extend(
        crate::prayer::cities()
            .into_iter()
            .map(|city| (city.to_string(), city.to_string())),
    );
    options
}

fn prayer_methods() -> Vec<(String, String)> {
    let mut options = vec![(String::new(), "Automatic (by country)".to_string())];
    options.extend(
        crate::prayer::methods()
            .into_iter()
            .map(|(key, name)| (key.to_string(), name.to_string())),
    );
    options
}

fn asr_options() -> Vec<(String, String)> {
    vec![
        (String::new(), "Standard (Shafi'i, Maliki, Hanbali)".into()),
        ("hanafi".into(), "Hanafi (later Asr)".into()),
    ]
}

pub const FIELDS: &[Field] = &[
    Field {
        section: Section::General,
        key: "hotkey",
        label: "Hotkey",
        help: "Shows and hides Lamhix from anywhere.",
        kind: Kind::Hotkey {
            default: "Alt+Space",
        },
        extension: None,
    },
    Field {
        section: Section::General,
        key: "@autostart",
        label: "Start at login",
        help: "Open Lamhix in the background when you sign in.",
        kind: Kind::Toggle { default: false },
        extension: None,
    },
    Field {
        section: Section::General,
        key: "search_engine",
        label: "Web search",
        help: "Used by the last row of every search.",
        kind: Kind::Choice { options: engines },
        extension: None,
    },
    Field {
        section: Section::Clipboard,
        key: "clipboard_history",
        label: "Clipboard history",
        help: "Keep the last 200 texts you copy. Copies password managers mark private are \
               skipped on Windows. Takes effect after Lamhix restarts.",
        kind: Kind::Toggle {
            default: cfg!(windows),
        },
        extension: None,
    },
    Field {
        section: Section::Extensions,
        key: "prayer.city",
        label: "City",
        help: "Where the times are for.",
        kind: Kind::Choice {
            options: prayer_cities,
        },
        extension: Some("prayer"),
    },
    Field {
        section: Section::Extensions,
        key: "prayer.method",
        label: "Calculation method",
        help: "The angles used for Fajr and Isha.",
        kind: Kind::Choice {
            options: prayer_methods,
        },
        extension: Some("prayer"),
    },
    Field {
        section: Section::Extensions,
        key: "prayer.asr",
        label: "Asr",
        help: "Which school's Asr time to show.",
        kind: Kind::Choice {
            options: asr_options,
        },
        extension: Some("prayer"),
    },
];

pub fn fields(section: Section) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.section == section)
}

// ---- reading and writing settings.toml -------------------------------------------------

/// The settings file as an editable document; the template if it doesn't exist yet, and
/// an empty one if it doesn't parse (the screen then starts from defaults).
pub fn load(path: &Path) -> DocumentMut {
    let text = std::fs::read_to_string(path).unwrap_or_else(|_| crate::settings::TEMPLATE.into());
    text.parse()
        .unwrap_or_else(|_| crate::settings::TEMPLATE.parse().unwrap_or_default())
}

pub fn save(path: &Path, doc: &DocumentMut) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, doc.to_string())?;
    Ok(())
}

fn split(key: &str) -> (Vec<&str>, &str) {
    let mut parts: Vec<&str> = key.split('.').collect();
    let last = parts.pop().unwrap_or_default();
    (parts, last)
}

fn table<'a>(doc: &'a DocumentMut, path: &[&str]) -> Option<&'a Table> {
    let mut table = doc.as_table();
    for part in path {
        table = table.get(part)?.as_table()?;
    }
    Some(table)
}

fn table_mut<'a>(doc: &'a mut DocumentMut, path: &[&str]) -> &'a mut Table {
    let mut table = doc.as_table_mut();
    for part in path {
        if !table.get(part).is_some_and(Item::is_table) {
            table.insert(part, Item::Table(Table::new()));
        }
        table = table[part].as_table_mut().expect("just made a table");
    }
    table
}

pub fn get_bool(doc: &DocumentMut, key: &str) -> Option<bool> {
    let (path, last) = split(key);
    table(doc, &path)?.get(last)?.as_bool()
}

pub fn get_str(doc: &DocumentMut, key: &str) -> Option<String> {
    let (path, last) = split(key);
    table(doc, &path)?.get(last)?.as_str().map(str::to_string)
}

/// Put a value in, keeping the comment that was beside the old one.
fn put(table: &mut Table, key: &str, mut new: toml_edit::Value) {
    if let Some(old) = table.get(key).and_then(Item::as_value) {
        *new.decor_mut() = old.decor().clone();
    }
    table[key] = Item::Value(new);
}

pub fn set_bool(doc: &mut DocumentMut, key: &str, on: bool) {
    let (path, last) = split(key);
    put(table_mut(doc, &path), last, on.into());
}

/// Set a text value; an empty one removes the key, so the default applies again.
pub fn set_str(doc: &mut DocumentMut, key: &str, text: &str) {
    let (path, last) = split(key);
    let table = table_mut(doc, &path);
    if text.is_empty() {
        table.remove(last);
    } else {
        put(table, last, text.into());
    }
}

/// Name → text pairs of a list table (snippets, aliases), in file order.
pub fn entries(doc: &DocumentMut, name: &str) -> Vec<(String, String)> {
    table(doc, &[name])
        .map(|t| {
            t.iter()
                .filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default()
}

/// Add or replace one pair; `old` renames an existing entry in place.
pub fn set_entry(doc: &mut DocumentMut, name: &str, old: Option<&str>, key: &str, text: &str) {
    let table = table_mut(doc, &[name]);
    if let Some(old) = old
        && old != key
    {
        table.remove(old);
    }
    put(table, key, text.into());
}

pub fn remove_entry(doc: &mut DocumentMut, name: &str, key: &str) {
    table_mut(doc, &[name]).remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = r#"# My settings
hotkey = "Alt+Space" # the usual

[snippets]
# my signature
sig = "Best,\nSam"
"#;

    #[test]
    fn changes_keep_comments_and_order() {
        let mut doc: DocumentMut = FILE.parse().unwrap();
        set_str(&mut doc, "hotkey", "Ctrl+Shift+K");
        set_bool(&mut doc, "clipboard_history", false);
        set_str(&mut doc, "prayer.method", "jordan");
        set_entry(&mut doc, "snippets", None, "addr", "Amman");
        let text = doc.to_string();
        assert!(text.starts_with("# My settings\nhotkey = \"Ctrl+Shift+K\" # the usual"));
        assert!(text.contains("# my signature\nsig = "));
        assert_eq!(get_str(&doc, "prayer.method").as_deref(), Some("jordan"));
        assert_eq!(get_bool(&doc, "clipboard_history"), Some(false));
        // It is still valid settings.
        let (settings, error) = crate::settings::Settings::parse(&text);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(settings.hotkey, "Ctrl+Shift+K");
        assert_eq!(settings.snippets["addr"], "Amman");
        assert_eq!(settings.prayer.method.as_deref(), Some("jordan"));
    }

    #[test]
    fn empty_text_removes_and_entries_rename() {
        let mut doc: DocumentMut = FILE.parse().unwrap();
        set_str(&mut doc, "prayer.method", "egypt");
        set_str(&mut doc, "prayer.method", "");
        assert_eq!(get_str(&doc, "prayer.method"), None);

        set_entry(&mut doc, "snippets", Some("sig"), "signature", "Best,\nSam");
        assert_eq!(
            entries(&doc, "snippets"),
            vec![("signature".to_string(), "Best,\nSam".to_string())]
        );
        remove_entry(&mut doc, "snippets", "signature");
        assert!(entries(&doc, "snippets").is_empty());
    }

    #[test]
    fn every_field_has_somewhere_to_go() {
        for field in FIELDS {
            if let Kind::Choice { options } = field.kind {
                assert!(!options().is_empty(), "{}", field.key);
            }
            assert!(!field.label.is_empty());
        }
        assert!(fields(Section::General).count() >= 3);
    }
}
