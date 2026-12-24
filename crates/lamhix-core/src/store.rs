//! The store: extensions you add without leaving Lamhix. `store ` lists them; Enter
//! installs one, and it works at once.
//!
//! They come with Lamhix (the `extensions` folder of the repository), so each is exactly
//! the one that was looked at, and the list is there without a connection. All of them are
//! JavaScript that Lamhix keeps away from the computer (`lamhix-js`).

use std::path::Path;
use std::sync::LazyLock;

use crate::items::{Action, Glyph, Item};
use crate::plugins::{self, Plugin, Program};

/// Typing this first lists the store.
pub const PREFIX: &str = "store ";

/// In the folder of an extension from the store: the names of the files it brought. A
/// folder without it is the user's own, and the store keeps away from it.
const BROUGHT: &str = ".from-store";

macro_rules! offers {
    ($($id:literal),* $(,)?) => {
        &[$(($id, [
            ("main.js", include_str!(concat!("../../../extensions/", $id, "/main.js"))),
            // Last: with it the extension is there, so the rest must be by then.
            ("extension.toml", include_str!(concat!("../../../extensions/", $id, "/extension.toml"))),
        ])),*]
    };
}

type Files = [(&'static str, &'static str); 2];

const FILES: &[(&str, Files)] = offers!["crates", "notes", "weather", "wikipedia"];

/// An extension the store has.
pub struct Offer {
    pub plugin: Plugin,
    files: &'static Files,
}

pub fn offers() -> &'static [Offer] {
    static OFFERS: LazyLock<Vec<Offer>> = LazyLock::new(|| {
        let mut offers: Vec<Offer> = FILES
            .iter()
            .filter_map(|(id, files)| {
                let manifest = files.iter().find(|(name, _)| *name == "extension.toml")?.1;
                let plugin = plugins::parse(Path::new(id), manifest)
                    .inspect_err(|err| log::error!("store: {id}: {err:#}"))
                    .ok()?;
                Some(Offer { plugin, files })
            })
            .collect();
        offers.sort_by_key(|offer| offer.plugin.name.to_lowercase());
        offers
    });
    &OFFERS
}

fn offer(id: &str) -> Option<&'static Offer> {
    offers().iter().find(|offer| offer.plugin.id == id)
}

/// Whether this installed extension came from the store.
pub fn brought(dir: &Path) -> bool {
    dir.join(BROUGHT).is_file()
}

