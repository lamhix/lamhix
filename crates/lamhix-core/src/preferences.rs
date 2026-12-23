//! What the settings screen shows: every option, where it lives in `settings.toml`, and how
//! to read and change it there without losing the file's comments or layout.
//!
//! To add a setting: add its field to [`crate::settings::Settings`] and a [`Field`] here.
//! The settings screen draws whatever this list holds.

use std::path::Path;

use toml_edit::{DocumentMut, Item, Table};

/// The settings file, parsed so it can be changed without losing comments.
pub type Document = DocumentMut;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Hotkeys,
    Clipboard,
    Snippets,
    Aliases,
    Extensions,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::General,
        Section::Hotkeys,
        Section::Clipboard,
        Section::Snippets,
        Section::Aliases,
        Section::Extensions,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Hotkeys => "Hotkeys",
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
            Section::Hotkeys => {
                "Keys that open or run one thing from any app, and short names that put it \
                 first when typed. Add one to anything: find it in Lamhix, then Actions."
            }
            Section::Clipboard => {
                "The text, images and files you copy. Type clip and a space to search them; pin what \
                 you want to keep from there (Actions). Tab shows what you copied on your other \
                 computers."
            }
            Section::Snippets => {
                "Text you paste often. Type its name, or ; to list them, and Enter pastes it; in \
                 other apps type ; and its name. \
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
    /// One of a list; `default` is the value that applies while the key is unset.
    Choice {
        options: Options,
        default: &'static str,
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

fn themes() -> Vec<(String, String)> {
    THEMES
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect()
}

fn accents() -> Vec<(String, String)> {
    ACCENTS
        .iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect()
}

/// Theme choices: (value, label).
pub const THEMES: &[(&str, &str)] = &[("system", "System"), ("dark", "Dark"), ("light", "Light")];

/// Accent colours: (value, label). The app has a palette for each.
pub const ACCENTS: &[(&str, &str)] = &[
    ("olive", "Olive"),
    ("blue", "Blue"),
    ("purple", "Purple"),
    ("rose", "Rose"),
    ("teal", "Teal"),
    ("amber", "Amber"),
];

fn prayer_cities() -> Vec<(String, String)> {
    let mut options = vec![(String::new(), "Automatic".to_string())];
    options.extend(
        crate::prayer::cities()
            .into_iter()
            .map(|city| (city.to_string(), city.to_string())),
    );
    options
}

fn prayer_methods() -> Vec<(String, String)> {
    let mut options = vec![(String::new(), "Automatic".to_string())];
    options.extend(
        crate::prayer::methods()
            .into_iter()
            .map(|(key, name)| (key.to_string(), name.to_string())),
    );
    options
}

fn asr_options() -> Vec<(String, String)> {
    vec![
        (String::new(), "Standard".into()),
        ("hanafi".into(), "Hanafi".into()),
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
        kind: Kind::Choice {
            options: engines,
            default: "google",
        },
        extension: None,
    },
    Field {
        section: Section::General,
        key: "theme",
        label: "Theme",
        help: "Light or dark. System follows the system's setting as it changes.",
        kind: Kind::Choice {
            options: themes,
            default: "system",
        },
        extension: None,
    },
    Field {
        section: Section::General,
        key: "accent",
        label: "Accent colour",
        help: "The colour of the selected row, the cursor and the logo.",
        kind: Kind::Choice {
            options: accents,
            default: "olive",
        },
        extension: None,
    },
    Field {
        section: Section::General,
        key: "auto_update",
        label: "Update automatically",
        help: "Install new versions of Lamhix while it is hidden. Check for Updates works \
               either way.",
        kind: Kind::Toggle { default: true },
        extension: None,
    },
    Field {
        section: Section::Clipboard,
        key: "clipboard_history",
        label: "Clipboard history",
        help: "Keep your last 200 copies on this computer. What password managers \
               mark as secret is skipped on Windows and macOS.",
        kind: Kind::Toggle {
            default: cfg!(windows),
        },
        extension: None,
    },
    Field {
        section: Section::Clipboard,
        key: "share_copies",
        label: "Send what I copy",
        help: "What you copy here goes to your other computers. What password managers mark \
               as secret never does.",
        kind: Kind::Toggle {
            default: cfg!(any(windows, target_os = "macos")),
        },
        extension: None,
    },
    Field {
        section: Section::Snippets,
        key: "snippet_expansion",
        label: "Expand in any app",
        help: "Type ; and a snippet's name anywhere (;sig) and it turns into the text. \
               Windows and macOS.",
        kind: Kind::Toggle {
            default: cfg!(any(windows, target_os = "macos")),
        },
        extension: None,
    },
    Field {
        section: Section::Extensions,
        key: "prayer.city",
        label: "City",
        help: "Where the times are for. Automatic uses the city of your time zone.",
        kind: Kind::Choice {
            options: prayer_cities,
            default: "",
        },
        extension: Some("prayer"),
    },
    Field {
        section: Section::Extensions,
        key: "prayer.method",
        label: "Calculation method",
        help: "How Fajr and Isha are worked out. Automatic picks your country's.",
        kind: Kind::Choice {
            options: prayer_methods,
            default: "",
        },
        extension: Some("prayer"),
    },
    Field {
        section: Section::Extensions,
        key: "prayer.asr",
        label: "Asr",
        help: "Standard (Shafi'i, Maliki, Hanbali) or Hanafi, which is later.",
        kind: Kind::Choice {
            options: asr_options,
            default: "",
        },
        extension: Some("prayer"),
    },
];

pub fn fields(section: Section) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.section == section)
}

