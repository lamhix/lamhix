//! What the settings screen shows: every option, where it lives in `settings.toml`, and how
//! to read and change it there without losing the file's comments or layout.
//!
//! To add a setting: add its field to [`crate::settings::Settings`] and a [`Field`] here.
//! The settings screen draws whatever this list holds.

use std::path::Path;

use crate::find_setting::Texts;
use crate::undo::Difference;
use toml_edit::{DocumentMut, Item, Table};

/// The settings file, parsed so it can be changed without losing comments.
pub type Document = DocumentMut;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Hotkeys,
    Windows,
    Clipboard,
    Snippets,
    Aliases,
    Ai,
    Extensions,
    Computers,
}

impl Section {
    pub const ALL: [Section; 9] = [
        Section::General,
        Section::Hotkeys,
        Section::Windows,
        Section::Clipboard,
        Section::Snippets,
        Section::Aliases,
        Section::Ai,
        Section::Extensions,
        Section::Computers,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Hotkeys => "Hotkeys",
            Section::Windows => "Window Places",
            Section::Clipboard => "Clipboard",
            Section::Snippets => "Snippets",
            Section::Aliases => "Aliases",
            Section::Ai => "AI",
            Section::Extensions => "Extensions",
            Section::Computers => "My Computers",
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
            Section::Windows => {
                "Put the window you are in where you want it: type the name of a place in \
                 Lamhix, or give it a hotkey here."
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
            Section::Ai => {
                "Ask in Lamhix, and have the text you select in any app corrected, shortened or \
                 explained. Only what you ask, or the text you select for it, goes to the one \
                 you choose here."
            }
            Section::Extensions => "Add only what you use.",
            Section::Computers => {
                "Share your clipboard and your settings between your computers. It goes straight \
                 from one to the other over your network, encrypted."
            }
        }
    }

    /// The table of name → text pairs this section edits, if it is a list.
    pub fn table(self) -> Option<&'static str> {
        match self {
            Section::Snippets => Some("snippets"),
            Section::Aliases => Some("aliases"),
            Section::Ai => Some("ai_commands"),
            Section::Windows => Some("places"),
            _ => None,
        }
    }
}

/// Options of a choice: (value written to the file, label shown). An empty value means
/// "not set" (the key is removed, so the default applies).
pub type Options = fn() -> Vec<(String, String)>;

#[derive(Clone, Copy)]
pub enum Kind {
    Toggle {
        default: bool,
    },
    /// One of a list; `default` is the value that applies while the key is unset.
    Choice {
        options: Options,
        default: &'static str,
    },
    /// One of a few numbers, 0 while the key is unset.
    Number {
        options: Options,
    },
    /// Any of these, each turned on by itself; none while the key is unset.
    Several {
        options: Options,
    },
    /// Keys to hold (see `gesture::KEYS`), one or more; none while the key is unset.
    Held,
    /// Percent, moved along a line; the usual place while the key is unset.
    Level,
    /// A key combination, recorded by pressing it.
    Hotkey {
        default: &'static str,
    },
}

pub struct Field {
    pub section: Section,
    /// Dotted path in settings.toml, e.g. "search_engine". Keys starting with "@" are not
    /// in the file; the app handles them (e.g. "@autostart").
    pub key: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    /// Other names people look for it by; what can be chosen needs no mention.
    pub words: &'static str,
    pub kind: Kind,
}

impl Field {
    /// What a search of the settings finds it by.
    pub fn texts(&self) -> Texts {
        let mut words = self.words.to_string();
        let mut add = |label: &str| {
            words.push(' ');
            words.push_str(label);
        };
        match self.kind {
            Kind::Choice { options, .. } | Kind::Number { options } | Kind::Several { options } => {
                options().iter().for_each(|(_, label)| add(label));
            }
            Kind::Held => crate::gesture::KEYS
                .iter()
                .for_each(|(_, label)| add(label)),
            Kind::Toggle { .. } | Kind::Level | Kind::Hotkey { .. } => {}
        }
        Texts {
            title: self.label.into(),
            words,
            section: self.section.title().into(),
            help: self.help.into(),
        }
    }
}

fn gaps() -> Vec<(String, String)> {
    [
        ("0", "None"),
        ("8", "Small"),
        ("16", "Medium"),
        ("32", "Large"),
    ]
    .map(|(pixels, label)| (pixels.into(), label.into()))
    .to_vec()
}

