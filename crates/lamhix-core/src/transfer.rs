//! Taking your Lamhix to another computer: one file with your settings, pins, scripts and
//! extensions. It is JSON, so you can read what is in it.
//!
//! Clipboard history and what you open most stay out of it. Things that are named
//! differently on another computer are translated: an app is found again by its name, and
//! a path in your home folder is kept as `~/…`.
//!
//! Nothing is lost on the way in: what the file and this computer both have is taken from
//! the file, the rest stays, and what was replaced is copied to a `backups` folder first.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};
use toml_edit::{DocumentMut, Item, Table};

use crate::AppEntry;
use crate::preferences;
use crate::settings::is_default_elsewhere;
use crate::tools::{base64_decode, base64_encode};

/// What the file is called when it is saved.
pub const FILE_NAME: &str = "my-settings.lamhix";
/// The format's version. A file with a higher one is from a newer Lamhix.
const VERSION: u32 = 1;
/// Scripts and small extensions; not somebody's downloaded packages.
const MOST_BYTES: usize = 20 * 1024 * 1024;
/// Folders that are made again by a tool and belong to one computer.
pub(crate) const LEFT_OUT: [&str; 5] = ["node_modules", ".git", "target", "__pycache__", ".venv"];
/// The folders beside settings.toml that go along.
const FOLDERS: [&str; 2] = ["scripts", "extensions"];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bundle {
    lamhix: u32,
    /// settings.toml.
    settings: String,
    /// The names of the apps that `settings` and `pinned` mention, by id.
    #[serde(default)]
    apps: BTreeMap<String, String>,
    #[serde(default)]
    pinned: Vec<String>,
    /// `scripts/hello.ps1` and so on, always with `/`.
    #[serde(default)]
    files: BTreeMap<String, File>,
    /// What was too big or is made again by a tool.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    left_out: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum File {
    Text(String),
    Binary { base64: String },
}

impl File {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        match String::from_utf8(bytes) {
            Ok(text) => Self::Text(text),
            Err(err) => Self::Binary {
                base64: base64_encode(err.as_bytes()),
            },
        }
    }

    pub(crate) fn bytes(&self) -> anyhow::Result<Vec<u8>> {
        Ok(match self {
            Self::Text(text) => text.clone().into_bytes(),
            Self::Binary { base64 } => base64_decode(base64).context("the file is damaged")?,
        })
    }
}

/// This computer: where its settings are and what is on it.
pub struct Computer<'a> {
    pub settings: &'a Path,
    pub home: Option<PathBuf>,
    pub apps: &'a [AppEntry],
}

/// What came of bringing a file in.
#[derive(Debug, Default, PartialEq)]
pub struct Outcome {
    /// One line each, for the user.
    pub lines: Vec<String>,
    /// To pin, in this order (ids of this computer).
    pub pinned: Vec<String>,
}

/// Everything that goes along from this computer.
pub fn pack(computer: &Computer, pinned: &[String]) -> anyhow::Result<Bundle> {
    let mut doc = load(computer.settings)?;
    let mut apps = BTreeMap::new();
    let mut portable = |id: &str| {
        if let Some(app) = computer.apps.iter().find(|app| app.id == id) {
            apps.insert(id.to_string(), app.name.clone());
        }
        computer.portable_id(id)
    };
    for table in ["hotkeys", "short_names"] {
        for (id, value) in preferences::entries(&doc, table) {
            let to = portable(&id);
            preferences::set_entry(&mut doc, table, Some(&id), &to, &value);
        }
    }
    let pinned = pinned.iter().map(|id| portable(id)).collect();
    for (name, target) in preferences::entries(&doc, "aliases") {
        let to = computer.portable_path(&target);
        if to != target {
            preferences::set_entry(&mut doc, "aliases", None, &name, &to);
        }
    }

    let mut bundle = Bundle {
        lamhix: VERSION,
        settings: doc.to_string(),
        apps,
        pinned,
        files: BTreeMap::new(),
        left_out: Vec::new(),
    };
    let mut room = MOST_BYTES;
    for folder in FOLDERS {
        bundle.collect(&computer.folder()?.join(folder), folder, &mut room)?;
    }
    Ok(bundle)
}

fn load(settings: &Path) -> anyhow::Result<DocumentMut> {
    preferences::load(settings)
        .map_err(|err| anyhow::anyhow!("settings.toml has a mistake, fix it first: {err}"))
}

