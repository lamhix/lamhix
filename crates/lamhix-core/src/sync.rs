//! Keeping paired computers set up alike, in the parts chosen on each: snippets, quicklinks,
//! hotkeys, short names, pins, scripts, extensions, the colours and the search engine.
//!
//! Each computer keeps a list of these things, with when each was last changed. The lists
//! are exchanged, and of each thing the newest counts, on every computer. What was removed
//! stays in the list as removed, so it isn't taken for something the others have yet to get.
//!
//! What two computers had before a part was chosen on them has no such time: there the one
//! where it was chosen first counts, and nothing is removed. A part that isn't chosen here is
//! neither sent nor taken.
//!
//! This decides and writes scripts and extensions; `sync.rs` in the app sends the
//! [`Note`]s and changes the settings and pins it is told to.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::preferences::{self, Document};
use crate::transfer::{Computer, File, LEFT_OUT, PATHS, is_inside, write};

/// Settings that are the same everywhere. The others are about one computer: its hotkey,
/// what is done with copies, updates.
const SINGLE: [&str; 4] = ["search_engine", "translate_to", "theme", "accent"];
/// Tables of settings.toml, taken entry by entry. Not workspaces: screens differ.
const TABLES: [&str; 5] = ["snippets", "aliases", "hotkeys", "short_names", "places"];
/// In these an entry's name is the id of a result, and its value is for that one only.
const BY_ID: [&str; 2] = ["hotkeys", "short_names"];
/// Beside settings.toml. Each script and each extension is one thing.
const FOLDERS: [&str; 2] = ["scripts", "extensions"];
const PINNED: &str = "pinned";
/// What can be kept alike, each by itself: its name in settings.toml, and how it is shown.
pub const PARTS: [(&str, &str); 10] = [
    ("snippets", "Snippets"),
    ("aliases", "Aliases and quicklinks"),
    ("hotkeys", "Hotkeys"),
    ("short_names", "Short names"),
    ("places", "Your own places for windows"),
    ("pinned", "Pins"),
    ("scripts", "Scripts"),
    ("extensions", "Extensions"),
    ("colours", "Theme and accent colour"),
    ("search", "Search engine and translation"),
];
/// Ids that mean the same on another computer. An app's is replaced by its name.
const SAME: [&str; 14] = [
    "cmd:",
    "layout:",
    "place:",
    "mode:",
    "alias:",
    "snippet:",
    "ai:",
    "script:",
    "settings:",
    "plugin:",
    "emoji:",
    "bookmark:",
    PATHS[0],
    PATHS[1],
];
const APP: &str = "app:";
/// A larger script or extension stays on its computer.
const MOST_BYTES: u64 = 8 << 20;
/// What was there before is given a time long past, and an earlier one where this was turned
/// on later. Real ones, in milliseconds, are above.
const BEFORE: u64 = 1_000_000_000_000;

/// What something is, the same on every computer.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    Text(String),
    /// The files of a script or an extension.
    Files {
        hash: String,
    },
}

/// Something's newest value, `None` once it was removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    at: u64,
    value: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Known {
    #[serde(flatten)]
    newest: Change,
    /// What this computer had when it was last looked at. It differs where something can't
    /// be here (a hotkey for an app that isn't) or has yet to arrive.
    here: Option<Value>,
    /// Another computer has it as well, or had.
    shared: bool,
}

/// What computers tell each other.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "note", rename_all = "snake_case")]
pub enum Note {
    /// Everything there is; with `answer`, the same is wanted back.
    All {
        things: BTreeMap<String, Change>,
        answer: bool,
    },
    /// The files of these, please.
    Want { names: Vec<String> },
    Files {
        name: String,
        at: u64,
        files: BTreeMap<String, File>,
    },
    /// From a newer version.
    #[serde(other)]
    Other,
}

impl Note {
    pub fn read(text: &str) -> anyhow::Result<Self> {
        Ok(serde_json::from_str(text)?)
    }

    pub fn write(&self) -> anyhow::Result<String> {
        Ok(serde_json::to_string(self)?)
    }
}

/// What to do after a [`Sync::turn`].
#[derive(Debug, Default, PartialEq)]
pub struct Turn {
    /// For the computer the note was from.
    pub answers: Vec<Note>,
    /// Something is new: every computer should get [`Sync::all`].
    pub tell: bool,
    /// A part was chosen just now: they should all answer with theirs, too.
    pub joined: bool,
    /// For [`put`].
    pub settings: Vec<(String, Option<String>)>,
    /// All pins, in order.
    pub pinned: Option<Vec<String>>,
    /// Scripts and extensions that were written or removed here.
    pub files: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Sync {
    /// The parts that were chosen when it was last asked.
    parts: BTreeSet<String>,
    things: BTreeMap<String, Known>,
}

/// What this computer has now.
#[derive(Default)]
struct Here {
    values: BTreeMap<String, Value>,
    /// There, but not to be passed on: too large, say.
    skip: BTreeSet<String>,
}

impl Sync {
    /// `sync.json`. Without a readable one everything counts as there before.
    pub fn load(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let text = serde_json::to_vec(self)?;
        if std::fs::read(path).ok().as_ref() != Some(&text) {
            crate::replace_file(path, &text)?;
        }
        Ok(())
    }

    pub fn is_on(&self) -> bool {
        !self.parts.is_empty()
    }

    /// Nothing is chosen any more.
    pub fn stop(&mut self) {
        self.parts.clear();
    }

    fn has_part(&self, name: &str) -> bool {
        part_of(name).is_some_and(|part| self.parts.contains(part))
    }

