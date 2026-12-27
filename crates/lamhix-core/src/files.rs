//! File search: `f ` and part of a name, or `fo ` for folders only. The app builds a
//! [`FileIndex`] of the home folder and one of the rest of the computer in the background;
//! searching them is in memory.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first searches files.
pub const PREFIX: &str = "f ";
/// Typing this first searches folders only.
pub const FOLDERS_PREFIX: &str = "fo ";
const MAX_ENTRIES: usize = 250_000;
const MAX_DEPTH: usize = 10;
const SHOWN: usize = 60;

/// Folders never worth indexing: dependencies, build output, app data, caches.
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "AppData",
    "Library",
    "__pycache__",
    "venv",
    "site-packages",
    "Application Data",
    "Local Settings",
    "$RECYCLE.BIN",
    "System Volume Information",
    "go",
    "snap",
];

/// One file or folder. Only its name is kept; the path is rebuilt from the parents, so
/// the home folder's path is not stored 45,000 times.
#[derive(Clone, Copy)]
struct Entry {
    /// Byte range of the name in [`FileIndex::names`].
    name_start: u32,
    name_len: u16,
    /// Folders below the root, 0 for the root's own children.
    depth: u8,
    dir: bool,
    /// The folder it is in: an entry, or [`ROOT`] minus the root's number.
    parent: u32,
}

const ROOT: u32 = u32::MAX;

/// Where an index starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub root: PathBuf,
    /// The disk the system is on: only its folders, not the thousands of files programs
    /// install, and nothing inside the system's own folders ([`is_closed`]).
    pub system: bool,
}

impl Place {
    /// The home folder.
    pub fn home() -> Vec<Self> {
        dirs::home_dir()
            .into_iter()
            .map(|root| Self {
                root,
                system: false,
            })
            .collect()
    }

    /// Everything else: the folders beside the home folder, and other disks.
    #[cfg(target_os = "windows")]
    pub fn elsewhere() -> Vec<Self> {
        let system = dirs::home_dir().and_then(|home| home.components().next().map(drive_letter));
        crate::win::fixed_drives()
            .into_iter()
            .map(|root| Self {
                system: root.components().next().map(drive_letter) == system,
                root,
            })
            .collect()
    }

    /// Everything else: the folders beside the home folder.
    #[cfg(not(target_os = "windows"))]
    pub fn elsewhere() -> Vec<Self> {
        vec![Self {
            root: "/".into(),
            system: true,
        }]
    }
}

#[cfg(target_os = "windows")]
fn drive_letter(drive: std::path::Component) -> String {
    drive.as_os_str().to_string_lossy().to_uppercase()
}

/// Whether the folder `name`, right under the system disk's root, is listed but not
/// looked into.
fn is_closed(name: &str) -> bool {
    if cfg!(target_os = "windows") {
        let closed = ["Windows", "Windows.old", "Recovery", "PerfLogs"];
        closed.iter().any(|c| name.eq_ignore_ascii_case(c))
    } else if cfg!(target_os = "macos") {
        // Not Volumes: macOS asks the user before an app may read another disk.
        !["Applications", "Users", "opt"].contains(&name)
    } else {
        !["etc", "home", "media", "mnt", "opt", "srv"].contains(&name)
    }
}

#[derive(Default)]
pub struct FileIndex {
    roots: Vec<String>,
    names: String,
    entries: Vec<Entry>,
}

impl FileIndex {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn name(&self, i: usize) -> &str {
        let e = &self.entries[i];
        &self.names[e.name_start as usize..e.name_start as usize + e.name_len as usize]
    }

    pub fn is_dir(&self, i: usize) -> bool {
        self.entries[i].dir
    }