impl Bundle {
    /// Add the files under `dir`, called `name` in the bundle. A missing folder is empty.
    fn collect(&mut self, dir: &Path, name: &str, room: &mut usize) -> anyhow::Result<()> {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return Ok(());
        };
        for entry in entries.flatten() {
            let (Ok(kind), Some(file)) = (
                entry.file_type(),
                entry.file_name().to_str().map(str::to_string),
            ) else {
                continue;
            };
            let name = format!("{name}/{file}");
            if kind.is_dir() {
                if LEFT_OUT.contains(&file.as_str()) {
                    self.left_out.push(name);
                } else {
                    self.collect(&entry.path(), &name, room)?;
                }
            } else if kind.is_file() {
                let size = entry.metadata().map_or(0, |m| m.len()) as usize;
                if size > *room {
                    self.left_out.push(name);
                    continue;
                }
                *room -= size;
                let bytes = std::fs::read(entry.path()).with_context(|| name.clone())?;
                self.files.insert(name, File::new(bytes));
            }
        }
        Ok(())
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("could not write {}", path.display()))
    }

    /// Read a file [`Bundle::save`] wrote, on any computer.
    pub fn read(path: &Path) -> anyhow::Result<Self> {
        let bytes =
            std::fs::read(path).with_context(|| format!("could not read {}", path.display()))?;
        #[derive(Deserialize)]
        struct Version {
            lamhix: u32,
        }
        let Ok(Version { lamhix }) = serde_json::from_slice(&bytes) else {
            bail!("this is not a file of Lamhix settings");
        };
        ensure!(
            lamhix <= VERSION,
            "this file is from a newer Lamhix: update this one first"
        );
        let bundle: Self = serde_json::from_slice(&bytes).context("the file is damaged")?;
        bundle.doc()?;
        for name in bundle.files.keys() {
            ensure!(
                is_inside(name),
                "the file wants to write outside Lamhix's folders ({name})"
            );
        }
        Ok(bundle)
    }

    fn doc(&self) -> anyhow::Result<DocumentMut> {
        // Also as Lamhix reads it, so a wrong kind of value can't break the settings here.
        if let (_, Some(err)) = crate::settings::Settings::parse(&self.settings) {
            bail!("the settings in the file have a mistake: {err}");
        }
        self.settings.parse().context("the file is damaged")
    }

    /// What is in it, one line each.
    pub fn contents(&self) -> Vec<String> {
        let doc = self.settings.parse::<DocumentMut>().unwrap_or_default();
        let names = |table: &str| -> Vec<String> {
            preferences::entries(&doc, table)
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        };
        let mut lines = vec!["The hotkey, colours and other settings".to_string()];
        let mut add = |count: usize, one: &str, many: &str, list: &[String]| {
            if count > 0 {
                let what = if count == 1 { one } else { many };
                let list = if list.is_empty() {
                    String::new()
                } else {
                    format!(": {}", list.join(", "))
                };
                lines.push(format!("{count} {what}{list}"));
            }
        };
        let snippets = names("snippets");
        add(snippets.len(), "snippet", "snippets", &snippets);
        let aliases = names("aliases");
        add(aliases.len(), "quicklink", "quicklinks", &aliases);
        let places = names("places");
        add(
            places.len(),
            "place for windows",
            "places for windows",
            &places,
        );
        let workspaces: Vec<String> = doc
            .get("workspaces")
            .and_then(Item::as_table)
            .map(|table| table.iter().map(|(name, _)| name.to_string()).collect())
            .unwrap_or_default();
        add(workspaces.len(), "workspace", "workspaces", &workspaces);
        let hotkeys: Vec<String> = preferences::entries(&doc, "hotkeys")
            .into_iter()
            .map(|(_, keys)| keys)
            .collect();
        add(hotkeys.len(), "hotkey", "hotkeys", &hotkeys);
        let short: Vec<String> = preferences::entries(&doc, "short_names")
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        add(short.len(), "short name", "short names", &short);
        add(self.pinned.len(), "pinned result", "pinned results", &[]);
        let scripts = self.names_in("scripts");
        add(scripts.len(), "script", "scripts", &scripts);
        let extensions = self.names_in("extensions");
        add(extensions.len(), "extension", "extensions", &extensions);
        for name in &self.left_out {
            lines.push(format!("Without {name}: too big, or made again by a tool"));
        }
        lines
    }

    /// Whether it brings programs, which are only as safe as who the file is from.
    pub fn has_programs(&self) -> bool {
        !self.files.is_empty()
    }

    /// The files and folders right inside `folder`.
    fn names_in(&self, folder: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .files
            .keys()
            .filter_map(|file| file.strip_prefix(folder)?.strip_prefix('/'))
            .filter_map(|rest| rest.split('/').next())
            .map(str::to_string)
            .collect();
        names.dedup();
        names
    }

    /// Bring everything into this computer's settings and folders.
    pub fn unpack(&self, computer: &Computer) -> anyhow::Result<Outcome> {
        let mut outcome = Outcome::default();
        let new = self.doc()?;
        let mut doc = load(computer.settings)?;
        let mut missing: Vec<String> = Vec::new();
        for (key, item) in new.iter() {
            match key {
                "hotkeys" | "short_names" => {
                    for (id, keys) in preferences::entries(&new, key) {
                        match self.local_id(&id, computer) {
                            Ok(id) => set_unique(&mut doc, key, &id, &keys),
                            Err(name) => missing.push(format!("{name} ({keys})")),
                        }
                    }
                }
                // Cmd+Space from a Mac is nothing to press on Windows.
                "hotkey" if item.as_str().is_some_and(is_default_elsewhere) => {}
                _ => merge(doc.as_table_mut(), key, item),
            }
        }
        for id in &self.pinned {
            if let Ok(id) = self.local_id(id, computer) {
                outcome.pinned.push(id);
            }
        }

        // First copy what is about to be replaced, then write.
        let folder = computer.folder()?;
        let mut changed: Vec<(PathBuf, String, Vec<u8>)> = Vec::new();
        changed.push((
            computer.settings.to_path_buf(),
            "settings.toml".into(),
            doc.to_string().into_bytes(),
        ));
        for (name, file) in &self.files {
            ensure!(is_inside(name), "{name} is outside Lamhix's folders");
            changed.push((folder.join(name), name.clone(), file.bytes()?));
        }
        changed.retain(|(path, _, bytes)| std::fs::read(path).ok().as_ref() != Some(bytes));
        let now = jiff::Zoned::now().strftime("%Y-%m-%d %H-%M-%S").to_string();
        let backup = folder.join("backups").join(now);
        let mut backed_up = false;
        for (path, name, _) in &changed {
            if path.exists() {
                let to = backup.join(name);
                std::fs::create_dir_all(to.parent().unwrap_or(&backup))?;
                std::fs::copy(path, &to)
                    .with_context(|| format!("could not back up {}", path.display()))?;
                backed_up = true;
            }
        }
        for (path, _, bytes) in &changed {
            write(path, bytes).with_context(|| format!("could not write {}", path.display()))?;
        }

        if changed.is_empty() {
            outcome
                .lines
                .push("Everything in the file was here already".into());
        } else {
            outcome.lines.extend(self.contents());
        }
        if !missing.is_empty() {
            outcome.lines.push(format!(
                "Not on this computer, so their keys are free: {}",
                missing.join(", ")
            ));
        }
        if backed_up {
            outcome.lines.push(format!(
                "What was here before is in {}",
                computer.portable_path(&backup.to_string_lossy())
            ));
        }
        Ok(outcome)
    }

    /// An id of the bundle on this computer, or what it is called when it isn't here.
    fn local_id(&self, id: &str, computer: &Computer) -> Result<String, String> {
        if let Some(name) = self.apps.get(id) {
            let same = |app: &&AppEntry| app.id == *id;
            let named = |app: &&AppEntry| app.name.to_lowercase() == name.to_lowercase();
            let app = computer.apps.iter().find(same);
            return match app.or_else(|| computer.apps.iter().find(named)) {
                Some(app) => Ok(app.id.clone()),
                None => Err(name.clone()),
            };
        }
        for kind in PATHS {
            if let Some(path) = id.strip_prefix(kind) {
                let here = computer.local_path(path);
                return if Path::new(&here).exists() {
                    Ok(format!("{kind}{here}"))
                } else {
                    Err(path.to_string())
                };
            }
        }
        Ok(id.to_string())
    }
}