    pub fn all(&self, answer: bool) -> Note {
        let things = self.things.iter().filter(|(name, _)| self.has_part(name));
        Note::All {
            things: things
                .map(|(name, known)| (name.clone(), known.newest.clone()))
                .collect(),
            answer,
        }
    }

    /// Look at what changed here, take in `note`, and say what follows. `parts` are the
    /// names of the chosen [`PARTS`]. `now` is in
    /// milliseconds. The settings and pins it returns count as done: save this only once
    /// they are.
    pub fn turn(
        &mut self,
        note: Option<Note>,
        parts: &[String],
        computer: &Computer,
        pinned: &[String],
        now: u64,
    ) -> anyhow::Result<Turn> {
        let mut turn = Turn::default();
        let doc = std::fs::read_to_string(computer.settings)
            .context("no settings.toml")?
            .parse::<Document>()
            .context("settings.toml has a mistake")?;
        let known = PARTS.iter().map(|(part, _)| part.to_string());
        let parts: BTreeSet<String> = known.filter(|part| parts.contains(part)).collect();
        let here = Here::of(&doc, pinned, computer, &parts)?;
        turn.joined = !parts.is_subset(&self.parts);
        turn.tell = self.look(parts, &here, computer, now);
        match note {
            Some(Note::All { things, answer }) => {
                let (new, want) = self.merge(things);
                turn.tell |= new;
                if !want.is_empty() {
                    turn.answers.push(Note::Want { names: want });
                }
                if answer && !turn.tell {
                    turn.answers.push(self.all(false));
                }
            }
            Some(Note::Want { names }) => {
                let files = names.iter().filter_map(|name| self.files(name, computer));
                turn.answers.extend(files);
            }
            Some(Note::Files { name, at, files }) => {
                if self.take(&name, at, &files, computer)? {
                    turn.tell = true;
                    turn.files.push(name);
                }
            }
            Some(Note::Other) | None => {}
        }
        turn.tell |= self.settle();
        self.place(&mut turn, computer, pinned)?;
        Ok(turn)
    }

    /// Take in what changed on this computer; whether anything did.
    fn look(
        &mut self,
        parts: BTreeSet<String>,
        here: &Here,
        computer: &Computer,
        now: u64,
    ) -> bool {
        let before = std::mem::replace(&mut self.parts, parts);
        let new: BTreeSet<String> = self.parts.difference(&before).cloned().collect();
        let is_new = |name: &str| part_of(name).is_some_and(|part| new.contains(part));
        let long_past = BEFORE - now / 1000;
        self.things.retain(|name, known| {
            if !is_new(name) || here.skip.contains(name) {
                return true;
            }
            join(name, known, here.values.get(name), long_past, computer)
        });
        let mut changed = !new.is_empty();
        let names: BTreeSet<String> = self
            .things
            .keys()
            .filter(|name| self.has_part(name))
            .chain(here.values.keys())
            .filter(|name| !here.skip.contains(*name))
            .cloned()
            .collect();
        for name in names {
            let value = here.values.get(&name).cloned();
            let Some(known) = self.things.get_mut(&name) else {
                let newest = Change {
                    at: if is_new(&name) { long_past } else { now },
                    value: value.clone(),
                };
                let known = Known {
                    newest,
                    here: value,
                    shared: false,
                };
                self.things.insert(name, known);
                changed = true;
                continue;
            };
            if value == known.here {
                continue;
            }
            if value.is_none() && !can_be_here(&name, computer) {
                // Its app or its folder went, which says nothing about the other computers.
                known.here = None;
                if FOLDERS.iter().any(|folder| name.starts_with(folder)) {
                    self.things.remove(&name);
                }
                continue;
            }
            known.here = value.clone();
            if value == known.newest.value {
                continue;
            }
            known.newest = Change {
                at: now.max(known.newest.at.saturating_add(1)),
                value: match (value, &known.newest.value) {
                    (Some(Value::Text(new)), Some(Value::Text(old))) if name == PINNED => {
                        Some(Value::Text(with_those_elsewhere(&new, old, computer)))
                    }
                    (value, _) => value,
                },
            };
            changed = true;
        }
        changed
    }

    fn is_newer(&self, name: &str, change: &Change) -> bool {
        self.things
            .get(name)
            .is_none_or(|known| (change.at, &change.value) > (known.newest.at, &known.newest.value))
    }

    /// Take what is newer elsewhere; whether there was something, and whose files are needed.
    fn merge(&mut self, things: BTreeMap<String, Change>) -> (bool, Vec<String>) {
        let (mut changed, mut want) = (false, Vec::new());
        for (name, newest) in things {
            if let Some(known) = self.things.get_mut(&name)
                && known.newest == newest
            {
                known.shared = true;
            }
            if !is_known_kind(&name, newest.value.as_ref())
                || !self.has_part(&name)
                || !self.is_newer(&name, &newest)
            {
                continue;
            }
            match self.things.get_mut(&name) {
                // Removed there before the two knew of each other: it stays.
                Some(known)
                    if newest.value.is_none() && !known.shared && known.newest.at < BEFORE =>
                {
                    known.newest.at = newest.at.saturating_add(1);
                }
                known if matches!(newest.value, Some(Value::Files { .. })) => match known {
                    Some(known) if known.here == newest.value => {
                        known.newest = newest;
                        known.shared = true;
                    }
                    _ => {
                        want.push(name);
                        continue;
                    }
                },
                Some(known) => {
                    known.newest = newest;
                    known.shared = true;
                }
                None => {
                    let known = Known {
                        newest,
                        here: None,
                        shared: true,
                    };
                    self.things.insert(name, known);
                }
            }
            changed = true;
        }
        (changed, want)
    }