// ---- reading and writing settings.toml -------------------------------------------------

/// The settings file as an editable document, the template if it doesn't exist yet. An
/// error when it doesn't parse: the screen then leaves the file alone until it is fixed.
pub fn load(path: &Path) -> Result<DocumentMut, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            crate::settings::TEMPLATE.to_string()
        }
        Err(err) => return Err(err.to_string()),
    };
    text.parse::<DocumentMut>()
        .map_err(|err| err.to_string().trim().to_string())
}

/// What a field shows now: its value in the file, or its default.
pub fn current(doc: &DocumentMut, field: &Field) -> String {
    match field.kind {
        Kind::Toggle { default } => get_bool(doc, field.key).unwrap_or(default).to_string(),
        Kind::Choice { default, .. } => get_str(doc, field.key).unwrap_or_else(|| default.into()),
        Kind::Hotkey { default } => get_str(doc, field.key).unwrap_or_else(|| default.into()),
    }
}

/// The label of a choice's current value (the value itself if it isn't in the list).
pub fn current_label(doc: &DocumentMut, field: &Field) -> String {
    let value = current(doc, field);
    match field.kind {
        Kind::Choice { options, .. } => options()
            .into_iter()
            .find(|(v, _)| v.eq_ignore_ascii_case(&value))
            .map_or(value, |(_, label)| label),
        _ => value,
    }
}