    /// Every name, in index order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        (0..self.len()).map(|i| self.name(i))
    }

    /// The full path of entry `i`.
    pub fn path(&self, i: usize) -> String {
        let mut parts = vec![self.name(i)];
        let mut parent = self.entries[i].parent;
        while parent < ROOT - self.roots.len() as u32 {
            parts.push(self.name(parent as usize));
            parent = self.entries[parent as usize].parent;
        }
        let mut path = PathBuf::from(&self.roots[(ROOT - parent) as usize]);
        path.extend(parts.iter().rev());
        path.to_string_lossy().into_owned()
    }

    /// Walk `places` (no hidden files, no links, skipping [`SKIP`]). Folders in `known` are
    /// listed but not looked into: another index has them. What is nearest to the top comes
    /// first, so the limit leaves out what lies deepest, not whole folders.
    pub fn build(places: &[Place], known: &[Place]) -> Self {
        Self::build_up_to(MAX_ENTRIES, places, known)
    }

    fn build_up_to(most: usize, places: &[Place], known: &[Place]) -> Self {
        let started = Instant::now();
        let mut index = Self {
            roots: places
                .iter()
                .map(|place| place.root.to_string_lossy().into_owned())
                .collect(),
            ..Self::default()
        };
        // The system disk is walked first: it is never what the limit leaves out.
        let mut places: Vec<(PathBuf, u8, u32, bool)> = places
            .iter()
            .enumerate()
            .map(|(i, place)| (place.root.clone(), 0, ROOT - i as u32, place.system))
            .collect();
        places.sort_by_key(|(_, _, _, system)| !*system);
        let mut places = places.into_iter();
        let mut next: VecDeque<(PathBuf, u8, u32, bool)> = VecDeque::new();
        'walk: while let Some((dir, depth, parent, system)) =
            next.pop_front().or_else(|| places.next())
        {
            let Ok(read) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in read.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_symlink() || (system && !kind.is_dir()) {
                    continue;
                }
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                if name.starts_with('.') || name.starts_with('$') || SKIP.contains(&name) {
                    continue;
                }
                if name.len() > u16::MAX as usize
                    || index.names.len() + name.len() > u32::MAX as usize
                {
                    continue;
                }
                let id = index.entries.len() as u32;
                index.entries.push(Entry {
                    name_start: index.names.len() as u32,
                    name_len: name.len() as u16,
                    depth,
                    dir: kind.is_dir(),
                    parent,
                });
                index.names.push_str(name);
                if index.entries.len() >= most {
                    log::warn!("file index full at {most} entries");
                    break 'walk;
                }
                // A Mac app is a folder too, but nobody looks for what is inside.
                let open = kind.is_dir()
                    && (depth as usize) < MAX_DEPTH
                    && !name.ends_with(".app")
                    && !(system && depth == 0 && is_closed(name));
                if open {
                    let path = entry.path();
                    if !known.iter().any(|place| place.root == path) {
                        next.push_back((path, depth + 1, id, system));
                    }
                }
            }
        }
        index.names.shrink_to_fit();
        index.entries.shrink_to_fit();
        log::info!(
            "indexed {} files and folders in {:?}",
            index.len(),
            started.elapsed()
        );
        index
    }
}

/// What follows [`FOLDERS_PREFIX`], or a language's word for it ("مجلد ").
pub fn folders_query(query: &str) -> Option<&str> {
    let words = &crate::lang::get().words.folder;
    crate::lang::after_word(query, &[FOLDERS_PREFIX.trim()], words)
}