    /// Two computers may give the same hotkey or short name to different results. The newer
    /// one keeps it, and every computer comes to the same answer.
    fn settle(&mut self) -> bool {
        let mut changed = false;
        for table in BY_ID.into_iter().filter(|part| self.parts.contains(*part)) {
            let mut owners: HashMap<String, (u64, String)> = HashMap::new();
            let mut losers = Vec::new();
            for (name, known) in &self.things {
                let Some(Value::Text(keys)) = &known.newest.value else {
                    continue;
                };
                if split(name).0 != table {
                    continue;
                }
                let plain = keys.to_lowercase().replace(' ', "");
                let this = (known.newest.at, name.clone());
                match owners.get(&plain) {
                    Some(other) if *other > this => losers.push((name.clone(), other.0)),
                    Some((_, other)) => {
                        losers.push((other.clone(), this.0));
                        owners.insert(plain, this);
                    }
                    None => {
                        owners.insert(plain, this);
                    }
                }
            }
            for (name, at) in losers {
                if let Some(known) = self.things.get_mut(&name) {
                    known.newest = Change {
                        at: at.saturating_add(1),
                        value: None,
                    };
                    changed = true;
                }
            }
        }
        changed
    }

    /// Have on this computer what is the newest, as far as it can be here.
    fn place(
        &mut self,
        turn: &mut Turn,
        computer: &Computer,
        pinned: &[String],
    ) -> anyhow::Result<()> {
        for (name, known) in &mut self.things {
            if part_of(name).is_none_or(|part| !self.parts.contains(part)) {
                continue;
            }
            let value = match &known.newest.value {
                Some(Value::Text(list)) if name == PINNED => {
                    let mut here = pins(list);
                    here.retain(|id| local_id(id, computer).is_some());
                    Some(Value::Text(serde_json::to_string(&here)?))
                }
                Some(_) if !can_be_here(name, computer) => None,
                value => value.clone(),
            };
            if value == known.here {
                continue;
            }
            match &value {
                // It is written when it arrives.
                Some(Value::Files { .. }) => continue,
                Some(Value::Text(list)) if name == PINNED => {
                    let ids = pins(list);
                    let mut ids: Vec<String> =
                        ids.iter().filter_map(|id| local_id(id, computer)).collect();
                    let others = pinned.iter().filter(|id| shared_id(id, computer).is_none());
                    ids.extend(others.cloned());
                    turn.pinned = Some(ids);
                }
                None if name == PINNED => turn.pinned = Some(Vec::new()),
                Some(Value::Text(text)) => {
                    turn.settings.push((name.clone(), Some(text.clone())));
                }
                None if matches!(known.here, Some(Value::Files { .. })) => {
                    replace(name, &BTreeMap::new(), computer)?;
                    turn.files.push(name.clone());
                }
                None => turn.settings.push((name.clone(), None)),
            }
            known.here = value;
        }
        Ok(())
    }

    /// The files of a script or extension, if they are the newest.
    fn files(&self, name: &str, computer: &Computer) -> Option<Note> {
        let known = self.things.get(name).filter(|_| self.has_part(name))?;
        let files = read(name, computer).ok()??;
        (known.newest.value == Some(value_of(&files))).then(|| Note::Files {
            name: name.into(),
            at: known.newest.at,
            files: files
                .into_iter()
                .map(|(name, bytes)| (name, File::new(bytes)))
                .collect(),
        })
    }

    /// Write files that arrived; whether they were newer.
    fn take(
        &mut self,
        name: &str,
        at: u64,
        files: &BTreeMap<String, File>,
        computer: &Computer,
    ) -> anyhow::Result<bool> {
        let mut bytes = BTreeMap::new();
        for (file, content) in files {
            let inside = file == name || file.starts_with(&format!("{name}/"));
            ensure!(inside && is_inside(file), "{file} doesn't belong to {name}");
            bytes.insert(file.clone(), content.bytes()?);
        }
        let value = Some(value_of(&bytes));
        ensure!(
            !bytes.is_empty() && is_known_kind(name, value.as_ref()),
            "{name} is nothing to keep alike"
        );
        let newest = Change {
            at,
            value: value.clone(),
        };
        if !self.has_part(name) || !self.is_newer(name, &newest) {
            return Ok(false);
        }
        let path = computer.folder()?.join(name);
        if path.symlink_metadata().is_ok() && !matches!(read(name, computer), Ok(Some(_))) {
            log::info!("{name} stays as it is on this computer");
            return Ok(false);
        }
        replace(name, &bytes, computer)?;
        let known = Known {
            newest,
            here: value,
            shared: true,
        };
        self.things.insert(name.into(), known);
        Ok(true)
    }
}

/// The part `name` is in is chosen again. What is here now counts as there before, like on a
/// computer that joins; what isn't here comes back, as settings may have been started over.
/// `false` when it is best forgotten.
fn join(
    name: &str,
    known: &mut Known,
    here: Option<&Value>,
    long_past: u64,
    computer: &Computer,
) -> bool {
    known.here = here.cloned();
    match (here, &known.newest.value) {
        (Some(here), old) => {
            // One that was removed elsewhere meanwhile stays: turning this on removes nothing.
            known.shared = false;
            let value = match (here, old) {
                (Value::Text(new), Some(Value::Text(old))) if name == PINNED => {
                    Value::Text(with_those_elsewhere(new, old, computer))
                }
                _ => here.clone(),
            };
            known.newest = Change {
                at: long_past,
                value: Some(value),
            };
        }
        // The files are asked for again.
        (None, Some(Value::Files { .. })) => return false,
        (None, Some(_)) => known.newest.at = long_past,
        (None, None) => {}
    }
    true
}

/// Make a [`Turn`]'s changes in settings.toml.
pub fn put(doc: &mut Document, changes: &[(String, Option<String>)], computer: &Computer) {
    // First what goes, so a hotkey is free for its new result.
    let (gone, new): (Vec<_>, Vec<_>) = changes.iter().partition(|(_, value)| value.is_none());
    for (name, value) in gone.into_iter().chain(new) {
        let (kind, key) = split(name);
        if kind == "set" {
            preferences::set_str(doc, key, value.as_deref().unwrap_or_default());
            continue;
        }
        let key = match BY_ID.contains(&kind) {
            true => local_id(key, computer),
            false => Some(key.to_string()),
        };
        match (key, value) {
            (Some(key), Some(value)) => preferences::set_entry(doc, kind, None, &key, value),
            (Some(key), None) => preferences::remove_entry(doc, kind, &key),
            // Its app is gone, and nothing of it shows.
            (None, _) => {}
        }
    }
}

// ---- names -----------------------------------------------------------------------------

/// "snippets/sig" → "snippets" and "sig".
fn split(name: &str) -> (&str, &str) {
    name.split_once('/').unwrap_or((name, ""))
}

/// Which of the [`PARTS`] something belongs to.
fn part_of(name: &str) -> Option<&'static str> {
    let part = match split(name) {
        ("set", "theme" | "accent") => "colours",
        ("set", _) => "search",
        (kind, _) => kind,
    };
    PARTS
        .iter()
        .map(|(name, _)| *name)
        .find(|name| *name == part)
}

