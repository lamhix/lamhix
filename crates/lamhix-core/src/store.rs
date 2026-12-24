//! The store: extensions you add without leaving Lamhix. `store ` lists them; Enter
//! installs one, and it works at once.
//!
//! They are made in a repository of their own, [`REPO`], which puts them all in one file,
//! the list. Lamhix has the one from when it was built, so the store is there without a
//! connection, and the app fetches newer ones. It takes them only with a signature, so each
//! extension is exactly the one that was taken in there. All of them are JavaScript that
//! Lamhix keeps away from the computer (`lamhix-js`).

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, LazyLock, RwLock};

use anyhow::{Context as _, ensure};
use serde::Deserialize;

use crate::items::{Action, Glyph, Item};
use crate::plugins::{self, Plugin, Program};
use crate::update;

/// Typing this first lists the store.
pub const PREFIX: &str = "store ";

/// The repository the extensions are made in.
pub const REPO: &str = "lamhix/extensions";

/// The list and its signature, in [`REPO`] and where a fetched one is kept.
pub const LIST: &str = "store.json";
pub const SIGNATURE: &str = "store.json.minisig";

/// The public key of lists. Its secret half is on GitHub, which signs each new list, so it
/// is good for lists only: Lamhix itself has the key of its releases.
const KEYS: &str = include_str!("store.pub");

/// In the folder of an extension from the store: the names of the files it brought. A
/// folder without it is the user's own, and the store keeps away from it.
const BROUGHT: &str = ".from-store";

/// The one that says what the extension is.
const MANIFEST: &str = "extension.toml";

/// What the store has.
pub struct Store {
    /// Counted up with each new list, so that an old one can't pass for a new one.
    pub number: u64,
    offers: Vec<Offer>,
    /// What was left out, and why: one for a newer Lamhix, or a mistake.
    pub left_out: Vec<String>,
}

/// An extension the store has.
pub struct Offer {
    pub plugin: Plugin,
    files: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct List {
    number: u64,
    extensions: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    id: String,
    files: BTreeMap<String, String>,
}

static STORE: LazyLock<RwLock<Arc<Store>>> = LazyLock::new(|| {
    let built_in = Store::parse(include_str!("store.json")).unwrap_or_else(|err| {
        log::error!("store: {err:#}");
        Store {
            number: 0,
            offers: Vec::new(),
            left_out: Vec::new(),
        }
    });
    RwLock::new(Arc::new(built_in))
});

/// The store as it is now.
pub fn current() -> Arc<Store> {
    STORE.read().unwrap_or_else(|err| err.into_inner()).clone()
}

/// Go on with this list if it is newer than the one there is. Says whether it was.
pub fn take(list: &str, signature: &str) -> anyhow::Result<bool> {
    take_with(verify, list, signature)
}

/// Whether the list has the signature of the store, or that of Lamhix's releases.
pub fn verify(list: &str, signature: &str) -> anyhow::Result<()> {
    update::verify_with(KEYS, list, signature).or_else(|_| update::verify(list, signature))
}

/// [`take`] with another check of the signature, for tests.
pub fn take_with(
    verify: impl Fn(&str, &str) -> anyhow::Result<()>,
    list: &str,
    signature: &str,
) -> anyhow::Result<bool> {
    verify(list, signature).context("the list of the store")?;
    let store = Store::parse(list)?;
    let mut current = STORE.write().unwrap_or_else(|err| err.into_inner());
    let newer = store.number > current.number;
    if newer {
        for extension in &store.left_out {
            log::warn!("store: left out {extension}");
        }
        *current = Arc::new(store);
    }
    Ok(newer)
}

/// Whether this installed extension came from the store.
pub fn brought(dir: &Path) -> bool {
    dir.join(BROUGHT).is_file()
}

/// A name that stays in its folder and is not one that Lamhix or the extension itself
/// writes there.
fn is_file_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        && !name.ends_with('.')
        && !name.eq_ignore_ascii_case("storage.json")
}