/// Rows for a query that starts with [`PREFIX`] or [`FOLDERS_PREFIX`]; `None` for other
/// queries. `indexes` are the home folder's first, then the others once they are ready.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    indexes: &[Arc<FileIndex>],
) -> Option<Vec<Item>> {
    let (rest, folders) = match folders_query(query) {
        Some(rest) => (rest.trim(), true),
        None => (query.trim_start().strip_prefix(PREFIX)?.trim(), false),
    };
    if indexes.is_empty() {
        return Some(vec![
            Item::new(
                "files:indexing",
                "Indexing your files…",
                Action::SetQuery(query.into()),
            )
            .kind("Files")
            .glyph(Glyph::Text("⌛".into())),
        ]);
    }
    let entries = |index: &FileIndex| -> Vec<usize> {
        (0..index.len())
            .filter(|i| !folders || index.is_dir(*i))
            .collect()
    };
    if rest.is_empty() {
        let count: usize = indexes.iter().map(|index| entries(index).len()).sum();
        let what = if folders { "folder" } else { "file" };
        return Some(vec![
            Item::new(
                "files:hint",
                format!("Type part of a {what} name ({count} indexed)"),
                Action::SetQuery(query.into()),
            )
            .kind("Files")
            .glyph(Glyph::Text("🔍".into())),
        ]);
    }
    let mut scored: Vec<(usize, usize, u32)> = Vec::new();
    for (n, index) in indexes.iter().enumerate() {
        let names = entries(index).into_iter().map(|i| (i, index.name(i)));
        let found = searcher.score_batch(rest, names);
        scored.extend(found.into_iter().map(|(i, score)| (n, i, score)));
    }
    // Best match first; then shorter names, then your own folder, then shallower paths.
    scored.sort_by_key(|&(n, i, score)| {
        let entry = &indexes[n].entries[i];
        (std::cmp::Reverse(score), entry.name_len, n, entry.depth)
    });
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    Some(
        scored
            .into_iter()
            .take(SHOWN)
            .map(|(n, i, _)| item(&indexes[n], i, home.as_deref()))
            .collect(),
    )
}

fn item(index: &FileIndex, i: usize, home: Option<&str>) -> Item {
    row(&index.path(i), index.name(i), index.is_dir(i), home)
}

/// The row of one file or folder, by its path.
pub fn entry(path: &str) -> Item {
    let name = Path::new(path)
        .file_name()
        .map_or(path.into(), |name| name.to_string_lossy());
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    row(path, &name, Path::new(path).is_dir(), home.as_deref())
}

fn row(path: &str, name: &str, dir: bool, home: Option<&str>) -> Item {
    let parent = Path::new(path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = match home {
        Some(home) if parent.starts_with(home) => format!("~{}", &parent[home.len()..]),
        _ => parent,
    };
    Item::new(format!("file:{path}"), name, Action::Open(path.to_string()))
        .subtitle(parent)
        .kind(if dir { "Folder" } else { "File" })
        .glyph(Glyph::Text(icon(name, dir).into()))
        .highlighted()
}

/// The symbol for the file or folder at `path`.
pub fn icon_of(path: &str) -> &'static str {
    icon(path, Path::new(path).is_dir())
}