/// Whether this version keeps `name` alike, with such a value. It is from another computer.
fn is_known_kind(name: &str, value: Option<&Value>) -> bool {
    let (kind, key) = split(name);
    let files = FOLDERS.contains(&kind);
    let fits = match value {
        Some(Value::Files { .. }) => files,
        Some(Value::Text(_)) => !files,
        None => true,
    };
    fits && match kind {
        PINNED => key.is_empty(),
        "set" => SINGLE.contains(&key),
        _ if files => is_inside(name) && !key.contains('/') && !key.starts_with('.'),
        _ => TABLES.contains(&kind) && !key.is_empty(),
    }
}

/// Whether something could be on this computer: the app a hotkey opens is, say.
fn can_be_here(name: &str, computer: &Computer) -> bool {
    let (kind, key) = split(name);
    if FOLDERS.contains(&kind) {
        let folder = computer.settings.parent().map(|dir| dir.join(kind));
        return folder.is_some_and(|dir| dir.is_dir());
    }
    !BY_ID.contains(&kind) || local_id(key, computer).is_some()
}

/// What a result is called on every computer; `None` for what is only on this one.
fn shared_id(id: &str, computer: &Computer) -> Option<String> {
    if let Some(app) = computer.apps.iter().find(|app| app.id == id) {
        return Some(format!("{APP}{}", app.name.to_lowercase()));
    }
    let same = SAME.iter().any(|kind| id.starts_with(kind));
    same.then(|| computer.portable_id(id))
}

/// And back; `None` when it isn't on this computer.
fn local_id(id: &str, computer: &Computer) -> Option<String> {
    if let Some(name) = id.strip_prefix(APP) {
        let app = |app: &&crate::AppEntry| app.name.to_lowercase() == name;
        return Some(computer.apps.iter().find(app)?.id.clone());
    }
    if let Some((kind, path)) = PATHS
        .iter()
        .find_map(|kind| Some((kind, id.strip_prefix(kind)?)))
    {
        let here = computer.local_path(path);
        return Path::new(&here).exists().then(|| format!("{kind}{here}"));
    }
    SAME.iter()
        .any(|kind| id.starts_with(kind))
        .then(|| id.to_string())
}

fn pins(list: &str) -> Vec<String> {
    serde_json::from_str(list).unwrap_or_default()
}

/// The pins as they are here now, and after them those of the old list that this computer
/// doesn't show.
fn with_those_elsewhere(new: &str, old: &str, computer: &Computer) -> String {
    let mut all = pins(new);
    let elsewhere = pins(old)
        .into_iter()
        .filter(|id| local_id(id, computer).is_none());
    all.extend(elsewhere);
    serde_json::to_string(&all).unwrap_or_default()
}

// ---- this computer ---------------------------------------------------------------------

impl Here {
    /// Of the chosen `parts`.
    fn of(
        doc: &Document,
        pinned: &[String],
        computer: &Computer,
        parts: &BTreeSet<String>,
    ) -> anyhow::Result<Self> {
        let mut here = Self::default();
        for key in SINGLE {
            if let Some(text) = preferences::get_str(doc, key) {
                here.values.insert(format!("set/{key}"), Value::Text(text));
            }
        }
        for table in TABLES {
            for (key, value) in preferences::entries(doc, table) {
                let (key, value) = match table {
                    _ if BY_ID.contains(&table) => match shared_id(&key, computer) {
                        Some(id) => (id, value),
                        None => continue,
                    },
                    "aliases" => (key, computer.portable_path(&value)),
                    _ => (key, value),
                };
                let name = format!("{table}/{key}");
                here.values.insert(name, Value::Text(value));
            }
        }
        let pinned: Vec<String> = pinned
            .iter()
            .filter_map(|id| shared_id(id, computer))
            .collect();
        if !pinned.is_empty() {
            let list = serde_json::to_string(&pinned)?;
            here.values.insert(PINNED.into(), Value::Text(list));
        }
        for folder in FOLDERS.into_iter().filter(|part| parts.contains(*part)) {
            let dir = computer.folder()?.join(folder);
            let entries = match std::fs::read_dir(&dir) {
                Ok(entries) => entries,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                // Not to be taken for an empty one.
                Err(err) => return Err(err).context(dir.display().to_string()),
            };
            for entry in entries {
                let entry = entry.with_context(|| dir.display().to_string())?;
                let file = entry.file_name().to_string_lossy().into_owned();
                if is_left_out(&file) {
                    continue;
                }
                let name = format!("{folder}/{file}");
                match read(&name, computer) {
                    Ok(Some(files)) => {
                        here.values.insert(name, value_of(&files));
                    }
                    unusable => {
                        if let Err(err) = unusable {
                            log::info!("{name} stays on this computer: {err:#}");
                        }
                        here.skip.insert(name);
                    }
                }
            }
        }
        let chosen = |name: &str| part_of(name).is_some_and(|part| parts.contains(part));
        here.values.retain(|name, _| chosen(name));
        Ok(here)
    }
}