impl Store {
    pub fn parse(list: &str) -> anyhow::Result<Self> {
        let list: List = serde_json::from_str(list)?;
        let mut offers = Vec::new();
        let mut left_out = Vec::new();
        for Listed { id, files } in list.extensions {
            match Offer::new(&id, files) {
                Ok(offer) => offers.push(offer),
                // The others are still good.
                Err(err) => left_out.push(format!("{id}: {err:#}")),
            }
        }
        offers.sort_by_key(|offer: &Offer| offer.plugin.name.to_lowercase());
        Ok(Self {
            number: list.number,
            offers,
            left_out,
        })
    }

    pub fn offers(&self) -> &[Offer] {
        &self.offers
    }

    fn offer(&self, id: &str) -> Option<&Offer> {
        self.offers.iter().find(|offer| offer.plugin.id == id)
    }
}

impl Offer {
    fn new(id: &str, files: BTreeMap<String, String>) -> anyhow::Result<Self> {
        ensure!(is_file_name(id) && !id.contains('.'), "a bad id");
        for name in files.keys() {
            ensure!(is_file_name(name), "a bad file name: {name}");
        }
        let manifest = files.get(MANIFEST).context("no extension.toml")?;
        let mut plugin = plugins::parse(Path::new(id), manifest)?;
        plugin.picture = files.get(plugins::ICON).map(|text| text.as_str().into());
        let Program::Script(script) = &plugin.run else {
            anyhow::bail!("not in JavaScript");
        };
        ensure!(files.contains_key(&script.main), "its main file is missing");
        Ok(Self { plugin, files })
    }

    /// The installed one, from the store or the user's own with the same folder name.
    fn installed<'a>(&self, plugins: &'a [Plugin]) -> Option<&'a Plugin> {
        plugins.iter().find(|p| p.id == self.plugin.id)
    }

    fn is_newer(&self, than: &Plugin) -> bool {
        than.from_store && self.plugin.version > than.version
    }

    pub fn sites(&self) -> &[String] {
        sites(&self.plugin)
    }

    /// Whether the people who make Lamhix made it. The repository lets no other one say so.
    fn is_official(&self) -> bool {
        self.plugin.author.as_deref() == Some("Lamhix")
    }

    /// What it does and who made it.
    fn about(&self) -> String {
        let about = self.plugin.description.as_deref();
        let maker = match &self.plugin.author {
            _ if self.is_official() => Some("Official".to_owned()),
            author => author.as_ref().map(|author| format!("By {author}")),
        };
        let parts: Vec<&str> = about.into_iter().chain(maker.as_deref()).collect();
        parts.join(" · ")
    }

    /// What it can reach, for whoever is about to install it.
    fn reach(&self) -> String {
        let mut owners: Vec<&str> = self.sites().iter().map(|site| owner(site)).collect();
        owners.dedup();
        match owners.as_slice() {
            [] => "Never goes online".into(),
            owners => format!("Goes only to {}", owners.join(", ")),
        }
    }
}

/// Whose site it is: `open-meteo.com` for `api.open-meteo.com`, as the row has little room.
/// The whole name where the end may be shared by many, as in `example.co.uk`.
fn owner(site: &str) -> &str {
    let mut dots = site.rmatch_indices('.').map(|(at, _)| at);
    match (dots.next(), dots.next()) {
        (Some(last), Some(before)) if last - before > 4 => &site[before + 1..],
        _ => site,
    }
}

fn sites(plugin: &Plugin) -> &[String] {
    match &plugin.run {
        Program::Script(script) => &script.sites,
        Program::Command(_) => &[],
    }
}

/// Put the store's extension `id` in the extensions folder, or its newer version over the
/// old. What it saved stays.
pub fn install(id: &str, extensions: &Path, installed: &[Plugin]) -> anyhow::Result<()> {
    let store = current();
    let offer = store
        .offer(id)
        .with_context(|| format!("the store has no {id}"))?;
    offer.install(extensions, installed)
}

