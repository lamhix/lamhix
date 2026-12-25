//! Copied files, offered to the other devices: which ones they may ask for, what is in
//! their folders, and where the other side puts them.
//!
//! A device can only ask for what was offered, by a number that can't be guessed. The
//! names it sends are never trusted as paths.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{Context as _, Result, ensure};
use serde::{Deserialize, Serialize};

/// Copies of files that can still be asked for.
const OFFERS: usize = 100;
/// Files and folders in one copy.
pub const MAX_ENTRIES: usize = 50_000;
const MAX_DEPTH: usize = 64;

/// The files of one copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub token: u64,
    pub paths: Vec<PathBuf>,
}

/// What was offered, newest first; kept in a file, as it may be asked for days later.
pub struct Offers {
    file: PathBuf,
    offers: Vec<Offer>,
}

impl Offers {
    pub fn load(file: PathBuf) -> Self {
        let offers = std::fs::read(&file)
            .ok()
            .and_then(|json| serde_json::from_slice(&json).ok())
            .unwrap_or_default();
        Self { file, offers }
    }

    pub fn get(&self, token: u64) -> Option<&Offer> {
        self.offers.iter().find(|offer| offer.token == token)
    }

    /// Offer these; the same ones again keep their number.
    pub fn add(&mut self, paths: Vec<PathBuf>) -> Result<u64> {
        let token = match self.offers.iter().position(|offer| offer.paths == paths) {
            Some(ix) => self.offers.remove(ix).token,
            None => random()?,
        };
        self.offers.insert(0, Offer { token, paths });
        self.offers.truncate(OFFERS);
        let json = serde_json::to_vec(&self.offers)?;
        std::fs::write(&self.file, json).context("could not remember the copied files")?;
        Ok(token)
    }

    pub fn clear(&mut self) {
        self.offers.clear();
        let _ = std::fs::remove_file(&self.file);
    }
}

pub fn random() -> Result<u64> {
    let mut bytes = [0; 8];
    getrandom::fill(&mut bytes).map_err(|err| std::io::Error::other(err.to_string()))?;
    Ok(u64::from_le_bytes(bytes))
}

/// A file or folder of a copy, as the other side is told of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// From the copied file or folder on, with `/`.
    pub path: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dir: bool,
    #[serde(default)]
    pub size: u64,
    /// Seconds since 1970.
    #[serde(default)]
    pub modified: u64,
    /// A program, where files say so.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub runs: bool,
}

/// Everything in the copied files and folders, each folder before what is in it. Links to
/// elsewhere are left out.
pub fn walk(paths: &[PathBuf]) -> Result<Vec<(PathBuf, Entry)>> {
    let mut all = Vec::new();
    for path in paths {
        let name = path.file_name().context("a disk can't be sent")?;
        // The copied one itself may be a link to a file; what is meant is the file.
        let about = std::fs::metadata(path)
            .with_context(|| format!("{} is no longer there", name.to_string_lossy()))?;
        add(
            path,
            name.to_string_lossy().into_owned(),
            &about,
            0,
            &mut all,
        )?;
    }
    Ok(all)
}

fn add(
    path: &Path,
    name: String,
    about: &std::fs::Metadata,
    depth: usize,
    all: &mut Vec<(PathBuf, Entry)>,
) -> Result<()> {
    ensure!(all.len() < MAX_ENTRIES, "there are too many files in it");
    ensure!(depth < MAX_DEPTH, "its folders are too deep");
    let modified = about.modified().ok();
    #[cfg(unix)]
    let runs = {
        use std::os::unix::fs::PermissionsExt as _;
        about.is_file() && about.permissions().mode() & 0o100 != 0
    };
    #[cfg(not(unix))]
    let runs = false;
    all.push((
        path.to_path_buf(),
        Entry {
            path: name.clone(),
            dir: about.is_dir(),
            size: if about.is_file() { about.len() } else { 0 },
            modified: modified
                .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |since| since.as_secs()),
            runs,
        },
    ));
    if !about.is_dir() {
        return Ok(());
    }
    let read = || -> std::io::Result<Vec<_>> {
        let mut inside = std::fs::read_dir(path)?.collect::<Result<Vec<_>, _>>()?;
        inside.sort_by_key(std::fs::DirEntry::file_name);
        Ok(inside)
    };
    for file in read().with_context(|| format!("the folder {name} can't be read"))? {
        // Of the link itself, where it is one.
        let about = file.metadata()?;
        if !about.is_file() && !about.is_dir() {
            continue;
        }
        let name = format!("{name}/{}", file.file_name().to_string_lossy());
        add(&file.path(), name, &about, depth + 1, all)?;
    }
    Ok(())
}

/// Gives each file of a copy its place here.
#[derive(Default)]
pub struct Places(HashSet<String>);

impl Places {
    /// Where to put `path`, below the folder for this copy. `None` for a path no Lamhix
    /// sends, such as one that leads out of it.
    pub fn of(&mut self, path: &str, dir: bool) -> Option<PathBuf> {
        let mut parts = Vec::new();
        for part in path.split('/') {
            if matches!(part, "" | "." | "..") || part.contains('\0') {
                return None;
            }
            parts.push(allowed(part));
        }
        if parts.len() > MAX_DEPTH + 1 {
            return None;
        }
        let last = parts.pop()?;
        let folder = parts.join("/");
        // Two names that are one here ("A" and "a", or after changing a character).
        let mut name = last.clone();
        let mut n = 1;
        while !self.0.insert(format!("{folder}/{name}").to_lowercase()) {
            if dir {
                break;
            }
            n += 1;
            name = match last.rsplit_once('.') {
                Some((stem, ending)) if !stem.is_empty() => format!("{stem} ({n}).{ending}"),
                _ => format!("{last} ({n})"),
            };
        }
        let mut place: PathBuf = parts.iter().collect();
        place.push(name);
        Some(place)
    }
}