/// Files of the system, of tools and hidden ones.
fn is_left_out(file: &str) -> bool {
    file.starts_with('.')
        || LEFT_OUT.contains(&file)
        || ["Thumbs.db", "desktop.ini"].contains(&file)
}

/// The files of the script or extension `name`, by their names in the settings folder.
/// `None` if it has none, or is a link to somewhere else.
fn read(name: &str, computer: &Computer) -> anyhow::Result<Option<BTreeMap<String, Vec<u8>>>> {
    let mut files = BTreeMap::new();
    let mut room = MOST_BYTES;
    collect(
        &computer.folder()?.join(name),
        name.into(),
        &mut files,
        &mut room,
    )?;
    Ok((!files.is_empty()).then_some(files))
}

fn collect(
    path: &Path,
    name: String,
    files: &mut BTreeMap<String, Vec<u8>>,
    room: &mut u64,
) -> anyhow::Result<()> {
    let about = std::fs::symlink_metadata(path)?;
    if about.is_dir() {
        for entry in std::fs::read_dir(path)? {
            let entry = entry?;
            let file = entry.file_name().to_string_lossy().into_owned();
            if !is_left_out(&file) {
                collect(&entry.path(), format!("{name}/{file}"), files, room)?;
            }
        }
    } else if about.is_file() {
        ensure!(is_inside(&name), "{name} can't be named so everywhere");
        *room = room.checked_sub(about.len()).context("it is too large")?;
        files.insert(name, std::fs::read(path)?);
    }
    Ok(())
}

fn value_of(files: &BTreeMap<String, Vec<u8>>) -> Value {
    let mut hasher = Sha256::new();
    for (name, bytes) in files {
        for part in [name.as_bytes(), bytes] {
            hasher.update((part.len() as u64).to_be_bytes());
            hasher.update(part);
        }
    }
    let hash = hasher.finalize();
    Value::Files {
        hash: hash.iter().map(|byte| format!("{byte:02x}")).collect(),
    }
}

/// Have exactly `files` for the script or extension `name`; none removes it. What was there
/// is kept in the `backups` folder, the first of each day.
fn replace(
    name: &str,
    files: &BTreeMap<String, Vec<u8>>,
    computer: &Computer,
) -> anyhow::Result<()> {
    let folder = computer.folder()?;
    let before = match folder.join(name).exists() {
        true => read(name, computer)?.unwrap_or_default(),
        false => BTreeMap::new(),
    };
    let backup = backup_folder(folder);
    for (file, bytes) in &before {
        if files.get(file) != Some(bytes) && !backup.join(file).exists() {
            write(&backup.join(file), bytes).context("could not keep what was there")?;
        }
    }
    for file in before.keys().filter(|file| !files.contains_key(*file)) {
        std::fs::remove_file(folder.join(file)).with_context(|| file.clone())?;
    }
    for (file, bytes) in files
        .iter()
        .filter(|(file, new)| before.get(*file) != Some(new))
    {
        write(&folder.join(file), bytes).with_context(|| file.clone())?;
    }
    // Folders that are empty now. Any other is left as it is.
    let mut dirs: Vec<PathBuf> = before
        .keys()
        .flat_map(|file| Path::new(file).ancestors().skip(1))
        .filter(|dir| dir.starts_with(name))
        .map(|dir| folder.join(dir))
        .collect();
    dirs.sort();
    dirs.dedup();
    for dir in dirs.iter().rev() {
        let _ = std::fs::remove_dir(dir);
    }
    Ok(())
}

fn backup_folder(folder: &Path) -> PathBuf {
    let day = jiff::Zoned::now().strftime("%Y-%m-%d").to_string();
    folder
        .join("backups")
        .join(format!("{day} other computers"))
}