fn alike() -> Vec<(String, String)> {
    let parts = crate::sync::PARTS.iter();
    parts.map(|(v, l)| (v.to_string(), l.to_string())).collect()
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

fn ais() -> Vec<(String, String)> {
    use crate::ai::{Access, Provider};
    let nobody = (String::new(), "Nobody".to_string());
    let label = |provider: Provider| match provider.access() {
        Access::SignIn => format!("{}, with your plan", provider.title()),
        Access::Key(_) => format!("{}, with a key", provider.title()),
        Access::Program(_) => format!("{}, on this computer", provider.title()),
    };
    let ais = Provider::ALL.map(|provider| (provider.id().to_string(), label(provider)));
    [nobody].into_iter().chain(ais).collect()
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

pub const FIELDS: &[Field] = &[
    Field {
        section: Section::General,
        key: "hotkey",
        label: "Hotkey",
        help: "Shows and hides Lamhix from anywhere.",
        words: "shortcut keyboard keys open launcher",
        kind: Kind::Hotkey {
            default: crate::settings::HOTKEY,
        },
    },
    Field {
        section: Section::General,
        key: "@autostart",
        label: "Start at login",
        help: "Open Lamhix in the background when you sign in.",
        words: "startup boot launch log in automatically",
        kind: Kind::Toggle { default: false },
    },
    Field {
        section: Section::General,
        key: "search_engine",
        label: "Web search",
        help: "Used by the last row of every search.",
        words: "browser engine default",
        kind: Kind::Choice {
            options: engines,
            default: "google",
        },
    },
    Field {
        section: Section::General,
        key: "translate_to",
        label: "Translate into",
        help: "What tr hello gives you. Automatic takes the language of your system or \
               keyboard; tr hello to spanish asks for another.",
        words: "translation language",
        kind: Kind::Choice {
            options: crate::translate::choices,
            default: "auto",
        },
    },
    Field {
        section: Section::General,
        key: "theme",
        label: "Theme",
        help: "Light or dark. System follows the system's setting as it changes.",
        words: "appearance mode night",
        kind: Kind::Choice {
            options: themes,
            default: "system",
        },
    },
    Field {
        section: Section::General,
        key: "accent",
        label: "Accent colour",
        help: "The colour of the selected row, the cursor and the logo.",
        words: "color highlight appearance",
        kind: Kind::Choice {
            options: accents,
            default: "olive",
        },
    },
    Field {
        section: Section::General,
        key: "open_at",
        label: "Place on the screen",
        help: "How high Lamhix opens, from the bottom of the screen to the top.",
        words: "position height window top bottom level",
        kind: Kind::Level,
    },
    Field {
        section: Section::General,
        key: "auto_update",
        label: "Update automatically",
        help: "Install new versions of Lamhix while it is hidden. Check for Updates works \
               either way.",
        words: "upgrade version automatic updates",
        kind: Kind::Toggle { default: true },
    },
    Field {
        section: Section::Windows,
        key: "mouse_keys",
        label: "Place windows with the mouse",
        help: "Hold the keys you choose over a window and move the mouse to a side of the screen, \
               a corner or the top: the window goes there when you let go. The bottom puts it back.",
        words: "drag snap move tile modifier",
        kind: Kind::Held,
    },
    Field {
        section: Section::Windows,
        key: "window_gap",
        label: "Gap around windows",
        help: "Room to leave between two windows side by side, and at the edges of the screen.",
        words: "margin padding space spacing tile",
        kind: Kind::Number { options: gaps },
    },
    Field {
        section: Section::Windows,
        key: "cycle_sizes",
        label: "Same hotkey again, next size",
        help: "A half becomes two thirds, then a third, then a half again.",
        words: "cycle resize repeat",
        kind: Kind::Toggle { default: true },
    },
    Field {
        section: Section::Ai,
        key: "ai",
        label: "Who answers",
        help: "Questions you ask in Lamhix, and commands on the text you select.",
        words: "assistant model provider chat",
        kind: Kind::Choice {
            options: ais,
            default: "",
        },
    },
    Field {
        section: Section::Ai,
        key: "ai_web",
        label: "Search the web",
        help: "Let it look things up when a question needs it, and show where from. Not in \
               Ollama. With a key, a search may cost a little more.",
        words: "internet online browse",
        kind: Kind::Toggle { default: false },
    },
    Field {
        section: Section::Ai,
        key: "keep_chats",
        label: "Keep conversations",
        help: "Your last 50, on this computer only. Turned off, the saved ones are deleted and \
               new ones are gone when Lamhix closes.",
        words: "history chats save privacy",
        kind: Kind::Toggle { default: true },
    },
    Field {
        section: Section::Clipboard,
        key: "clipboard_history",
        label: "Clipboard history",
        help: "Keep your last 200 copies on this computer. What password managers \
               mark as secret is skipped.",
        words: "copy paste copies",
        kind: Kind::Toggle { default: true },
    },
    Field {
        section: Section::Computers,
        key: "share_copies",
        label: "Share my clipboard",
        help: "What you copy here can be pasted on the others: type clip and a space there, then \
               Tab. What password managers mark as secret is never sent.",
        words: "sync copy paste",
        kind: Kind::Toggle {
            default: cfg!(any(windows, target_os = "macos")),
        },
    },
    Field {
        section: Section::Computers,
        key: "keep_alike",
        label: "Share my settings",
        help: "Choose the same on each of your computers, first on the one that is set up as \
               you like it. Nothing comes to a computer where it isn't chosen. Only for \
               computers that are yours: scripts and extensions are programs.",
        words: "sync same",
        kind: Kind::Several { options: alike },
    },
    Field {
        section: Section::Snippets,
        key: "snippet_expansion",
        label: "Expand in any app",
        help: "Type ; and a snippet's name anywhere (;sig) and it turns into the text. \
               Windows and macOS.",
        words: "text expander expansion autocomplete type",
        kind: Kind::Toggle {
            default: cfg!(any(windows, target_os = "macos")),
        },
    },
];

pub fn fields(section: Section) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.section == section)
}