pub(crate) fn icon(name: &str, dir: bool) -> &'static str {
    if dir {
        return "📁";
    }
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "heic" | "bmp" => "🖼",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" => "🎵",
        "mp4" | "mkv" | "mov" | "avi" | "webm" => "🎬",
        "zip" | "rar" | "7z" | "tar" | "gz" | "xz" => "📦",
        "pdf" => "📕",
        "doc" | "docx" | "odt" | "rtf" => "📝",
        "xls" | "xlsx" | "csv" | "ods" => "📊",
        "ppt" | "pptx" | "key" => "📽",
        "rs" | "c" | "h" | "cpp" | "py" | "js" | "ts" | "go" | "java" | "toml" | "json" | "yml"
        | "yaml" | "sh" | "html" | "css" => "⌨",
        "exe" | "msi" | "dmg" | "deb" | "rpm" | "appimage" => "⚙",
        _ => "📄",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_and_finds_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("projects/lamhix/src")).unwrap();
        std::fs::create_dir_all(root.join("projects/web/node_modules/left-pad")).unwrap();
        std::fs::create_dir_all(root.join(".secret")).unwrap();
        std::fs::write(root.join("projects/lamhix/src/launcher.rs"), "").unwrap();
        std::fs::write(root.join("projects/web/node_modules/left-pad/index.js"), "").unwrap();
        std::fs::write(root.join(".secret/launcher.rs"), "").unwrap();
        std::fs::write(root.join("Invoice March.pdf"), "").unwrap();

        let home = Place {
            root: root.to_path_buf(),
            system: false,
        };
        let indexes = [Arc::new(FileIndex::build(&[home], &[]))];
        let index = &indexes[0];
        let names: Vec<&str> = index.names().collect();
        assert!(names.contains(&"launcher.rs"));
        assert!(!names.contains(&"index.js"), "node_modules skipped");
        assert_eq!(
            names.iter().filter(|n| **n == "launcher.rs").count(),
            1,
            "hidden folders skipped"
        );

        let found = search(&mut Searcher::default(), "f invoice", &indexes).unwrap();
        assert_eq!(found[0].title, "Invoice March.pdf");
        assert_eq!(found[0].kind, "File");
        let found = search(&mut Searcher::default(), "f lamhix", &indexes).unwrap();
        assert_eq!(found[0].kind, "Folder");
        // The path is rebuilt from the parents.
        let found = search(&mut Searcher::default(), "f launcher.rs", &indexes).unwrap();
        let expected = root
            .join("projects")
            .join("lamhix")
            .join("src")
            .join("launcher.rs");
        assert_eq!(
            found[0].action,
            Action::Open(expected.to_string_lossy().into_owned())
        );
        assert!(search(&mut Searcher::default(), "invoice", &indexes).is_none());
        assert_eq!(
            search(&mut Searcher::default(), "f x", &[]).unwrap()[0].id,
            "files:indexing"
        );
    }

    #[test]
    fn a_full_index_leaves_out_the_deepest() {
        let dir = tempfile::tempdir().unwrap();
        for folder in ["a", "b", "c"] {
            let deep = dir.path().join(folder).join("deep");
            std::fs::create_dir_all(&deep).unwrap();
            std::fs::write(dir.path().join(folder).join(format!("{folder}.txt")), "").unwrap();
            for file in 0..5 {
                std::fs::write(deep.join(format!("{file}.o")), "").unwrap();
            }
        }
        let place = Place {
            root: dir.path().to_path_buf(),
            system: false,
        };
        let index = FileIndex::build_up_to(9, &[place], &[]);
        let mut names: Vec<&str> = index.names().collect();
        names.sort();
        let near = [
            "a", "a.txt", "b", "b.txt", "c", "c.txt", "deep", "deep", "deep",
        ];
        assert_eq!(names, near);
    }

    #[test]
    fn finds_folders_outside_the_home_folder() {
        let dir = tempfile::tempdir().unwrap();
        // "home" and "opt" stand in for folders on the system disk.
        let known = [Place {
            root: dir.path().join("home").join("sam"),
            system: false,
        }];
        std::fs::create_dir_all(known[0].root.join("Work").join("photos")).unwrap();
        std::fs::write(known[0].root.join("photos.txt"), "").unwrap();
        std::fs::create_dir_all(dir.path().join("opt").join("photos")).unwrap();
        std::fs::write(dir.path().join("opt").join("photos.txt"), "").unwrap();
        let system = Place {
            root: dir.path().to_path_buf(),
            system: true,
        };
        let indexes = [
            Arc::new(FileIndex::build(&known, &[])),
            Arc::new(FileIndex::build(&[system], &known)),
        ];
        let find = |query: &str| -> Vec<String> {
            search(&mut Searcher::default(), query, &indexes)
                .unwrap()
                .into_iter()
                .map(|item| item.id)
                .collect()
        };
        // Only folders, your own first.
        let found = find("fo photos");
        assert_eq!(found.len(), 2, "{found:?}");
        assert!(found[0].contains("Work") && found[1].contains("opt"));
        assert_eq!(find("مجلد photos"), found);
        // With files: those of the home folder only.
        assert_eq!(find("f photos").len(), 3);
    }
}