/// Keep settings.toml as it is before other computers change it, once a day.
pub fn back_up_settings(settings: &Path) -> anyhow::Result<()> {
    let folder = settings.parent().context("no settings folder")?;
    let to = backup_folder(folder).join("settings.toml");
    if !to.exists() {
        write(&to, &std::fs::read(settings)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppEntry;
    use crate::apps::Launch;

    struct Pc {
        dir: tempfile::TempDir,
        apps: Vec<AppEntry>,
        pinned: Vec<String>,
        parts: Vec<String>,
        sync: Sync,
    }

    impl Pc {
        fn new(settings: &str, apps: &[&str]) -> Self {
            let pc = Self {
                dir: tempfile::tempdir().unwrap(),
                // The same app has another id on each computer.
                apps: apps
                    .iter()
                    .map(|name| AppEntry {
                        id: format!("/apps/{name}"),
                        name: name.to_string(),
                        launch: Launch::Open(PathBuf::new()),
                        icon: None,
                        packaged: false,
                        program: None,
                        window_class: None,
                    })
                    .collect(),
                pinned: Vec::new(),
                parts: PARTS.map(|(part, _)| part.to_string()).into(),
                sync: Sync::default(),
            };
            pc.write("settings.toml", settings);
            pc
        }

        fn write(&self, name: &str, text: &str) {
            write(&self.dir.path().join(name), text.as_bytes()).unwrap();
        }

        fn read(&self, name: &str) -> Option<String> {
            std::fs::read_to_string(self.dir.path().join(name)).ok()
        }

        /// The value of a line of settings.toml.
        fn get(&self, table: &str, key: &str) -> Option<String> {
            let doc = preferences::load(&self.dir.path().join("settings.toml")).unwrap();
            match table {
                "" => preferences::get_str(&doc, key),
                _ => {
                    let entries = preferences::entries(&doc, table);
                    entries.into_iter().find(|(k, _)| k == key).map(|(_, v)| v)
                }
            }
        }

        fn change(&self, change: impl FnOnce(&mut Document)) {
            let path = self.dir.path().join("settings.toml");
            let mut doc = preferences::load(&path).unwrap();
            change(&mut doc);
            preferences::save(&path, &doc).unwrap();
        }

        fn turn(&mut self, note: Option<Note>, now: u64) -> Turn {
            let settings = self.dir.path().join("settings.toml");
            let computer = Computer {
                settings: &settings,
                home: Some(self.dir.path().to_path_buf()),
                apps: &self.apps,
            };
            // As it goes over the network.
            let note = note.map(|note| Note::read(&note.write().unwrap()).unwrap());
            let turn = self
                .sync
                .turn(note, &self.parts, &computer, &self.pinned, now)
                .unwrap();
            if !turn.settings.is_empty() {
                self.change(|doc| put(doc, &turn.settings, &computer));
            }
            if let Some(pinned) = &turn.pinned {
                self.pinned = pinned.clone();
            }
            // Nothing is left to do, and it isn't taken for a change of the user's.
            let again = self
                .sync
                .turn(None, &self.parts, &computer, &self.pinned, now)
                .unwrap();
            assert_eq!(again, Turn::default());
            let file = self.dir.path().join("sync.json");
            self.sync.save(&file).unwrap();
            self.sync = Sync::load(&file);
            turn
        }
    }

    const T: u64 = 1_800_000_000_000;

    fn hear(pc: &mut Pc, note: Note, now: u64) -> Vec<Note> {
        let turn = pc.turn(Some(note), now);
        let all = turn.tell.then(|| pc.sync.all(false));
        turn.answers.into_iter().chain(all).collect()
    }

    /// Two computers talk until neither has anything to say.
    fn meet(a: &mut Pc, b: &mut Pc, now: u64) {
        a.turn(None, now);
        b.turn(None, now);
        let mut to_b = vec![a.sync.all(true)];
        let mut to_a = vec![b.sync.all(true)];
        for _ in 0..20 {
            for note in std::mem::take(&mut to_a) {
                to_b.extend(hear(a, note, now));
            }
            for note in std::mem::take(&mut to_b) {
                to_a.extend(hear(b, note, now));
            }
            if to_a.is_empty() && to_b.is_empty() {
                return;
            }
        }
        panic!("they don't stop talking");
    }

    #[test]
    fn two_computers_become_alike() {
        let mut a = Pc::new(
            "hotkey = \"Alt+Space\"\naccent = \"blue\"\n[snippets]\nsig = \"A\"\nhi = \"Hello\\nyou\"\n",
            &[],
        );
        let mut b = Pc::new(
            "# mine\nhotkey = \"Cmd+Space\"\naccent = \"rose\"\n[snippets]\nsig = \"B\" # short\nbye = \"Bye\"\n",
            &[],
        );
        a.write("scripts/a.sh", "#!/bin/sh\necho a");
        b.write("extensions/notes/extension.toml", "name = \"Notes\"");
        b.write("extensions/notes/js/main.js", "1");
        b.write("extensions/notes/node_modules/x.js", "2");
        a.turn(None, T);
        meet(&mut a, &mut b, T + 60_000);
        for pc in [&a, &b] {
            // Of what both had, that of the first one counts.
            assert_eq!(pc.get("", "accent").unwrap(), "blue");
            assert_eq!(pc.get("snippets", "sig").unwrap(), "A");
            assert_eq!(pc.get("snippets", "hi").unwrap(), "Hello\nyou");
            assert_eq!(pc.get("snippets", "bye").unwrap(), "Bye");
            assert_eq!(pc.read("scripts/a.sh").unwrap(), "#!/bin/sh\necho a");
            assert_eq!(pc.read("extensions/notes/js/main.js").unwrap(), "1");
        }
        assert_eq!(b.get("", "hotkey").unwrap(), "Cmd+Space");
        assert!(b.read("settings.toml").unwrap().contains("# short"));
        assert_eq!(a.read("extensions/notes/node_modules/x.js"), None);

        // Changed on one and removed on the other, a different thing each.
        a.change(|doc| preferences::remove_entry(doc, "snippets", "bye"));
        b.change(|doc| preferences::set_entry(doc, "snippets", None, "sig", "New"));
        a.write("extensions/notes/js/main.js", "3");
        std::fs::remove_file(b.dir.path().join("scripts/a.sh")).unwrap();
        meet(&mut a, &mut b, T + 120_000);
        for pc in [&a, &b] {
            assert_eq!(pc.get("snippets", "bye"), None);
            assert_eq!(pc.get("snippets", "sig").unwrap(), "New");
            assert_eq!(pc.read("extensions/notes/js/main.js").unwrap(), "3");
            assert_eq!(pc.read("scripts/a.sh"), None);
        }
        // What went is kept.
        let kept = backup_folder(a.dir.path()).join("scripts/a.sh");
        assert!(kept.exists());
        let kept = backup_folder(b.dir.path()).join("extensions/notes/js/main.js");
        assert_eq!(std::fs::read_to_string(kept).unwrap(), "1");
    }

    #[test]
    fn the_last_change_counts_whatever_the_clock_says() {
        let mut a = Pc::new("[snippets]\nsig = \"1\"\n", &[]);
        let mut b = Pc::new("", &[]);
        meet(&mut a, &mut b, T);
        // An hour ahead.
        a.change(|doc| preferences::set_entry(doc, "snippets", None, "sig", "2"));
        a.turn(None, T + 3_600_000);
        meet(&mut a, &mut b, T + 1000);
        b.change(|doc| preferences::set_entry(doc, "snippets", None, "sig", "3"));
        meet(&mut a, &mut b, T + 2000);
        assert_eq!(a.get("snippets", "sig").unwrap(), "3");
    }

    #[test]
    fn hotkeys_find_the_app_again_and_wait_for_it() {
        let mut a = Pc::new("", &["Zed", "Brave"]);
        let mut b = Pc::new("[hotkeys]\n\"cmd:lock\" = \"Alt+L\"\n", &["zed"]);
        let (zed, brave) = (a.apps[0].id.clone(), a.apps[1].id.clone());
        a.change(|doc| {
            preferences::set_entry(doc, "hotkeys", None, &zed, "Alt+Z");
            preferences::set_entry(doc, "hotkeys", None, &brave, "Alt+B");
            preferences::set_entry(doc, "hotkeys", None, "workspace:work", "Alt+W");
        });
        a.pinned = vec![brave.clone(), zed.clone(), "cmd:lock".into()];
        meet(&mut a, &mut b, T);
        let here = b.apps[0].id.clone();
        assert_eq!(b.get("hotkeys", &here).unwrap(), "Alt+Z");
        assert_eq!(b.pinned, [here.clone(), "cmd:lock".into()]);
        assert!(!b.read("settings.toml").unwrap().contains("Alt+B"));
        assert!(!b.read("settings.toml").unwrap().contains("workspace"));

        // A pin less there: the one it doesn't have stays here.
        b.pinned.remove(1);
        meet(&mut a, &mut b, T + 1000);
        assert_eq!(a.pinned, [zed.clone(), brave.clone()]);
        assert_eq!(a.get("hotkeys", &brave).unwrap(), "Alt+B");

        // Once the app is there, so is its hotkey.
        b.apps.push(AppEntry {
            id: "brave.desktop".into(),
            name: "Brave".into(),
            ..b.apps[0].clone()
        });
        b.turn(None, T + 2000);
        assert_eq!(b.get("hotkeys", "brave.desktop").unwrap(), "Alt+B");
        assert_eq!(b.pinned, [here, "brave.desktop".into()]);
        // And when it goes, the others keep theirs.
        b.apps.pop();
        meet(&mut a, &mut b, T + 3000);
        assert_eq!(a.get("hotkeys", &brave).unwrap(), "Alt+B");
        assert_eq!(a.pinned, [zed, brave]);
    }

    #[test]
    fn a_hotkey_is_for_one_result() {
        let mut a = Pc::new("", &[]);
        let mut b = Pc::new("", &[]);
        meet(&mut a, &mut b, T);
        a.change(|doc| preferences::set_entry(doc, "hotkeys", None, "cmd:lock", "Alt+L"));
        a.turn(None, T + 1000);
        b.change(|doc| preferences::set_entry(doc, "hotkeys", None, "cmd:sleep", "alt + l"));
        b.turn(None, T + 2000);
        meet(&mut a, &mut b, T + 3000);
        for pc in [&a, &b] {
            assert_eq!(pc.get("hotkeys", "cmd:lock"), None);
            assert_eq!(pc.get("hotkeys", "cmd:sleep").unwrap(), "alt + l");
        }
    }

    #[test]
    fn each_part_is_chosen_by_itself() {
        let text = |sig: &str, lock: &str, accent: &str| {
            format!(
                "accent = \"{accent}\"\n[snippets]\nsig = \"{sig}\"\n[hotkeys]\n\"cmd:lock\" = \"{lock}\"\n"
            )
        };
        let mut a = Pc::new(&text("A", "Alt+A", "blue"), &[]);
        let mut b = Pc::new(&text("B", "Alt+B", "rose"), &[]);
        a.write("scripts/a.sh", "echo");
        b.parts = vec!["snippets".into(), "colours".into()];
        a.turn(None, T);
        meet(&mut a, &mut b, T + 60_000);
        let of = |pc: &Pc| {
            let lock = pc.get("hotkeys", "cmd:lock").unwrap();
            (
                pc.get("snippets", "sig").unwrap(),
                lock,
                pc.get("", "accent").unwrap(),
            )
        };
        let three = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
        assert_eq!(of(&a), three("A", "Alt+A", "blue"));
        assert_eq!(of(&b), three("A", "Alt+B", "blue"));
        assert_eq!(b.read("scripts/a.sh"), None);

        // Another colour here, and no longer the same one.
        b.parts.pop();
        b.change(|doc| preferences::set_str(doc, "accent", "teal"));
        b.change(|doc| preferences::set_entry(doc, "hotkeys", None, "cmd:lock", "Alt+C"));
        meet(&mut a, &mut b, T + 120_000);
        a.change(|doc| preferences::set_str(doc, "accent", "amber"));
        meet(&mut a, &mut b, T + 180_000);
        assert_eq!(of(&a), three("A", "Alt+A", "amber"));
        assert_eq!(of(&b), three("A", "Alt+C", "teal"));

        // Chosen again, it is as on the computer that had it all along.
        b.change(|doc| preferences::set_str(doc, "accent", "purple"));
        b.parts.extend(["colours".into(), "hotkeys".into()]);
        meet(&mut a, &mut b, T + 240_000);
        assert_eq!(of(&a), three("A", "Alt+A", "amber"));
        assert_eq!(of(&b), three("A", "Alt+A", "amber"));
        assert_eq!(b.read("scripts/a.sh"), None);
    }

    #[test]
    fn nothing_is_lost_by_joining_or_starting_over() {
        let mut a = Pc::new("[snippets]\nsig = \"A\"\nx = \"X\"\n", &[]);
        let mut b = Pc::new("", &[]);
        a.write("scripts/a.sh", "echo");
        meet(&mut a, &mut b, T);
        a.change(|doc| preferences::remove_entry(doc, "snippets", "sig"));
        meet(&mut a, &mut b, T + 1000);
        // A third one had that snippet too, and never removed it.
        let mut c = Pc::new("[snippets]\nsig = \"C\"\n", &[]);
        meet(&mut a, &mut c, T + 2000);
        assert_eq!(a.get("snippets", "sig").unwrap(), "C");

        // Off, everything deleted, on again.
        let parts = std::mem::take(&mut b.parts);
        b.turn(None, T + 2500);
        b.parts = parts;
        b.write("settings.toml", "");
        std::fs::remove_dir_all(b.dir.path().join("scripts")).unwrap();
        meet(&mut a, &mut b, T + 3000);
        for pc in [&a, &b] {
            assert_eq!(pc.get("snippets", "x").unwrap(), "X");
            assert_eq!(pc.read("scripts/a.sh").unwrap(), "echo");
        }
        // Off on one, removed on the other meanwhile, on again: turning it on removes nothing.
        let parts = std::mem::take(&mut b.parts);
        b.turn(None, T + 3200);
        a.change(|doc| preferences::remove_entry(doc, "snippets", "x"));
        meet(&mut a, &mut b, T + 3400);
        assert_eq!(b.get("snippets", "x").unwrap(), "X");
        b.parts = parts;
        meet(&mut a, &mut b, T + 3600);
        for pc in [&a, &b] {
            assert_eq!(pc.get("snippets", "x").unwrap(), "X");
        }
        // The folder alone.
        std::fs::remove_dir_all(b.dir.path().join("scripts")).unwrap();
        meet(&mut a, &mut b, T + 4000);
        assert!(a.read("scripts/a.sh").is_some());
    }

    #[test]
    fn only_what_is_kept_alike_is_taken() {
        let mut pc = Pc::new("hotkey = \"Alt+Space\"\n", &[]);
        let text = |text: &str| Some(Value::Text(text.into()));
        let files = |hash: &str| Some(Value::Files { hash: hash.into() });
        let things = [
            ("set/hotkey", text("Alt+X")),
            ("set/share_copies", text("true")),
            ("workspaces/work", text("x")),
            ("scripts/a.sh", text("x")),
            ("snippets/a", files("x")),
            ("scripts/../../a", files("x")),
            ("scripts/.a", files("x")),
            ("snippets/", text("x")),
            ("snippets/ok", text("yes")),
            ("scripts/ok.sh", files("x")),
        ];
        let things = things.map(|(name, value)| (name.to_string(), Change { at: T, value }));
        let note = Note::All {
            things: things.into(),
            answer: false,
        };
        let turn = pc.turn(Some(note), T);
        let ok = "scripts/ok.sh".to_string();
        assert_eq!(turn.answers, [Note::Want { names: vec![ok] }]);
        assert_eq!(turn.settings, [("snippets/ok".into(), Some("yes".into()))]);

        for (name, file) in [
            ("scripts/a.sh", "scripts/b.sh"),
            ("scripts/a", "scripts/a/../../x"),
            ("scripts", "scripts/a"),
            ("extensions/a/b", "extensions/a/b"),
            ("backups/a", "backups/a"),
        ] {
            let settings = pc.dir.path().join("settings.toml");
            let computer = Computer {
                settings: &settings,
                home: None,
                apps: &[],
            };
            let files = BTreeMap::from([(file.to_string(), File::new(b"x".into()))]);
            let taken = pc.sync.take(name, T, &files, &computer);
            assert!(taken.is_err(), "{name}");
        }
        assert!(!pc.dir.path().join("scripts").exists());

        // A larger one, or a link to somewhere else, isn't written over.
        pc.write("extensions/a/big", "");
        let big = pc.dir.path().join("extensions/a/big");
        let file = std::fs::File::create(&big).unwrap();
        file.set_len(MOST_BYTES + 1).unwrap();
        let files = BTreeMap::from([("extensions/a/x".to_string(), File::new(b"x".into()))]);
        let turn = pc.turn(
            Some(Note::Files {
                name: "extensions/a".into(),
                at: T,
                files,
            }),
            T,
        );
        assert_eq!(turn.files, [""; 0]);
        assert_eq!(pc.read("extensions/a/x"), None);
        let newer = Note::read(r#"{"note":"dance","at":3}"#).unwrap();
        assert_eq!(newer, Note::Other);
    }
}