/// The files and folders of a copy that was put into `dir` before, if all in it is still as
/// `entries` say: a file changed on either side, added or deleted, and it is `None`.
pub fn still(entries: &[Entry], dir: &Path) -> Option<Vec<PathBuf>> {
    let mut places = Places::default();
    let mut copied = Vec::new();
    let mut wanted = HashMap::new();
    for entry in entries {
        let place = dir.join(places.of(&entry.path, entry.dir)?);
        if !entry.path.contains('/') {
            copied.push(place.clone());
        }
        wanted.insert(place, entry);
    }
    let here = walk(&copied).ok()?;
    let same = here.len() == wanted.len()
        && here.iter().all(|(place, is)| {
            wanted.get(place).is_some_and(|was| {
                // When a folder changed says nothing: its time isn't kept.
                is.dir == was.dir
                    && (is.dir || (is.size == was.size && is.modified == was.modified))
            })
        });
    same.then_some(copied)
}

/// A file name this system takes. Windows has characters and names it doesn't; elsewhere
/// only what separates folders matters.
fn allowed(name: &str) -> String {
    if !cfg!(windows) {
        return name.into();
    }
    windows_name(name)
}

fn windows_name(name: &str) -> String {
    let mut name: String = name
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    // It drops these from the end, so "a." would be "a".
    let kept = name.trim_end_matches(['.', ' ']).len();
    let dropped = name.len() - kept;
    name.truncate(kept);
    name.extend(std::iter::repeat_n('_', dropped));
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || stem.get(..3).is_some_and(|start| {
            start.eq_ignore_ascii_case("COM") || start.eq_ignore_ascii_case("LPT")
        }) && stem.chars().count() == 4;
    if device { format!("_{name}") } else { name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_never_leads_out() {
        let mut places = Places::default();
        for path in [
            "../a",
            "a/../../b",
            "/etc/passwd",
            "",
            "a//b",
            ".",
            "a/.",
            "a\0",
        ] {
            assert_eq!(places.of(path, false), None, "{path}");
        }
        #[cfg(windows)]
        for path in ["C:\\Windows\\a", "..\\a", "C:a", "\\\\server\\a"] {
            let place = places.of(path, false).unwrap();
            assert_eq!(place.components().count(), 1, "{place:?}");
            assert!(place.is_relative() && !place.has_root());
        }
        assert_eq!(
            places.of("a/b.txt", false),
            Some(["a", "b.txt"].iter().collect())
        );
    }

    #[test]
    fn names_that_are_one_here_stay_two_files() {
        let mut places = Places::default();
        let mut of = |path, dir| places.of(path, dir).unwrap().to_string_lossy().into_owned();
        assert_eq!(of("A.txt", false), "A.txt");
        assert_eq!(of("a.txt", false), "a (2).txt");
        assert_eq!(of("a.TXT", false), "a (3).TXT");
        assert_eq!(of(".env", false), ".env");
        assert_eq!(of(".ENV", false), ".ENV (2)");
        // Folders become one.
        assert_eq!(of("d", true), "d");
        assert_eq!(of("D", true), "D");
    }

    #[test]
    fn names_windows_does_not_take() {
        for (name, here) in [
            ("10:30?.png", "10_30_.png"),
            ("end. .", "end___"),
            ("nul", "_nul"),
            ("Com1.txt", "_Com1.txt"),
            ("common.txt", "common.txt"),
            ("تقرير.pdf", "تقرير.pdf"),
            ("...", "___"),
        ] {
            assert_eq!(windows_name(name), here);
        }
    }

    #[test]
    fn a_folder_is_listed_with_what_is_in_it() {
        let dir = tempfile::tempdir().unwrap();
        let docs = dir.path().join("docs");
        std::fs::create_dir_all(docs.join("empty")).unwrap();
        std::fs::write(docs.join("a.txt"), "hello").unwrap();
        let all = walk(std::slice::from_ref(&docs)).unwrap();
        let names: Vec<_> = all
            .iter()
            .map(|(_, e)| (e.path.as_str(), e.dir, e.size))
            .collect();
        assert_eq!(
            names,
            [
                ("docs", true, 0),
                ("docs/a.txt", false, 5),
                ("docs/empty", true, 0)
            ]
        );
        assert!(walk(&[dir.path().join("gone")]).is_err());
    }

    #[test]
    fn the_same_files_keep_their_number() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("offers.json");
        let mut offers = Offers::load(file.clone());
        let one = offers.add(vec!["one".into()]).unwrap();
        let two = offers.add(vec!["two".into()]).unwrap();
        assert_ne!(one, two);
        assert_eq!(offers.add(vec!["one".into()]).unwrap(), one);
        // Also after a restart.
        let mut offers = Offers::load(file.clone());
        assert_eq!(offers.get(two).unwrap().paths, [PathBuf::from("two")]);
        assert_eq!(offers.get(1), None);
        offers.clear();
        assert!(!file.exists());
    }
}