impl Offer {
    fn install(&self, extensions: &Path, installed: &[Plugin]) -> anyhow::Result<()> {
        let id = &self.plugin.id;
        let name = &self.plugin.name;
        let dir = extensions.join(id);
        if dir.join(MANIFEST).exists() && !brought(&dir) {
            anyhow::bail!("you already have an extension of your own in the folder {id}");
        }
        if let Some(other) = installed
            .iter()
            .find(|p| p.id != *id && p.keyword == self.plugin.keyword)
        {
            anyhow::bail!(
                "{} already uses the keyword \"{}\" that {name} needs",
                other.name,
                other.keyword
            );
        }
        std::fs::create_dir_all(&dir)?;
        let old = brought_files(&dir).unwrap_or_default();
        let gone = |name: &&String| !self.files.contains_key(*name);
        // Both lists until the old files are gone, or one could be forgotten there.
        let all: Vec<&String> = self.files.keys().chain(old.iter().filter(gone)).collect();
        let all: Vec<&str> = all.into_iter().map(String::as_str).collect();
        crate::replace_file(&dir.join(BROUGHT), all.join("\n").as_bytes())?;
        // The manifest last: with it the extension is there, so the rest must be by then.
        for (name, text) in self.files.iter().filter(|(name, _)| *name != MANIFEST) {
            crate::replace_file(&dir.join(name), text.as_bytes())?;
        }
        crate::replace_file(&dir.join(MANIFEST), self.files[MANIFEST].as_bytes())?;
        for name in old.iter().filter(gone) {
            std::fs::remove_file(dir.join(name)).ok();
        }
        Ok(())
    }
}

/// The files the store put in this folder; `None` when it isn't from the store.
fn brought_files(dir: &Path) -> Option<Vec<String>> {
    let names = std::fs::read_to_string(dir.join(BROUGHT)).ok()?;
    let names = names.lines().filter(|name| is_file_name(name));
    Some(names.map(str::to_owned).collect())
}

/// Take an extension from the store away again. What it saved stays, for the case that it
/// comes back, and so does everything else that the store didn't put there.
pub fn remove(id: &str, extensions: &Path) -> anyhow::Result<()> {
    let dir = extensions.join(id);
    let mut names =
        brought_files(&dir).with_context(|| format!("{id} didn't come from the store"))?;
    // The manifest first: without it nothing is left half there.
    names.sort_by_key(|name| name != MANIFEST);
    for name in names.iter().map(String::as_str).chain([BROUGHT]) {
        match std::fs::remove_file(dir.join(name)) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => return Err(err.into()),
            _ => {}
        }
    }
    // Only when nothing is left in it.
    std::fs::remove_dir(&dir).ok();
    Ok(())
}

/// Installed ones that Lamhix brought a newer version of and may replace by itself: those
/// that don't go to more sites than the user agreed to.
pub fn updates(installed: &[Plugin]) -> Vec<String> {
    current()
        .offers
        .iter()
        .filter(|offer| {
            offer.installed(installed).is_some_and(|old| {
                offer.is_newer(old) && offer.sites().iter().all(|s| sites(old).contains(s))
            })
        })
        .map(|offer| offer.plugin.id.clone())
        .collect()
}