pub fn save(path: &Path, doc: &DocumentMut) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::replace_file(path, doc.to_string().as_bytes())?;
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
pub(crate) fn put(table: &mut Table, key: &str, mut new: toml_edit::Value) {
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

/// Keep a workspace under `name`, one window on a line.
pub fn set_workspace(doc: &mut DocumentMut, name: &str, spots: &[crate::workspaces::Spot]) {
    let mut windows = toml_edit::Array::new();
    for spot in spots {
        let mut window = toml_edit::InlineTable::new();
        window.insert("app", spot.app.as_str().into());
        for (key, text) in [("folder", &spot.folder), ("program", &spot.program)] {
            if let Some(text) = text {
                window.insert(key, text.as_str().into());
            }
        }
        window.insert("display", (spot.display as i64).into());
        if spot.maximized {
            window.insert("maximized", true.into());
        } else {
            let at = spot.at.iter().map(|part| -> toml_edit::Value {
                if part.fract() == 0. {
                    (*part as i64).into()
                } else {
                    (*part).into()
                }
            });
            window.insert(
                "at",
                toml_edit::Value::Array(at.collect::<toml_edit::Array>()),
            );
        }
        let mut window = toml_edit::Value::InlineTable(window);
        window.decor_mut().set_prefix("\n  ");
        windows.push_formatted(window);
    }
    windows.set_trailing_comma(true);
    windows.set_trailing("\n");
    put(
        table_mut(doc, &["workspaces"]),
        name,
        toml_edit::Value::Array(windows),
    );
}

/// Call a workspace something else; its hotkey and short name stay with it.
pub fn rename_workspace(doc: &mut DocumentMut, old: &str, new: &str) {
    let table = table_mut(doc, &["workspaces"]);
    if let Some(windows) = table.remove(old) {
        table.insert(new, windows);
    }
    let (old, new) = (format!("workspace:{old}"), format!("workspace:{new}"));
    for table in ["hotkeys", "short_names"] {
        let kept = entries(doc, table).into_iter().find(|(id, _)| *id == old);
        if let Some((_, value)) = kept {
            set_entry(doc, table, Some(&old), &new, &value);
        }
    }
}

/// Forget a workspace, with its hotkey and short name.
pub fn remove_workspace(doc: &mut DocumentMut, name: &str) {
    remove_entry(doc, "workspaces", name);
    let id = format!("workspace:{name}");
    for table in ["hotkeys", "short_names"] {
        if entries(doc, table).iter().any(|(other, _)| *other == id) {
            remove_entry(doc, table, &id);
        }
    }
}

pub fn remove_entry(doc: &mut DocumentMut, name: &str, key: &str) {
    table_mut(doc, &[name]).remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspaces_are_kept_renamed_and_removed() {
        use crate::settings::Settings;
        use crate::workspaces::Spot;
        let spots = vec![
            Spot {
                app: "Zed".into(),
                folder: Some("~/code/lamhix".into()),
                at: [0., 0., 33.33, 100.],
                ..Spot::default()
            },
            Spot {
                app: "Brave".into(),
                display: 2,
                maximized: true,
                ..Spot::default()
            },
        ];
        let mut doc: DocumentMut = "# mine\nhotkey = \"Alt+Space\"\n".parse().unwrap();
        set_workspace(&mut doc, "work", &spots);
        set_entry(&mut doc, "hotkeys", None, "workspace:work", "Ctrl+Alt+W");
        let read = |doc: &DocumentMut| match Settings::parse(&doc.to_string()) {
            (settings, None) => settings,
            (_, error) => panic!("{error:?}\n{doc}"),
        };
        assert_eq!(read(&doc).workspaces["work"], spots);
        assert!(doc.to_string().contains(
            "\n  { app = \"Zed\", folder = \"~/code/lamhix\", display = 1, at = [0, 0, 33.33, 100] },\n"
        ), "{doc}");

        rename_workspace(&mut doc, "work", "شغل");
        let settings = read(&doc);
        assert_eq!(settings.workspaces["شغل"], spots);
        assert_eq!(settings.workspaces.len(), 1);
        assert_eq!(settings.hotkeys["workspace:شغل"], "Ctrl+Alt+W");

        remove_workspace(&mut doc, "شغل");
        let settings = read(&doc);
        assert!(settings.workspaces.is_empty() && settings.hotkeys.is_empty());
        assert!(doc.to_string().starts_with("# mine"));
    }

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
    fn missing_file_is_the_template_and_a_broken_one_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert!(load(&path).unwrap().to_string().contains("[snippets]"));
        std::fs::write(&path, "hotkey = ").unwrap();
        assert!(load(&path).is_err());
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
            if let Kind::Choice { options, .. } = field.kind {
                assert!(!options().is_empty(), "{}", field.key);
            }
            assert!(!field.label.is_empty());
        }
        assert!(fields(Section::General).count() >= 3);
        let doc: DocumentMut = FILE.parse().unwrap();
        let engine = FIELDS.iter().find(|f| f.key == "search_engine").unwrap();
        assert_eq!(current_label(&doc, engine), "Google");
        let method = FIELDS.iter().find(|f| f.key == "prayer.method").unwrap();
        assert_eq!(current_label(&doc, method), "Automatic");
    }
}