impl Offer {
    /// The installed one, from the store or the user's own with the same folder name.
    fn installed<'a>(&self, plugins: &'a [Plugin]) -> Option<&'a Plugin> {
        plugins.iter().find(|p| p.id == self.plugin.id)
    }

    fn is_newer(&self, than: &Plugin) -> bool {
        than.from_store && self.plugin.version > than.version
    }

    fn sites(&self) -> &[String] {
        sites(&self.plugin)
    }

    /// What it can reach, for whoever is about to install it.
    fn reach(&self) -> String {
        let mut owners: Vec<&str> = self.sites().iter().map(|site| owner(site)).collect();
        owners.dedup();
        match owners.as_slice() {
            [] => "Never goes online".into(),
            owners => format!("Goes online only to {}", owners.join(", ")),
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
    let offer = offer(id).ok_or_else(|| anyhow::anyhow!("the store has no {id}"))?;
    let name = &offer.plugin.name;
    let dir = extensions.join(id);
    if dir.join("extension.toml").exists() && !brought(&dir) {
        anyhow::bail!("you already have an extension of your own in the folder {id}");
    }
    if let Some(other) = installed
        .iter()
        .find(|p| p.id != id && p.keyword == offer.plugin.keyword)
    {
        anyhow::bail!(
            "{} already uses the keyword \"{}\" that {name} needs",
            other.name,
            other.keyword
        );
    }
    std::fs::create_dir_all(&dir)?;
    let names: Vec<&str> = offer.files.iter().map(|(name, _)| *name).collect();
    crate::replace_file(&dir.join(BROUGHT), names.join("\n").as_bytes())?;
    for (name, text) in offer.files {
        crate::replace_file(&dir.join(name), text.as_bytes())?;
    }
    Ok(())
}

/// Take an extension from the store away again. What it saved stays, for the case that it
/// comes back, and so does everything else that the store didn't put there.
pub fn remove(id: &str, extensions: &Path) -> anyhow::Result<()> {
    let dir = extensions.join(id);
    let names = std::fs::read_to_string(dir.join(BROUGHT))
        .map_err(|_| anyhow::anyhow!("{id} didn't come from the store"))?;
    // The manifest first: without it nothing is left half there.
    let known = |name: &&str| FILES[0].1.iter().any(|(ours, _)| ours == name);
    let mut names: Vec<&str> = names.lines().filter(known).collect();
    names.sort_by_key(|name| *name != "extension.toml");
    for name in names.into_iter().chain([BROUGHT]) {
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
pub fn updates(installed: &[Plugin]) -> Vec<&'static str> {
    offers()
        .iter()
        .filter(|offer| {
            offer.installed(installed).is_some_and(|old| {
                offer.is_newer(old) && offer.sites().iter().all(|s| sites(old).contains(s))
            })
        })
        .map(|offer| offer.plugin.id.as_str())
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
    let mut rows: Vec<Item> = offers()
        .iter()
        .filter(|offer| {
            let plugin = &offer.plugin;
            let all = [&plugin.name, &plugin.keyword]
                .into_iter()
                .chain(&plugin.also)
                .chain(&plugin.description);
            words.is_empty() || all.into_iter().any(|t| plugins::word(t).contains(&words))
        })
        .map(|offer| row(offer, offer.installed(installed)))
        .collect();
    // What there is to do goes first.
    rows.sort_by_key(|row| match row.kind {
        "Update" => 0,
        "Get" => 1,
        _ => 2,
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
    let about = plugin.description.clone().unwrap_or_default();
    let open = Action::SetQuery(format!("{} ", plugin.keyword));
    let get = Action::InstallExtension(plugin.id.clone());
    let (kind, action, subtitle) = match old {
        None => ("Get", get, format!("{about}. {}", offer.reach())),
        Some(old) if offer.is_newer(old) => ("Update", get, format!("{about}. {}", offer.reach())),
        Some(old) if old.from_store => (
            "Installed",
            open,
            format!("{about}. Type {} and a space", plugin.keyword),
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
    let offer = offers().iter().find(|offer| {
        let plugin = &offer.plugin;
        offer.installed(installed).is_none()
            && (plugin.answers_to(first) || plugins::word(&plugin.name) == typed)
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

    #[test]
    fn everything_in_it_can_be_trusted_and_found() {
        assert_eq!(offers().len(), FILES.len());
        let mut words = std::collections::HashSet::new();
        for Offer { plugin, .. } in offers() {
            let id = &plugin.id;
            assert!(matches!(plugin.run, Program::Script(_)), "{id}");
            assert!(plugin.version > 0 && plugin.icon.is_some(), "{id}");
            let about = plugin.description.as_deref().unwrap();
            assert!(!about.ends_with('.') && about.len() < 70, "{id}: {about}");
            for word in std::iter::once(&plugin.keyword).chain(&plugin.also) {
                assert!(words.insert(plugins::word(word)), "{id}: {word} twice");
            }
        }
    }

    #[test]
    fn says_whose_sites_it_goes_to() {
        assert_eq!(owner("api.open-meteo.com"), "open-meteo.com");
        assert_eq!(owner("crates.io"), "crates.io");
        assert_eq!(owner("api.example.co.uk"), "api.example.co.uk");
        let reach = |id| offer(id).unwrap().reach();
        assert_eq!(reach("wikipedia"), "Goes online only to wikipedia.org");
        assert_eq!(reach("weather"), "Goes online only to open-meteo.com");
        assert_eq!(reach("notes"), "Never goes online");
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
