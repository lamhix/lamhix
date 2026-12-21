//! File search: `f ` and part of a name. The app builds a [`FileIndex`] of the home
//! folder in the background; searching it is in memory.

use std::path::{Path, PathBuf};
use std::time::Instant;

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first searches files.
pub const PREFIX: &str = "f ";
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

    /// Walk `roots` (depth-first, no hidden files, no links, skipping [`SKIP`]).
    pub fn build(roots: &[PathBuf]) -> Self {
        let started = Instant::now();
        let mut index = Self {
            roots: roots
                .iter()
                .map(|r| r.to_string_lossy().into_owned())
                .collect(),
            ..Self::default()
        };
        let mut stack: Vec<(PathBuf, u8, u32)> = roots
            .iter()
            .enumerate()
            .map(|(i, r)| (r.clone(), 0, ROOT - i as u32))
            .collect();
        'walk: while let Some((dir, depth, parent)) = stack.pop() {
            let Ok(read) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in read.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                if kind.is_symlink() {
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
                if index.entries.len() >= MAX_ENTRIES {
                    log::warn!("file index full at {MAX_ENTRIES} entries");
                    break 'walk;
                }
                if kind.is_dir() && (depth as usize) < MAX_DEPTH {
                    stack.push((entry.path(), depth + 1, id));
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

    /// The home folder.
    pub fn default_roots() -> Vec<PathBuf> {
        dirs::home_dir().into_iter().collect()
    }
}

/// File rows for a query that starts with [`PREFIX`]; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    index: Option<&FileIndex>,
) -> Option<Vec<Item>> {
    let rest = query.trim_start().strip_prefix(PREFIX)?.trim();
    let Some(index) = index else {
        return Some(vec![
            Item::new(
                "files:indexing",
                "Indexing your files…",
                Action::SetQuery(query.into()),
            )
            .kind("Files")
            .glyph(Glyph::Text("⌛".into())),
        ]);
    };
    if rest.is_empty() {
        return Some(vec![
            Item::new(
                "files:hint",
                format!("Type part of a file name ({} indexed)", index.len()),
                Action::SetQuery(query.into()),
            )
            .kind("Files")
            .glyph(Glyph::Text("🔍".into())),
        ]);
    }
    let mut scored = searcher.score_batch(rest, index.names().enumerate());
    // Best match first; then shorter names, then shallower paths.
    scored.sort_by(|(ia, a), (ib, b)| {
        let (ea, eb) = (&index.entries[*ia], &index.entries[*ib]);
        b.cmp(a)
            .then(ea.name_len.cmp(&eb.name_len))
            .then(ea.depth.cmp(&eb.depth))
    });
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    Some(
        scored
            .into_iter()
            .take(SHOWN)
            .map(|(i, _)| item(index, i, home.as_deref()))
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

fn icon(name: &str, dir: bool) -> &'static str {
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

        let index = FileIndex::build(&[root.to_path_buf()]);
        let names: Vec<&str> = index.names().collect();
        assert!(names.contains(&"launcher.rs"));
        assert!(!names.contains(&"index.js"), "node_modules skipped");
        assert_eq!(
            names.iter().filter(|n| **n == "launcher.rs").count(),
            1,
            "hidden folders skipped"
        );

        let found = search(&mut Searcher::default(), "f invoice", Some(&index)).unwrap();
        assert_eq!(found[0].title, "Invoice March.pdf");
        assert_eq!(found[0].kind, "File");
        let found = search(&mut Searcher::default(), "f lamhix", Some(&index)).unwrap();
        assert_eq!(found[0].kind, "Folder");
        // The path is rebuilt from the parents.
        let found = search(&mut Searcher::default(), "f launcher.rs", Some(&index)).unwrap();
        let expected = root
            .join("projects")
            .join("lamhix")
            .join("src")
            .join("launcher.rs");
        assert_eq!(
            found[0].action,
            Action::Open(expected.to_string_lossy().into_owned())
        );
        assert!(search(&mut Searcher::default(), "invoice", Some(&index)).is_none());
        assert_eq!(
            search(&mut Searcher::default(), "f x", None).unwrap()[0].id,
            "files:indexing"
        );
    }
}