/// Ids that are a path after this.
pub(crate) const PATHS: [&str; 2] = ["file:", "project:"];

impl Computer<'_> {
    /// Where settings.toml, scripts and extensions are.
    pub(crate) fn folder(&self) -> anyhow::Result<&Path> {
        self.settings.parent().context("no settings folder")
    }

    pub(crate) fn portable_id(&self, id: &str) -> String {
        for kind in PATHS {
            if let Some(path) = id.strip_prefix(kind) {
                return format!("{kind}{}", self.portable_path(path));
            }
        }
        id.to_string()
    }

    /// A path in the home folder as `~/…`; anything else as it is.
    pub(crate) fn portable_path(&self, path: &str) -> String {
        let home = self.home.as_ref().map(|home| home.to_string_lossy());
        match home.and_then(|home| path.strip_prefix(&*home)) {
            Some(rest) if rest.starts_with(['/', '\\']) => {
                format!("~{}", rest.replace('\\', "/"))
            }
            _ => path.to_string(),
        }
    }

    pub(crate) fn local_path(&self, path: &str) -> String {
        match (path.strip_prefix("~/"), &self.home) {
            (Some(rest), Some(home)) => rest
                .split('/')
                .fold(home.clone(), |path, part| path.join(part))
                .to_string_lossy()
                .into_owned(),
            _ => path.to_string(),
        }
    }
}