/// The rows for `store …`; `None` when that isn't what was typed.
pub fn search(query: &str, installed: &[Plugin]) -> Option<Vec<Item>> {
    let start = query.trim_start();
    let typed = match start.get(..PREFIX.len()) {
        Some(prefix) if prefix.eq_ignore_ascii_case(PREFIX) => &start[PREFIX.len()..],
        _ => return None,
    };
    let words = plugins::word(typed);
    let store = current();
    let mut rows: Vec<Item> = store
        .offers
        .iter()
        .filter(|offer| {
            let plugin = &offer.plugin;
            let all = [&plugin.id, &plugin.name, &plugin.keyword]
                .into_iter()
                .chain(&plugin.also)
                .chain(&plugin.description);
            words.is_empty() || all.into_iter().any(|t| plugins::word(t).contains(&words))
        })
        .map(|offer| row(offer, offer.installed(installed)))
        .collect();
    // The one a link asked for by its id, then what there is to do.
    let asked = format!("store:{words}");
    rows.sort_by_key(|row| match row.kind {
        _ if row.id == asked => 0,
        "Update" => 1,
        "Get" => 2,
        _ => 3,
    });
    if rows.is_empty() {
        rows.push(
            Item::new(
                "store:none",
                "The store has no such extension yet",
                Action::SetQuery(PREFIX.into()),
            )
            .subtitle("Enter shows all it has")
            .glyph(Glyph::Text("◆".into())),
        );
    }
    Some(rows)
}

fn row(offer: &Offer, old: Option<&Plugin>) -> Item {
    let plugin = &offer.plugin;
    let about = offer.about();
    let open = Action::SetQuery(format!("{} ", plugin.keyword));
    let get = Action::InstallExtension(plugin.id.clone());
    let (kind, action, subtitle) = match old {
        None => ("Get", get, format!("{about} · {}", offer.reach())),
        Some(old) if offer.is_newer(old) => ("Update", get, format!("{about} · {}", offer.reach())),
        Some(old) if old.from_store => (
            "Installed",
            open,
            format!("{about} · Type {} and a space", plugin.keyword),
        ),
        Some(_) => ("Your own", open, "You have your own in its folder".into()),
    };
    Item::new(format!("store:{}", plugin.id), &plugin.name, action)
        .subtitle(subtitle)
        .kind(kind)
        .glyph(plugin.glyph())
}

