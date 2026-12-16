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

pub struct FileEntry {
    /// Full path; the name is its last `name_len` bytes.
    path: Box<str>,
    name_len: u16,
    pub dir: bool,
}

impl FileEntry {
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn name(&self) -> &str {
        &self.path[self.path.len() - self.name_len as usize..]
    }
}

#[derive(Default)]
pub struct FileIndex {
    pub entries: Vec<FileEntry>,
}

impl FileIndex {
    /// Walk `roots` (depth-first, no hidden files, no links, skipping [`SKIP`]).
    pub fn build(roots: &[PathBuf]) -> Self {
        let started = Instant::now();
        let mut entries = Vec::new();
        let mut stack: Vec<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
        while let Some((dir, depth)) = stack.pop() {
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
                let path = entry.path();
                let Some(text) = path.to_str() else { continue };
                if name.len() > u16::MAX as usize {
                    continue;
                }
                entries.push(FileEntry {
                    path: text.into(),
                    name_len: name.len() as u16,
                    dir: kind.is_dir(),
                });
                if entries.len() >= MAX_ENTRIES {
                    log::warn!("file index full at {MAX_ENTRIES} entries");
                    return Self { entries };
                }
                if kind.is_dir() && depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            }
        }
        log::info!(
            "indexed {} files and folders in {:?}",
            entries.len(),
            started.elapsed()
        );
        Self { entries }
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
                format!("Type part of a file name ({} indexed)", index.entries.len()),
                Action::SetQuery(query.into()),
            )
            .kind("Files")
            .glyph(Glyph::Text("🔍".into())),
        ]);
    }
    let mut scored = searcher.score_batch(
        rest,
        index.entries.iter().enumerate().map(|(i, e)| (i, e.name())),
    );
    // Best match first; then shorter names, then shallower paths.
    scored.sort_by(|(ia, a), (ib, b)| {
        let (ea, eb) = (&index.entries[*ia], &index.entries[*ib]);
        b.cmp(a)
            .then(ea.name().len().cmp(&eb.name().len()))
            .then(ea.path().len().cmp(&eb.path().len()))
    });
    let home = dirs::home_dir().map(|h| h.to_string_lossy().into_owned());
    Some(
        scored
            .into_iter()
            .take(SHOWN)
            .map(|(i, _)| item(&index.entries[i], home.as_deref()))
            .collect(),
    )
}

fn item(entry: &FileEntry, home: Option<&str>) -> Item {
    let parent = Path::new(entry.path())
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = match home {
        Some(home) if parent.starts_with(home) => format!("~{}", &parent[home.len()..]),
        _ => parent,
    };
    Item::new(
        format!("file:{}", entry.path()),
        entry.name(),
        Action::Open(entry.path().to_string()),
    )
    .subtitle(parent)
    .kind(if entry.dir { "Folder" } else { "File" })
    .glyph(Glyph::Text(icon(entry).into()))
    .highlighted()
}

fn icon(entry: &FileEntry) -> &'static str {
    if entry.dir {
        return "📁";
    }
    let extension = entry
        .name()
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
        let names: Vec<&str> = index.entries.iter().map(|e| e.name()).collect();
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
        assert!(search(&mut Searcher::default(), "invoice", Some(&index)).is_none());
        assert_eq!(
            search(&mut Searcher::default(), "f x", None).unwrap()[0].id,
            "files:indexing"
        );
    }
}