/// Whether a file's name stays inside [`FOLDERS`] on every system.
pub(crate) fn is_inside(name: &str) -> bool {
    let mut parts = name.split('/');
    parts.next().is_some_and(|first| FOLDERS.contains(&first))
        && name.contains('/')
        && parts.all(|part| {
            !part.is_empty()
                && !part.chars().all(|c| c == '.' || c == ' ')
                && !part.contains(['\\', ':', '\0'])
        })
}

/// Give a hotkey or short name to `id`, taking it from whatever had it here.
fn set_unique(doc: &mut DocumentMut, table: &str, id: &str, keys: &str) {
    let plain = |keys: &str| keys.to_lowercase().replace(' ', "");
    for (other, theirs) in preferences::entries(doc, table) {
        if other != id && plain(&theirs) == plain(keys) {
            preferences::remove_entry(doc, table, &other);
        }
    }
    preferences::set_entry(doc, table, None, id, keys);
}

/// Put `item` in `into`, keeping comments and, in tables, what only `into` has.
fn merge(into: &mut Table, key: &str, item: &Item) {
    if let Some(from) = item.as_table() {
        if !into.get(key).is_some_and(Item::is_table) {
            into.insert(key, Item::Table(Table::new()));
        }
        if let Some(into) = into.get_mut(key).and_then(Item::as_table_mut) {
            for (key, item) in from.iter() {
                merge(into, key, item);
            }
        }
    } else if let Some(value) = item.as_value() {
        preferences::put(into, key, value.clone());
    } else {
        into.insert(key, item.clone());
    }
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::replace_file(path, bytes)?;
    // A script that starts with #! is run directly.
    #[cfg(unix)]
    if bytes.starts_with(b"#!") {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, name: &str) -> AppEntry {
        AppEntry {
            id: id.into(),
            name: name.into(),
            launch: crate::apps::Launch::Open(id.into()),
            icon: None,
            packaged: false,
            program: None,
            window_class: None,
        }
    }

    /// A computer with its own home folder and `settings` in it.
    struct Pc {
        dir: tempfile::TempDir,
        apps: Vec<AppEntry>,
    }

    impl Pc {
        fn new(settings: &str, apps: Vec<AppEntry>) -> Self {
            let pc = Self {
                dir: tempfile::tempdir().unwrap(),
                apps,
            };
            if !settings.is_empty() {
                pc.write("config/settings.toml", settings);
            }
            pc
        }
        fn path(&self, name: &str) -> PathBuf {
            name.split('/')
                .fold(self.dir.path().to_path_buf(), |path, part| path.join(part))
        }
        fn write(&self, name: &str, bytes: impl AsRef<[u8]>) {
            super::write(&self.path(name), bytes.as_ref()).unwrap();
        }
        fn read(&self, name: &str) -> String {
            std::fs::read_to_string(self.path(name)).unwrap()
        }
        fn with<T>(&self, f: impl FnOnce(&Computer) -> T) -> T {
            f(&Computer {
                settings: &self.path("config/settings.toml"),
                home: Some(self.dir.path().to_path_buf()),
                apps: &self.apps,
            })
        }
        /// Save this one's file and read it back, as the other computer would.
        fn file(&self, pinned: &[&str]) -> Bundle {
            let pinned: Vec<String> = pinned.iter().map(|id| id.to_string()).collect();
            let bundle = self.with(|pc| pack(pc, &pinned)).unwrap();
            let path = self.path(FILE_NAME);
            bundle.save(&path).unwrap();
            assert_eq!(Bundle::read(&path).unwrap(), bundle);
            bundle
        }
        fn settings(&self) -> crate::settings::Settings {
            let (settings, error) =
                crate::settings::Settings::parse(&self.read("config/settings.toml"));
            assert_eq!(error, None);
            settings
        }
    }

    #[test]
    fn a_new_computer_gets_everything() {
        let old = Pc::new("", vec![]);
        let work = old.path("Work");
        std::fs::create_dir_all(&work).unwrap();
        let toml = |path: &Path| format!("'{}'", path.display());
        old.write(
            "config/settings.toml",
            format!(
                "hotkey = \"Ctrl+Space\"\naccent = \"blue\"\n[aliases]\nwork = {}\ngh = \"https://github.com\"\n[snippets]\nsig = \"تحياتي،\\nسام\"\n",
                toml(&work)
            ),
        );
        old.write("config/scripts/hi.ps1", "echo hi");
        old.write("config/extensions/hello/icon.png", [0x89, 0x50, 0xff, 0]);
        old.write("config/extensions/hello/node_modules/x/a.js", "1");
        old.write("config/clipboard.json", "private");

        let bundle = old.file(&["cmd:lock"]);
        assert!(!serde_json::to_string(&bundle).unwrap().contains("private"));
        let new = Pc::new("", vec![]);
        let outcome = new.with(|pc| bundle.unpack(pc)).unwrap();
        assert_eq!(outcome.pinned, ["cmd:lock"]);
        assert_eq!(
            outcome.lines,
            [
                "The hotkey, colours and other settings",
                "1 snippet: sig",
                "2 quicklinks: work, gh",
                "1 pinned result",
                "1 script: hi.ps1",
                "1 extension: hello",
                "Without extensions/hello/node_modules: too big, or made again by a tool",
            ]
        );
        let settings = new.settings();
        assert_eq!(settings.hotkey, "Ctrl+Space");
        assert_eq!(settings.accent, "blue");
        assert_eq!(settings.snippets["sig"], "تحياتي،\nسام");
        assert_eq!(settings.aliases["work"], "~/Work");
        assert_eq!(new.read("config/scripts/hi.ps1"), "echo hi");
        let icon = std::fs::read(new.path("config/extensions/hello/icon.png")).unwrap();
        assert_eq!(icon, [0x89, 0x50, 0xff, 0]);
        // Once more changes nothing.
        let again = new.with(|pc| bundle.unpack(pc)).unwrap();
        assert_eq!(again.lines, ["Everything in the file was here already"]);
        assert!(!new.path("config/backups").exists());
    }

    #[test]
    fn a_hotkey_nobody_chose_stays_behind() {
        let (mac, other) = ("Cmd+Space", "Alt+Space");
        let elsewhere = if cfg!(target_os = "macos") {
            other
        } else {
            mac
        };
        for (sent, here, kept) in [
            (elsewhere, "Ctrl+K", "Ctrl+K"),
            (elsewhere, crate::settings::HOTKEY, crate::settings::HOTKEY),
            ("Ctrl+Space", "Ctrl+K", "Ctrl+Space"),
        ] {
            let old = Pc::new(&format!("hotkey = \"{sent}\"\n"), vec![]);
            let new = Pc::new(&format!("hotkey = \"{here}\"\n"), vec![]);
            let bundle = old.file(&[]);
            new.with(|pc| bundle.unpack(pc)).unwrap();
            assert_eq!(new.settings().hotkey, kept, "{sent} to {here}");
        }
    }

    #[test]
    fn what_was_here_stays_or_is_backed_up() {
        let old = Pc::new("accent = \"blue\"\n[snippets]\nsig = \"new\"\n", vec![]);
        old.write("config/scripts/hi.ps1", "new");
        let here = "# mine\naccent = \"rose\" # nice\ntheme = \"dark\"\n[snippets]\nsig = \"old\"\naddr = \"Amman\"\n";
        let new = Pc::new(here, vec![]);
        new.write("config/scripts/hi.ps1", "old");
        new.write("config/scripts/mine.ps1", "mine");
        let outcome = new.with(|pc| old.file(&[]).unpack(pc)).unwrap();
        assert_eq!(
            new.read("config/settings.toml"),
            "# mine\naccent = \"blue\" # nice\ntheme = \"dark\"\n[snippets]\nsig = \"new\"\naddr = \"Amman\"\n"
        );
        assert_eq!(new.read("config/scripts/hi.ps1"), "new");
        assert_eq!(new.read("config/scripts/mine.ps1"), "mine");
        let last = outcome.lines.last().unwrap();
        let backup = last.strip_prefix("What was here before is in ~/").unwrap();
        assert_eq!(new.read(&format!("{backup}/settings.toml")), here);
        assert_eq!(new.read(&format!("{backup}/scripts/hi.ps1")), "old");
        assert!(!new.path(&format!("{backup}/scripts/mine.ps1")).exists());
    }

    #[test]
    fn apps_and_folders_are_found_again() {
        let old = Pc::new(
            "",
            vec![app("Brave.Win", "Brave"), app("Steam.Win", "Steam")],
        );
        let (file, gone) = (old.path("Docs/cv.txt"), old.path("gone.txt"));
        old.write(
            "config/settings.toml",
            format!(
                "[hotkeys]\n\"Brave.Win\" = \"Alt+O\"\n\"Steam.Win\" = \"Alt+S\"\n'file:{}' = \"Alt+D\"\n'file:{}' = \"Alt+G\"\n\"cmd:lock\" = \"Alt+L\"\n[short_names]\n\"Brave.Win\" = \"b\"\n",
                file.display(),
                gone.display()
            ),
        );
        let new = Pc::new(
            "[hotkeys]\n\"cmd:sleep\" = \"alt + o\"\n\"cmd:mute\" = \"Alt+M\"\n",
            vec![app("/Applications/Brave.app", "brave")],
        );
        new.write("Docs/cv.txt", "");
        let bundle = old.file(&["Steam.Win", "Brave.Win"]);
        let outcome = new.with(|pc| bundle.unpack(pc)).unwrap();
        assert_eq!(outcome.pinned, ["/Applications/Brave.app"]);
        let settings = new.settings();
        let expected = BTreeMap::from(
            [
                ("/Applications/Brave.app".to_string(), "Alt+O"),
                (
                    format!("file:{}", new.path("Docs/cv.txt").display()),
                    "Alt+D",
                ),
                ("cmd:lock".into(), "Alt+L"),
                ("cmd:mute".into(), "Alt+M"),
            ]
            .map(|(id, keys)| (id, keys.to_string())),
        );
        assert_eq!(settings.hotkeys, expected);
        assert_eq!(settings.short_names["/Applications/Brave.app"], "b");
        assert!(
            outcome.lines.contains(
                &"Not on this computer, so their keys are free: Steam (Alt+S), ~/gone.txt (Alt+G)"
                    .to_string()
            )
        );
    }

    #[test]
    fn bad_files_are_turned_down() {
        let pc = Pc::new("", vec![]);
        let read = |text: &str| {
            pc.write("bad", text);
            format!("{:#}", Bundle::read(&pc.path("bad")).unwrap_err())
        };
        assert!(read("hello").contains("not a file of Lamhix settings"));
        assert!(read("{}").contains("not a file of Lamhix settings"));
        assert!(read(r#"{"lamhix": 2}"#).contains("newer Lamhix"));
        assert!(read(r#"{"lamhix": 1, "settings": "hotkey = 5"}"#).contains("mistake"));
        for name in [
            "scripts/../../x.exe",
            "settings.toml",
            "scripts",
            "scripts/",
            "/scripts/x",
            "scripts/..\\\\..\\\\x.exe",
            "scripts/C:x",
            "extensions/a/../../../x",
        ] {
            let text = format!(r#"{{"lamhix": 1, "settings": "", "files": {{"{name}": "x"}}}}"#);
            assert!(read(&text).contains("outside"), "{name}");
        }
    }
}