/// In a normal search: an extension you don't have, when what you typed is what it is for.
pub fn hint(query: &str, installed: &[Plugin]) -> Option<Item> {
    let typed = plugins::word(query);
    let first = typed.split(' ').next().filter(|word| !word.is_empty())?;
    let store = current();
    let offer = store.offers.iter().find(|offer| {
        let plugin = &offer.plugin;
        offer.installed(installed).is_none()
            && (plugin.answers_to(first)
                || plugin.answers_to(&typed)
                || plugins::word(&plugin.name) == typed)
    })?;
    let mut item = row(offer, None);
    item.title = format!("Get {}", offer.plugin.name);
    Some(item.kind("Store"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(dir: &Path) -> Vec<Plugin> {
        plugins::discover(dir).0
    }

    fn store(files: &[(&str, &str)]) -> Store {
        let files: BTreeMap<&str, &str> = files.iter().copied().collect();
        let list = serde_json::json!({
            "number": 7,
            "extensions": [{ "id": "one", "files": files }],
        });
        Store::parse(&list.to_string()).unwrap()
    }

    const ONE: &str = "name = \"One\"\nkeyword = \"one\"\nmain = \"main.js\"\nversion = ";

    #[test]
    fn everything_built_in_can_be_trusted_and_found() {
        let store = Store::parse(include_str!("store.json")).unwrap();
        let list: List = serde_json::from_str(include_str!("store.json")).unwrap();
        assert_eq!(store.left_out, [""; 0]);
        assert_eq!(store.offers.len(), list.extensions.len());
        let mut words = std::collections::HashSet::new();
        for Offer { plugin, .. } in &store.offers {
            let id = &plugin.id;
            assert!(
                plugin.version > 0 && plugin.glyph() != Glyph::Text("◆".into()),
                "{id}"
            );
            assert!(plugin.description.is_some(), "{id}");
            for word in std::iter::once(&plugin.keyword).chain(&plugin.also) {
                assert!(words.insert(plugins::word(word)), "{id}: {word} twice");
            }
        }
    }

    #[test]
    fn leaves_out_what_does_not_fit() {
        let manifest = format!("{ONE}1");
        let offers = |files: &[(&str, &str)]| store(files).offers.len();
        let main = ("main.js", "");
        assert_eq!(offers(&[(MANIFEST, &manifest), main]), 1);
        assert_eq!(offers(&[(MANIFEST, &manifest)]), 0);
        assert_eq!(offers(&[main]), 0);
        for name in [
            "../x",
            "a/b",
            "a\\b",
            ".from-store",
            "storage.json",
            "",
            "C:x",
        ] {
            assert_eq!(
                offers(&[(MANIFEST, &manifest), main, (name, "")]),
                0,
                "{name}"
            );
        }
        // The store has no programs of the computer.
        let program = "name = \"One\"\nkeyword = \"one\"\nrun = [\"sh\"]";
        assert_eq!(offers(&[(MANIFEST, program), main]), 0);
        // One written for a later Lamhix.
        let later = format!("{manifest}\nlamhix = \"999.0.0\"");
        assert_eq!(offers(&[(MANIFEST, &later), main]), 0);
        let list = r#"{"number": 1, "extensions": [{"id": "../one", "files": {}}]}"#;
        assert!(Store::parse(list).unwrap().offers.is_empty());
    }

    #[test]
    fn takes_only_what_is_signed() {
        let before = current().number;
        let list = r#"{"number": 999999, "extensions": []}"#;
        assert!(take(list, "").is_err());
        assert_eq!(current().number, before);
    }

    #[test]
    fn a_new_version_takes_old_files_away() {
        let dir = tempfile::tempdir().unwrap();
        let first = format!("{ONE}1");
        let old = store(&[(MANIFEST, &first), ("main.js", "1"), ("words.js", "")]);
        old.offers[0].install(dir.path(), &[]).unwrap();
        let one = dir.path().join("one");
        std::fs::write(one.join("storage.json"), "{}").unwrap();
        std::fs::write(one.join("mine.txt"), "").unwrap();
        assert!(one.join("words.js").is_file());

        let second = format!("{ONE}2");
        let new = store(&[(MANIFEST, &second), ("main.js", "2")]);
        new.offers[0]
            .install(dir.path(), &installed(dir.path()))
            .unwrap();
        assert_eq!(installed(dir.path())[0].version, 2);
        assert_eq!(std::fs::read_to_string(one.join("main.js")).unwrap(), "2");
        assert!(!one.join("words.js").exists());

        remove("one", dir.path()).unwrap();
        let mut left: Vec<_> = std::fs::read_dir(&one)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left, ["mine.txt", "storage.json"]);
    }

    #[test]
    fn says_whose_sites_it_goes_to() {
        assert_eq!(owner("api.open-meteo.com"), "open-meteo.com");
        assert_eq!(owner("crates.io"), "crates.io");
        assert_eq!(owner("api.example.co.uk"), "api.example.co.uk");
        let store = current();
        let reach = |id| store.offer(id).unwrap().reach();
        assert_eq!(reach("wikipedia"), "Goes only to wikipedia.org");
        assert_eq!(reach("weather"), "Goes only to open-meteo.com");
        assert_eq!(reach("notes"), "Never goes online");
    }

    #[test]
    fn says_who_made_it() {
        let subtitle = |offer: &Offer| row(offer, None).subtitle.unwrap();
        let store = current();
        assert_eq!(
            subtitle(store.offer("weather").unwrap()),
            "Now and the next days in any city · Official · Goes only to open-meteo.com"
        );
        let manifest = format!("{ONE}1\nauthor = \"Sara\"");
        let theirs = self::store(&[(MANIFEST, &manifest), ("main.js", "")]);
        assert_eq!(subtitle(&theirs.offers[0]), "By Sara · Never goes online");
    }

    #[test]
    fn installs_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("extensions");
        assert_eq!(search("store weather", &[]).unwrap()[0].kind, "Get");
        install("weather", &dir, &[]).unwrap();
        let plugins = installed(&dir);
        assert_eq!(plugins[0].name, "Weather");
        assert!(plugins[0].from_store);
        let row = &search("STORE weath", &plugins).unwrap()[0];
        assert_eq!(
            (row.kind, &row.action),
            ("Installed", &Action::SetQuery("weather ".into()))
        );

        // What it saved is there when it comes back.
        let saved = dir.join("weather/storage.json");
        std::fs::write(&saved, "{}").unwrap();
        remove("weather", &dir).unwrap();
        assert!(installed(&dir).is_empty() && saved.is_file());
        assert_eq!(std::fs::read_dir(dir.join("weather")).unwrap().count(), 1);
        install("weather", &dir, &[]).unwrap();
        assert!(saved.is_file());

        std::fs::remove_file(&saved).unwrap();
        remove("weather", &dir).unwrap();
        assert!(!dir.join("weather").exists());
        assert!(remove("weather", &dir).is_err());
        assert!(install("nothing", &dir, &[]).is_err());
        assert!(install("../weather", &dir, &[]).is_err());
    }

    #[test]
    fn finds_one_by_its_id() {
        for offer in current().offers() {
            let id = &offer.plugin.id;
            let rows = search(&format!("store {id}"), &[]).unwrap();
            assert_eq!(rows[0].id, format!("store:{id}"));
        }
    }

    #[test]
    fn leaves_your_own_alone() {
        let dir = tempfile::tempdir().unwrap();
        let own = dir.path().join("weather");
        std::fs::create_dir(&own).unwrap();
        let manifest = "name = \"Mine\"\nkeyword = \"note\"\nmain = \"main.js\"";
        std::fs::write(own.join("extension.toml"), manifest).unwrap();
        let plugins = installed(dir.path());
        assert!(install("weather", dir.path(), &plugins).is_err());
        assert!(remove("weather", dir.path()).is_err());
        assert!(updates(&plugins).is_empty());
        let kept = std::fs::read_to_string(own.join("extension.toml")).unwrap();
        assert_eq!(kept, manifest);
        // And the keyword it uses.
        let err = install("notes", dir.path(), &plugins).unwrap_err();
        assert!(err.to_string().contains("Mine already uses"), "{err}");
        assert!(!dir.path().join("notes").exists());
    }

    #[test]
    fn brings_new_versions_that_reach_no_further() {
        let dir = tempfile::tempdir().unwrap();
        install("weather", dir.path(), &[]).unwrap();
        assert!(updates(&installed(dir.path())).is_empty());

        let mut plugins = installed(dir.path());
        plugins[0].version = 0;
        assert_eq!(updates(&plugins), ["weather"]);
        assert_eq!(search("store ", &plugins).unwrap()[0].kind, "Update");

        // One that goes to a site the user hasn't seen waits for them.
        let Program::Script(script) = &mut plugins[0].run else {
            panic!("a script")
        };
        script.sites.pop();
        assert!(updates(&plugins).is_empty());
        let row = search("store ", &plugins).unwrap().remove(0);
        assert_eq!(row.kind, "Update");
        assert!(row.subtitle.unwrap().contains("open-meteo.com"));
    }

    #[test]
    fn is_offered_when_it_fits() {
        let title = |query: &str| hint(query, &[]).map(|item| item.title);
        // Of more than one word.
        let prayer = title("مواعيد الصلاة");
        assert_eq!(prayer.as_deref(), Some("Get Prayer Times"));
        assert_eq!(title("weather").as_deref(), Some("Get Weather"));
        assert_eq!(title("weather amman").as_deref(), Some("Get Weather"));
        assert_eq!(title("طقس عمان").as_deref(), Some("Get Weather"));
        for other in ["", " ", "weath", "the weather"] {
            assert_eq!(title(other), None, "{other}");
        }
        let dir = tempfile::tempdir().unwrap();
        install("weather", dir.path(), &[]).unwrap();
        assert!(hint("weather", &installed(dir.path())).is_none());
    }
}