/// The option at this place in the file.
pub fn field(path: &[String]) -> Option<&'static Field> {
    let key = path.join(".");
    FIELDS.iter().find(|field| field.key == key)
}

pub fn is_field(path: &[String]) -> bool {
    field(path).is_some()
}

// ---- reading and writing settings.toml -------------------------------------------------

/// The settings file as an editable document, the template if it doesn't exist yet. An
/// error when it doesn't parse: the screen then leaves the file alone until it is fixed.
pub fn load(path: &Path) -> Result<DocumentMut, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => crate::settings::template(),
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
        Kind::Number { .. } => get_number(doc, field.key).unwrap_or(0).to_string(),
        Kind::Several { .. } => get_list(doc, field.key).join(", "),
        Kind::Held => get_held(doc, field.key).join("+"),
        Kind::Level => level(doc, field.key).map_or_else(String::new, |level| level.to_string()),
        Kind::Hotkey { default } => get_str(doc, field.key).unwrap_or_else(|| default.into()),
    }
}

/// The label of a choice's current value (the value itself if it isn't in the list).
pub fn current_label(doc: &DocumentMut, field: &Field) -> String {
    let value = current(doc, field);
    match field.kind {
        Kind::Choice { options, .. } | Kind::Number { options } => options()
            .into_iter()
            .find(|(v, _)| v.eq_ignore_ascii_case(&value))
            .map_or(value, |(_, label)| label),
        Kind::Several { options } => {
            let chosen = get_list(doc, field.key);
            let all = options();
            let count = all.len();
            let on: Vec<String> = all
                .into_iter()
                .filter(|(value, _)| chosen.contains(value))
                .map(|(_, label)| label)
                .collect();
            match &on[..] {
                [] => "Nothing".into(),
                [one] => one.clone(),
                _ if on.len() == count => "Everything".into(),
                _ => format!("{} of {count}", on.len()),
            }
        }
        Kind::Held => {
            let on = get_held(doc, field.key);
            let keys = crate::gesture::KEYS.iter();
            let on: Vec<&str> = keys
                .filter(|(key, _)| on.contains(key))
                .map(|(_, label)| *label)
                .collect();
            match &on[..] {
                [] => "Off".into(),
                on => on.join(" + "),
            }
        }
        Kind::Level => match value.as_str() {
            "" => "Usual".into(),
            level => format!("{level}%"),
        },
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

pub fn get_number(doc: &DocumentMut, key: &str) -> Option<i64> {
    let (path, last) = split(key);
    table(doc, &path)?.get(last)?.as_integer()
}

/// Set a number; 0 removes the key.
pub fn set_number(doc: &mut DocumentMut, key: &str, number: i64) {
    let (path, last) = split(key);
    let table = table_mut(doc, &path);
    if number == 0 {
        table.remove(last);
    } else {
        put(table, last, number.into());
    }
}

/// The percent of a [`Kind::Level`], if it is set.
pub fn level(doc: &DocumentMut, key: &str) -> Option<u32> {
    get_number(doc, key).map(|level| level.clamp(0, 100) as u32)
}

/// Set it, 0 too; `None` goes back to the usual.
pub fn set_level(doc: &mut DocumentMut, key: &str, level: Option<u32>) {
    let (path, last) = split(key);
    let table = table_mut(doc, &path);
    match level {
        Some(level) => put(table, last, i64::from(level).into()),
        None => {
            table.remove(last);
        }
    }
}

/// Give the positions of windows that have no hotkey the ready ones, except keys that open
/// something else already. How many got one.
pub fn add_ready_hotkeys(doc: &mut DocumentMut) -> usize {
    let taken = entries(doc, "hotkeys");
    let main = get_str(doc, "hotkey").unwrap_or_default();
    let mut added = 0;
    for (id, keys) in crate::placement::ready_hotkeys() {
        // A key can't both do something and be the first of two.
        let first = |keys: &str| {
            let first = keys.split(crate::shortcuts::THEN).next();
            first.unwrap_or_default().to_lowercase()
        };
        let clash = |other: &str| {
            let two = |keys: &str| keys.contains(crate::shortcuts::THEN);
            first(other) == first(&keys)
                && (!two(other) || !two(&keys) || other.eq_ignore_ascii_case(&keys))
        };
        if taken.iter().any(|(theirs, _)| theirs == id)
            || taken.iter().any(|(_, theirs)| clash(theirs))
            || clash(&main)
        {
            continue;
        }
        set_entry(doc, "hotkeys", None, id, &keys);
        added += 1;
    }
    added
}

/// Take the ready hotkeys away again, those that are still as they were.
pub fn remove_ready_hotkeys(doc: &mut DocumentMut) {
    let set = entries(doc, "hotkeys");
    for (id, keys) in crate::placement::ready_hotkeys() {
        if set
            .iter()
            .any(|(theirs, spec)| theirs == id && *spec == keys)
        {
            remove_entry(doc, "hotkeys", id);
        }
    }
}

pub fn get_list(doc: &DocumentMut, key: &str) -> Vec<String> {
    let (path, last) = split(key);
    let list = table(doc, &path)
        .and_then(|table| table.get(last))
        .and_then(Item::as_array);
    let texts = list
        .into_iter()
        .flatten()
        .filter_map(toml_edit::Value::as_str);
    texts.map(str::to_string).collect()
}

/// Turn one of `options` on or off in a list; an empty `value` turns on all of them, or none
/// if they all are.
pub fn toggle_in_list(doc: &mut DocumentMut, key: &str, options: &[(String, String)], value: &str) {
    let mut on = get_list(doc, key);
    let all = options.iter().all(|(option, _)| on.contains(option));
    on = options
        .iter()
        .map(|(option, _)| option.clone())
        .filter(|option| match value {
            "" => !all,
            _ => on.contains(option) != (option == value),
        })
        .collect();
    let (path, last) = split(key);
    let table = table_mut(doc, &path);
    if on.is_empty() {
        table.remove(last);
    } else {
        let list: toml_edit::Array = on.iter().map(String::as_str).collect();
        put(table, last, toml_edit::Value::Array(list));
    }
}

/// The keys to hold that are chosen, as `gesture::KEYS` writes them.
pub fn get_held(doc: &DocumentMut, key: &str) -> Vec<&'static str> {
    let keys = get_str(doc, key).and_then(|keys| crate::gesture::Held::parse(&keys));
    keys.map(|keys| keys.names()).unwrap_or_default()
}

/// Add one of the keys to hold, or take it away; an empty `value` takes them all.
pub fn toggle_held(doc: &mut DocumentMut, key: &str, value: &str) {
    let on = get_held(doc, key);
    let keys: Vec<&str> = crate::gesture::KEYS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !value.is_empty() && on.contains(name) != (*name == value))
        .collect();
    set_str(doc, key, &keys.join("+"));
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

/// What `after` has that `before` doesn't, and the other way round. Comments and the way
/// it is written don't count.
pub fn differences(before: &DocumentMut, after: &DocumentMut) -> Vec<Difference> {
    let mut found = Vec::new();
    compare(
        Some(before.as_table()),
        Some(after.as_table()),
        &mut Vec::new(),
        &mut found,
    );
    found
}

fn compare(
    before: Option<&Table>,
    after: Option<&Table>,
    path: &mut Vec<String>,
    found: &mut Vec<Difference>,
) {
    let keys = |table: Option<&Table>| -> Vec<String> {
        let keys = table.into_iter().flat_map(Table::iter);
        keys.map(|(key, _)| key.to_string()).collect()
    };
    let mut all = keys(before);
    all.extend(
        keys(after)
            .into_iter()
            .filter(|key| !all.contains(key))
            .collect::<Vec<_>>(),
    );
    for key in all {
        let old = before.and_then(|table| table.get(&key));
        let new = after.and_then(|table| table.get(&key));
        path.push(key);
        let (old_table, new_table) = (old.and_then(Item::as_table), new.and_then(Item::as_table));
        if old_table.is_some() || new_table.is_some() {
            compare(old_table, new_table, path, found);
        } else {
            let text = |item: Option<&Item>| {
                let value = item?.as_value()?.clone();
                Some(value.decorated("", "").to_string())
            };
            let (before, after) = (text(old), text(new));
            if plain(&before) != plain(&after) {
                found.push(Difference {
                    path: path.clone(),
                    before,
                    after,
                });
            }
        }
        path.pop();
    }
}

/// A value however it is written: `'a'` is `"a"`.
fn plain(text: &Option<String>) -> Option<toml::Value> {
    let text = format!("a = {}", text.as_ref()?);
    toml::from_str::<toml::Table>(&text).ok()?.remove("a")
}

/// Write a value as it is in a [`Difference`], or remove it.
pub fn put_text(doc: &mut DocumentMut, path: &[String], text: Option<&str>) {
    let Some((last, tables)) = path.split_last() else {
        return;
    };
    let tables: Vec<&str> = tables.iter().map(String::as_str).collect();
    let value = text.and_then(|text| text.parse::<toml_edit::Value>().ok());
    match value {
        Some(value) => put(table_mut(doc, &tables), last, value),
        None if table(doc, &tables).is_some() => {
            table_mut(doc, &tables).remove(last);
        }
        None => {}
    }
}

/// Make those things again what they were.
pub fn take_back(doc: &mut DocumentMut, differences: &[Difference]) {
    for one in differences {
        put_text(doc, &one.path, one.before.as_deref());
    }
}

pub fn remove_entry(doc: &mut DocumentMut, name: &str, key: &str) {
    table_mut(doc, &[name]).remove(key);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_of_a_list_are_chosen() {
        let field = FIELDS.iter().find(|f| f.key == "keep_alike").unwrap();
        let mut doc: DocumentMut = "theme = \"dark\"\n[snippets]\n".parse().unwrap();
        let options = alike();
        let mut toggle = |value: &str| {
            toggle_in_list(&mut doc, field.key, &options, value);
            let (settings, err) = crate::settings::Settings::parse(&doc.to_string());
            assert_eq!(
                (err, &settings.keep_alike),
                (None, &get_list(&doc, field.key))
            );
            current_label(&doc, field)
        };
        assert_eq!(toggle("hotkeys"), "Hotkeys");
        assert_eq!(toggle("snippets"), "2 of 10");
        assert_eq!(toggle("hotkeys"), "Snippets");
        assert_eq!(toggle(""), "Everything");
        assert_eq!(toggle("scripts"), "9 of 10");
        assert_eq!(toggle(""), "Everything");
        assert_eq!(toggle(""), "Nothing");
        assert_eq!(doc.to_string(), "theme = \"dark\"\n[snippets]\n");
    }

    #[test]
    fn any_keys_can_be_held() {
        let field = FIELDS.iter().find(|f| f.key == "mouse_keys").unwrap();
        let [ctrl, alt, _, _] = crate::gesture::KEYS.map(|(name, _)| name);
        let mut doc: DocumentMut = "theme = \"dark\"\n".parse().unwrap();
        let mut toggle = |value: &str| {
            toggle_held(&mut doc, field.key, value);
            current_label(&doc, field)
        };
        assert_eq!(toggle(alt), alt);
        assert_eq!(toggle(ctrl), format!("Ctrl + {alt}"));
        assert_eq!(toggle("Shift"), format!("Ctrl + {alt} + Shift"));
        assert_eq!(toggle(alt), "Ctrl + Shift");
        assert_eq!(toggle(""), "Off");
        assert_eq!(doc.to_string(), "theme = \"dark\"\n");
    }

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
        set_str(&mut doc, "snippets.closing", "See you");
        set_entry(&mut doc, "snippets", None, "addr", "Amman");
        let text = doc.to_string();
        assert!(text.starts_with("# My settings\nhotkey = \"Ctrl+Shift+K\" # the usual"));
        assert!(text.contains("# my signature\nsig = "));
        assert_eq!(
            get_str(&doc, "snippets.closing").as_deref(),
            Some("See you")
        );
        assert_eq!(get_bool(&doc, "clipboard_history"), Some(false));
        // It is still valid settings.
        let (settings, error) = crate::settings::Settings::parse(&text);
        assert!(error.is_none(), "{error:?}");
        assert_eq!(settings.hotkey, "Ctrl+Shift+K");
        assert_eq!(settings.snippets["addr"], "Amman");
        assert_eq!(settings.snippets["closing"], "See you");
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
        set_str(&mut doc, "theme", "dark");
        set_str(&mut doc, "theme", "");
        assert_eq!(get_str(&doc, "theme"), None);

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
        let theme = FIELDS.iter().find(|f| f.key == "theme").unwrap();
        assert_eq!(current_label(&doc, theme), "System");
    }

    #[test]
    fn ready_hotkeys_leave_yours_alone() {
        let mut doc: DocumentMut = "hotkey = \"Alt+Space\"\n[hotkeys]\n\"layout:left\" = \"F7\"\n"
            .parse()
            .unwrap();
        let all = crate::placement::ready_hotkeys().len();
        assert_eq!(add_ready_hotkeys(&mut doc), all - 1);
        assert_eq!(add_ready_hotkeys(&mut doc), 0);
        let keys = entries(&doc, "hotkeys");
        assert!(keys.contains(&("layout:left".into(), "F7".into())));
        let mut different: Vec<&String> = keys.iter().map(|(_, keys)| keys).collect();
        different.sort();
        different.dedup();
        assert_eq!(different.len(), all);
        remove_ready_hotkeys(&mut doc);
        assert_eq!(
            entries(&doc, "hotkeys"),
            [("layout:left".into(), "F7".into())]
        );
        // One that opens something else stays with it.
        let taken = crate::placement::ready_hotkeys().remove(0);
        let text = format!("[hotkeys]\n\"cmd:lock\" = {:?}\n", taken.1);
        let mut doc: DocumentMut = text.parse().unwrap();
        add_ready_hotkeys(&mut doc);
        let keys = entries(&doc, "hotkeys");
        assert!(keys.contains(&("cmd:lock".into(), taken.1)));
        assert!(!keys.iter().any(|(id, _)| id == taken.0));
    }

    #[test]
    fn a_level_can_be_zero() {
        let field = FIELDS.iter().find(|f| f.key == "open_at").unwrap();
        let mut doc: DocumentMut = "open_at = 250 # high\n".parse().unwrap();
        assert_eq!(current_label(&doc, field), "100%");
        set_level(&mut doc, field.key, Some(0));
        assert_eq!(doc.to_string(), "open_at = 0 # high\n");
        assert_eq!(current_label(&doc, field), "0%");
        set_level(&mut doc, field.key, None);
        assert_eq!(current_label(&doc, field), "Usual");
    }

    #[test]
    fn gaps_are_numbers_in_the_file() {
        let field = FIELDS.iter().find(|f| f.key == "window_gap").unwrap();
        let mut doc: DocumentMut = "window_gap = 10 # mine\n".parse().unwrap();
        assert_eq!(current_label(&doc, field), "10");
        set_number(&mut doc, field.key, 8);
        assert_eq!(doc.to_string(), "window_gap = 8 # mine\n");
        assert_eq!(current_label(&doc, field), "Small");
        set_number(&mut doc, field.key, 0);
        assert_eq!(current_label(&doc, field), "None");
    }
}
