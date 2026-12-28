//! Clipboard history: the text, images and files you copied, newest first, searchable.
//!
//! The app watches the clipboard and calls [`History::push`]; this module stores and
//! searches. Saved to `<data dir>/lamhix/clipboard.json`, with images as files in the
//! `clipboard` folder beside it (the app writes those, see [`ClipImage`]). What is copied on
//! a paired computer has a history of its own ([`History::of_device`]).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first shows clipboard history.
pub const PREFIX: &str = "clip ";
/// Kept beside the pinned ones, which stay until you unpin or delete them.
pub const MAX_CLIPS: usize = 200;
/// Longer copies (a whole file, a log) are skipped.
const MAX_CHARS: usize = 100_000;
/// Rows of another computer's history have ids that start with this, then whose it is.
const DEVICE_ID: &str = "clip:@";
/// Images take disk space: the oldest leave first past either of these.
const MAX_IMAGES: usize = 60;
const MAX_IMAGE_BYTES: u64 = 200 << 20;

/// One copy: text, an image, or files. Older files only have the text ones.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<ClipImage>,
    /// Paths of copied files and folders; only their names if they are on another computer.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// The files are on another computer, to be fetched from there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteFiles>,
    /// Seconds since the Unix epoch.
    pub at: u64,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
    /// The same copy has the same id; worked out once, as texts can be long.
    #[serde(skip)]
    id: String,
    /// The one that was above it, copied in the same second, once it is taken out.
    #[serde(skip)]
    above: Option<String>,
}

/// Files copied on a paired computer that aren't here yet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteFiles {
    /// What to ask for them by.
    pub token: u64,
    /// All of them; there are only names for the first few.
    pub count: usize,
    /// Not known when there is a folder among them.
    pub bytes: Option<u64>,
}

/// A copied image: three PNG files in [`images_dir`], so only what is on screen is loaded.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClipImage {
    /// The files' names without the ending, from the image's pixels.
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// Size of the full image's file.
    pub bytes: u64,
    /// The folder in [`images_dir`] it is in, for one from a paired computer.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dir: String,
}

impl ClipImage {
    /// The image as copied, one that fits the preview, and one for its row.
    pub const SIZES: [&str; 3] = [".png", "-preview.png", "-tile.png"];

    fn path(&self, size: usize) -> Option<PathBuf> {
        let dir = images_dir()?.join(&self.dir);
        Some(dir.join(format!("{}{}", self.name, Self::SIZES[size])))
    }
    pub fn full(&self) -> Option<PathBuf> {
        self.path(0)
    }
    pub fn preview(&self) -> Option<PathBuf> {
        self.path(1)
    }
    pub fn tile(&self) -> Option<PathBuf> {
        self.path(2)
    }
}

/// Whether a row is something copied on another computer.
pub fn is_from_device(id: &str) -> bool {
    id.starts_with(DEVICE_ID)
}

/// Where copied images are kept.
pub fn images_dir() -> Option<PathBuf> {
    crate::data_dir().map(|dir| dir.join("clipboard"))
}

/// A short fingerprint that stays the same between runs and versions (FNV-1a).
pub fn fingerprint(parts: &[&[u8]]) -> String {
    let hash = parts
        .iter()
        .flat_map(|part| part.iter())
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    format!("{hash:016x}")
}

impl Clip {
    pub fn text(text: impl Into<String>, at: u64) -> Self {
        Self {
            text: text.into(),
            at,
            ..Self::default()
        }
        .with_id()
    }

    pub fn image(image: ClipImage, at: u64) -> Self {
        Self {
            image: Some(image),
            at,
            ..Self::default()
        }
        .with_id()
    }

    pub fn files(files: Vec<String>, at: u64) -> Self {
        Self {
            files,
            at,
            ..Self::default()
        }
        .with_id()
    }

    /// Files on another computer, by the names it gave.
    pub fn remote_files(names: Vec<String>, remote: RemoteFiles, at: u64) -> Self {
        Self {
            files: names,
            remote: Some(remote),
            at,
            ..Self::default()
        }
        .with_id()
    }

    fn with_id(mut self) -> Self {
        let print = match &self.image {
            Some(image) => fingerprint(&[b"image", image.name.as_bytes()]),
            None if let Some(remote) = &self.remote => {
                fingerprint(&[b"remote", &remote.token.to_le_bytes()])
            }
            None if !self.files.is_empty() => {
                fingerprint(&[b"files", self.files.join("\n").as_bytes()])
            }
            None => fingerprint(&[b"text", self.text.as_bytes()]),
        };
        self.id = format!("clip:{print}");
        self
    }

    /// Its row's id.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether there is anything worth keeping.
    fn is_worth_keeping(&self) -> bool {
        self.image.is_some()
            || !self.files.is_empty()
            || (!self.text.trim().is_empty() && self.text.chars().count() <= MAX_CHARS)
    }

    /// What it is and how much, for its row and the preview.
    pub fn size(&self) -> String {
        if let Some(image) = &self.image {
            return format!(
                "{} × {} · {}",
                image.width,
                image.height,
                human_size(image.bytes)
            );
        }
        if let Some(remote) = &self.remote {
            let bytes = remote.bytes.map(human_size);
            return match (remote.count, bytes) {
                (0 | 1, Some(bytes)) => bytes,
                (0 | 1, None) => "Folder".into(),
                (n, Some(bytes)) => format!("{n} files, {bytes}"),
                (n, None) => format!("{n} files and folders"),
            };
        }
        match self.files.len() {
            0 => {}
            1 => return "1 file".into(),
            n => return format!("{n} files"),
        }
        match self.text.lines().count() {
            0 | 1 => format!("{} characters", self.text.chars().count()),
            lines => format!("{lines} lines"),
        }
    }

    pub fn copied(&self, now: u64) -> String {
        ago(now.saturating_sub(self.at))
    }
}

pub fn human_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{} KB", bytes / 1024),
        1_048_576..1_073_741_824 => format!("{:.1} MB", bytes as f64 / 1_048_576.),
        _ => format!("{:.1} GB", bytes as f64 / 1_073_741_824.),
    }
}

#[derive(Debug, Default)]
pub struct History {
    clips: Vec<Clip>,
    path: Option<PathBuf>,
    /// Images that left the history and whose files are still there.
    left: Vec<ClipImage>,
    /// Goes before every id, so the same copy in two histories is two rows.
    prefix: String,
}

/// The number of the snapshot each file holds, and the images in it.
static SAVED: Mutex<BTreeMap<PathBuf, (u64, Vec<String>)>> = Mutex::new(BTreeMap::new());

/// What [`History::snapshot`] hands over to be written off the UI thread.
pub struct Snapshot {
    /// Later ones have a higher number.
    number: u64,
    path: Option<PathBuf>,
    clips: Vec<Clip>,
    left: Vec<ClipImage>,
}

impl History {
    pub fn default_path() -> Option<PathBuf> {
        crate::data_dir().map(|d| d.join("clipboard.json"))
    }

    /// Load from `path`; a missing file starts empty. So does a damaged one, which is kept
    /// under another name: the next copy would write over it, and what was pinned.
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut clips: Vec<Clip> = Vec::new();
        if let Some(path) = path.as_deref()
            && let Ok(json) = std::fs::read(path)
        {
            match serde_json::from_slice(&json) {
                Ok(read) => clips = read,
                Err(err) => {
                    log::warn!("{} is damaged: {err}", path.display());
                    let _ = std::fs::rename(path, path.with_extension("damaged.json"));
                }
            }
        }
        Self {
            clips: clips.into_iter().map(Clip::with_id).collect(),
            path,
            left: Vec::new(),
            prefix: String::new(),
        }
    }

    /// What was copied on the paired computer `device`.
    pub fn of_device(device: &str, path: Option<PathBuf>) -> Self {
        let mut history = Self::load(path);
        history.prefix = format!("{DEVICE_ID}{device}:");
        for clip in &mut history.clips {
            clip.id = clip.id.replacen("clip:", &history.prefix, 1);
        }
        history
    }

    /// Whether the row with this id is from here.
    pub fn has(&self, id: &str) -> bool {
        self.clips.iter().any(|clip| clip.id == id)
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Record a copy. Returns whether the history changed. A repeat moves to the top and
    /// stays pinned if it was.
    pub fn push(&mut self, mut clip: Clip) -> bool {
        if !self.prefix.is_empty() {
            clip.id = clip.id.replacen("clip:", &self.prefix, 1);
        }
        if !clip.is_worth_keeping() || self.clips.first().is_some_and(|c| c.id == clip.id) {
            return false;
        }
        // An image from another computer takes a while, and what was copied there after it
        // may be here already.
        let after = |c: &Clip| !self.prefix.is_empty() && c.at > clip.at;
        if let Some(ix) = self.clips.iter().position(|c| c.id == clip.id) {
            if after(&self.clips[ix]) {
                return false;
            }
            clip.pinned = self.clips.remove(ix).pinned;
        }
        let place = self.clips.iter().take_while(|c| after(c)).count();
        if let Some(image) = &clip.image {
            self.left.retain(|left| left.name != image.name);
        }
        self.clips.insert(place, clip);
        let (mut clips, mut images, mut bytes) = (0, 0, 0);
        self.keep(|clip| {
            if clip.pinned {
                return true;
            }
            clips += 1;
            if let Some(image) = &clip.image {
                images += 1;
                bytes += image.bytes;
            }
            clips <= MAX_CLIPS
                && (clip.image.is_none() || (images <= MAX_IMAGES && bytes <= MAX_IMAGE_BYTES))
        });
        true
    }

    /// Keep the clips `wanted` says yes to; the files of the others' images go too.
    fn keep(&mut self, mut wanted: impl FnMut(&Clip) -> bool) {
        let left = &mut self.left;
        self.clips.retain(|clip| {
            let keep = wanted(clip);
            if !keep {
                left.extend(clip.image.clone());
            }
            keep
        });
    }

    /// Take out everything that isn't pinned. The images stay on the disk until
    /// [`delete_images`], so that it can be undone.
    pub fn clear(&mut self) -> Vec<Clip> {
        self.take(|clip| !clip.pinned)
    }

    /// Take out one clip, as [`clear`](Self::clear) does.
    pub fn remove(&mut self, id: &str) -> Option<Clip> {
        self.take(|clip| clip.id == id).pop()
    }

    fn take(&mut self, wanted: impl Fn(&Clip) -> bool) -> Vec<Clip> {
        for ix in 1..self.clips.len() {
            let (above, clip) = (&self.clips[ix - 1], &self.clips[ix]);
            let above = (above.at == clip.at && wanted(clip)).then(|| above.id.clone());
            self.clips[ix].above = above;
        }
        self.clips.extract_if(.., |clip| wanted(clip)).collect()
    }

    /// Whether `clip` was taken out of this one.
    pub fn is_of(&self, clip: &Clip) -> bool {
        match self.prefix.as_str() {
            "" => !is_from_device(&clip.id),
            prefix => clip.id.starts_with(prefix),
        }
    }

    /// Put a clip that was taken out where it was, unless it was copied again since.
    pub fn put_back(&mut self, mut clip: Clip) {
        if self.has(&clip.id) {
            return;
        }
        let above = clip.above.take();
        let is_above = |one: &Clip| one.at == clip.at && Some(&one.id) == above.as_ref();
        let place = match self.clips.iter().position(is_above) {
            Some(above) => above + 1,
            None => self.clips.partition_point(|one| one.at > clip.at),
        };
        self.clips.insert(place, clip);
    }

    /// Pin or unpin one clip; returns whether that changed anything.
    pub fn set_pinned(&mut self, id: &str, pinned: bool) -> bool {
        match self.clips.iter_mut().find(|clip| clip.id == id) {
            Some(clip) if clip.pinned != pinned => {
                clip.pinned = pinned;
                true
            }
            _ => false,
        }
    }

    /// What there is to write now.
    pub fn snapshot(&mut self) -> Snapshot {
        static NUMBER: AtomicU64 = AtomicU64::new(1);
        Snapshot {
            number: NUMBER.fetch_add(1, Ordering::Relaxed),
            path: self.path.clone(),
            clips: self.clips.clone(),
            left: std::mem::take(&mut self.left),
        }
    }
}

/// Delete the files of images that were taken out of a history, except those in `kept`.
pub fn delete_images<'a>(images: impl Iterator<Item = &'a ClipImage>, kept: &[String]) {
    let images = images.filter(|image| !kept.contains(&image.name));
    for file in images
        .flat_map(|image| [image.full(), image.preview(), image.tile()])
        .flatten()
    {
        let _ = std::fs::remove_file(file);
    }
}

impl Snapshot {
    /// Write the history, and delete the images that left it. Snapshots are saved on several
    /// threads: one that is late doesn't bring back what a later one no longer has.
    pub fn save(&self) -> anyhow::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut saved = SAVED.lock().unwrap_or_else(|err| err.into_inner());
        if let Some((number, images)) = saved.get(path)
            && *number > self.number
        {
            self.delete_left(images);
            return Ok(());
        }
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(&self.clips)?)?;
        std::fs::rename(&tmp, path)?;
        let images = self.clips.iter().filter_map(|clip| clip.image.as_ref());
        let images: Vec<String> = images.map(|image| image.name.clone()).collect();
        self.delete_left(&images);
        saved.insert(path.clone(), (self.number, images));
        Ok(())
    }

    /// Delete the images that left, unless they are back in the history (`kept`).
    fn delete_left(&self, kept: &[String]) {
        delete_images(self.left.iter(), kept);
    }

    /// Delete images in `dir` that no clip has: Lamhix was stopped before it could.
    pub fn delete_strays(&self, dir: &Path) {
        let Ok(files) = std::fs::read_dir(dir) else {
            return;
        };
        for file in files.flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let known = self
                .clips
                .iter()
                .filter_map(|c| c.image.as_ref())
                .any(|image| {
                    name.strip_prefix(&image.name)
                        .is_some_and(|rest| ClipImage::SIZES.contains(&rest))
                });
            if !known && name.ends_with(".png") {
                let _ = std::fs::remove_file(file.path());
            }
        }
    }
}

/// Whether `clip` is of the kind `word` names ("image", "files"); `None` for other words.
fn is_kind(clip: &Clip, word: &str) -> Option<bool> {
    let words = &crate::lang::get().words;
    let picture = [
        "image",
        "images",
        "picture",
        "pictures",
        "photo",
        "screenshot",
    ];
    if crate::lang::is_word(word, &picture, &words.image) {
        Some(clip.image.is_some())
    } else if crate::lang::is_word(word, &["file", "files"], &words.file) {
        Some(!clip.files.is_empty())
    } else {
        None
    }
}

/// Whether a query lists the clipboard history.
pub fn is_mode(query: &str) -> bool {
    let words = &crate::lang::get().words.clipboard;
    crate::lang::after_word(query, &[PREFIX.trim()], words).is_some()
}

/// Clipboard rows for a query that starts with [`PREFIX`]; `None` for other queries.
/// Pinned ones come first until something is searched for.
pub fn search(searcher: &mut Searcher, query: &str, clips: &[Clip], now: u64) -> Option<Vec<Item>> {
    // "clip ", or a language's word for it ("حافظة ").
    let words = &crate::lang::get().words.clipboard;
    let rest = crate::lang::after_word(query, &[PREFIX.trim()], words)?.trim();
    let frecency = crate::frecency::Frecency::default();
    let mut scored: Vec<(&Clip, f32)> = clips
        .iter()
        .filter_map(|clip| {
            if is_kind(clip, rest) == Some(true) {
                return Some((clip, f32::MAX));
            }
            let mut texts: Vec<String> = clip.files.iter().map(|f| file_name(f).into()).collect();
            if clip.image.is_some() {
                texts.push(format!("Image {}", clip.size()));
            }
            if !clip.text.is_empty() {
                texts.push(clip.text.chars().take(500).collect());
            }
            let texts = texts.iter().map(String::as_str);
            let score = searcher.score(rest, texts, "", &frecency, now)?;
            Some((clip, score))
        })
        .collect();
    if rest.is_empty() {
        scored.sort_by_key(|(clip, _)| !clip.pinned);
    } else {
        scored.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    Some(
        scored
            .into_iter()
            .map(|(clip, _)| item(clip, now))
            .collect(),
    )
}

/// The last part of a path, whichever slashes it has.
pub fn file_name(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The folder a path is in.
pub fn folder(path: &str) -> &str {
    let path = path.trim_end_matches(['/', '\\']);
    path[..path.len() - file_name(path).len()].trim_end_matches(['/', '\\'])
}

fn item(clip: &Clip, now: u64) -> Item {
    let paste = Action::PasteClip(Box::new(clip.clone()));
    let mut item = if let Some(image) = &clip.image {
        let title = format!("Image {} × {}", image.width, image.height);
        let glyph = image.tile().map_or(Glyph::Text("🖼".into()), Glyph::Image);
        Item::new(clip.id(), title, paste)
            .subtitle(format!(
                "{} · {}",
                clip.copied(now),
                human_size(image.bytes)
            ))
            .glyph(glyph)
    } else if let Some(first) = clip.files.first() {
        let names: Vec<&str> = clip.files.iter().take(4).map(|f| file_name(f)).collect();
        let count = clip.remote.as_ref().map_or(clip.files.len(), |r| r.count);
        let (title, glyph) = match (count, &clip.remote) {
            (0 | 1, None) => (names[0].to_string(), crate::files::icon_of(first)),
            (0 | 1, Some(remote)) => {
                let glyph = crate::files::icon(first, remote.bytes.is_none());
                (names[0].to_string(), glyph)
            }
            (n, _) => (format!("{n} files: {}", names.join(", ")), "🗂"),
        };
        let about = match &clip.remote {
            Some(_) => clip.size(),
            None => folder(first).to_string(),
        };
        Item::new(clip.id(), title, paste)
            .subtitle(format!("{} · {about}", clip.copied(now)))
            .glyph(Glyph::Text(glyph.into()))
    } else {
        let text = clip.text.trim();
        let first_line = text.lines().next().unwrap_or_default().trim();
        let mut title: String = first_line.chars().take(120).collect();
        if title.len() < text.len() {
            title.push('…');
        }
        Item::new(clip.id(), title, Action::Paste(clip.text.clone()))
            .subtitle(format!("{} · {}", clip.copied(now), clip.size()))
            .glyph(Glyph::Text("📋".into()))
    };
    item.pinned = clip.pinned;
    item.kind("Clipboard").highlighted()
}

pub(crate) fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str, history: &History) -> Option<Vec<String>> {
        search(&mut Searcher::default(), query, history.clips(), 1000)
            .map(|items| items.into_iter().map(|item| item.title).collect())
    }

    fn image(name: &str, bytes: u64) -> ClipImage {
        ClipImage {
            name: name.into(),
            width: 1920,
            height: 1080,
            bytes,
            ..ClipImage::default()
        }
    }

    #[test]
    fn a_late_save_does_not_bring_back_what_was_cleared() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let mut history = History::load(Some(path.clone()));
        history.push(Clip::text("secret", 1));
        let late = history.snapshot();
        history.clear();
        history.snapshot().save().unwrap();
        late.save().unwrap();
        assert!(History::load(Some(path)).clips().is_empty());
    }

    #[test]
    fn a_damaged_file_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        std::fs::write(&path, r#"[{"text":"half"#).unwrap();
        let mut history = History::load(Some(path.clone()));
        history.push(Clip::text("new", 1));
        history.snapshot().save().unwrap();
        let kept = std::fs::read_to_string(dir.path().join("clipboard.damaged.json")).unwrap();
        assert!(kept.contains("half"));
        assert_eq!(History::load(Some(path)).clips().len(), 1);
    }

    #[test]
    fn files_on_another_computer() {
        let files = |names: &[&str], count, bytes, token, at| {
            let names = names.iter().map(|name| name.to_string()).collect();
            let remote = RemoteFiles {
                token,
                count,
                bytes,
            };
            Clip::remote_files(names, remote, at)
        };
        let mut there = History::of_device("1234", None);
        there.push(files(&["report.pdf"], 1, Some(3 << 20), 7, 1));
        there.push(files(&["photos"], 1, None, 8, 2));
        there.push(files(&["a", "b"], 70, Some(5 << 30), 9, 3));
        assert_eq!(
            titles("clip ", &there).unwrap(),
            ["70 files: a, b", "photos", "report.pdf"]
        );
        let sizes: Vec<_> = there.clips().iter().map(Clip::size).collect();
        assert_eq!(sizes, ["70 files, 5.0 GB", "Folder", "3.0 MB"]);
        // The same files copied again, with another size now.
        assert!(there.push(files(&["report.pdf"], 1, Some(4), 7, 4)));
        assert_eq!(there.clips().len(), 3);
        assert_eq!(there.clips()[0].size(), "4 B");
    }

    #[test]
    fn a_late_image_goes_where_it_was_copied() {
        let mut there = History::of_device("1234", None);
        there.push(Clip::text("before", 1));
        there.push(Clip::text("after", 3));
        assert!(there.push(Clip::image(image("a", 1), 2)));
        assert_eq!(
            titles("clip ", &there).unwrap(),
            ["after", "Image 1920 × 1080", "before"]
        );
        assert!(!there.push(Clip::text("after", 2)), "an older copy of it");
        // Here a clock that was set back must not hide a new copy.
        let mut here = History::default();
        here.push(Clip::text("before", 5));
        here.push(Clip::text("new", 1));
        assert_eq!(here.clips()[0].text, "new");
    }

    #[test]
    fn the_same_copy_on_two_computers_is_two_rows() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mac.json");
        let (mut here, mut there) = (
            History::default(),
            History::of_device("1234", Some(path.clone())),
        );
        for history in [&mut here, &mut there] {
            assert!(history.push(Clip::text("same", 1)));
        }
        let (own, other) = (here.clips()[0].id(), there.clips()[0].id().to_string());
        assert_ne!(own, other);
        assert!(!is_from_device(own) && is_from_device(&other));
        assert!(!here.has(&other) && there.has(&other));
        // A repeat moves up instead of being a second row, also after a restart.
        there.push(Clip::text("another", 2));
        there.snapshot().save().unwrap();
        let mut there = History::of_device("1234", Some(path));
        assert!(there.has(&other));
        there.push(Clip::text("same", 3));
        assert_eq!(there.clips().len(), 2);
        assert_eq!(there.clips()[0].id(), other);
    }

    #[test]
    fn newest_first_without_duplicates() {
        let mut history = History::default();
        assert!(history.push(Clip::text("one", 1)));
        assert!(history.push(Clip::text("two", 2)));
        assert!(!history.push(Clip::text("two", 3)), "same as the latest");
        assert!(history.push(Clip::text("one", 4)), "moves to the top");
        assert!(!history.push(Clip::text("   ", 5)));
        assert_eq!(titles("clip ", &history).unwrap(), vec!["one", "two"]);
    }

    #[test]
    fn keeps_at_most_max_clips_and_the_pinned_ones() {
        let mut history = History::default();
        history.push(Clip::text("keep me", 0));
        let id = history.clips()[0].id().to_string();
        assert!(history.set_pinned(&id, true));
        assert!(!history.set_pinned(&id, true));
        for i in 0..MAX_CLIPS + 10 {
            history.push(Clip::text(i.to_string(), i as u64));
        }
        assert_eq!(history.clips().len(), MAX_CLIPS + 1);
        assert_eq!(history.clips()[0].text, (MAX_CLIPS + 9).to_string());
        // First in the list, copied again it stays pinned, and clearing leaves it.
        assert_eq!(titles("clip ", &history).unwrap()[0], "keep me");
        history.push(Clip::text("keep me", 999));
        history.clear();
        assert_eq!(titles("clip ", &history).unwrap(), vec!["keep me"]);
        assert!(history.remove(&id).is_some());
        assert!(history.remove(&id).is_none());
        assert!(history.clips().is_empty());
    }

    #[test]
    fn what_was_deleted_can_be_put_back() {
        let mut history = History::default();
        history.push(Clip::text("one", 1));
        history.push(Clip::image(image("two", 10), 2));
        history.push(Clip::text("three", 3));
        let all = history.clips().to_vec();
        let two = history.remove(all[1].id()).unwrap();
        // Its files wait: they are needed again.
        assert!(history.snapshot().left.is_empty());
        history.put_back(two);
        assert_eq!(history.clips(), all);
        let cleared = history.clear();
        history.push(Clip::text("four", 4));
        history.push(Clip::text("one", 5));
        for clip in cleared {
            history.put_back(clip);
        }
        let ids: Vec<_> = history.clips().iter().map(|clip| clip.at).collect();
        // Copied again meanwhile, one stays where it is.
        assert_eq!(ids, [5, 4, 3, 2]);
        let theirs = History::of_device("laptop", None);
        assert!(!theirs.is_of(&all[0]) && history.is_of(&all[0]));

        // All of them copied in one second.
        let mut history = History::default();
        for text in ["one", "two", "three"] {
            history.push(Clip::text(text, 1));
        }
        let all = history.clips().to_vec();
        for clip in &all {
            let clip = history.remove(clip.id()).unwrap();
            history.put_back(clip);
            assert_eq!(history.clips(), all);
        }
        for clip in history.clear() {
            history.put_back(clip);
        }
        assert_eq!(history.clips(), all);
    }

    #[test]
    fn old_images_leave_before_old_text() {
        let mut history = History::default();
        history.push(Clip::text("text", 0));
        for i in 0..MAX_IMAGES + 2 {
            history.push(Clip::image(image(&format!("i{i}"), 10), 1));
        }
        let images =
            |history: &History| history.clips().iter().filter(|c| c.image.is_some()).count();
        assert_eq!(images(&history), MAX_IMAGES);
        assert_eq!(history.clips().last().unwrap().text, "text");
        let left: Vec<String> = history
            .snapshot()
            .left
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(left, ["i0", "i1"]);
        // One big image pushes out all the others.
        history.push(Clip::image(image("big", MAX_IMAGE_BYTES), 2));
        assert_eq!(images(&history), 1);
    }

    #[test]
    fn searches_and_shortens_long_clips() {
        let mut history = History::default();
        history.push(Clip::text("cargo build --release", 1));
        history.push(Clip::text("first line\nsecond line", 2));
        assert_eq!(
            titles("clip cargo", &history).unwrap(),
            vec!["cargo build --release"]
        );
        assert_eq!(titles("clip ", &history).unwrap()[0], "first line…");
        assert_eq!(titles("حافظة cargo", &history).unwrap().len(), 1);
        assert!(titles("cargo", &history).is_none());
    }

    #[test]
    fn finds_images_and_files() {
        let mut history = History::default();
        history.push(Clip::text("about the image", 1));
        history.push(Clip::image(image("a", 250_000), 2));
        history.push(Clip::files(vec!["C:\\Work\\Report.pdf".into()], 3));
        history.push(Clip::files(vec!["/tmp/a.txt".into(), "/tmp/b/".into()], 4));
        assert_eq!(
            titles("clip ", &history).unwrap(),
            [
                "2 files: a.txt, b",
                "Report.pdf",
                "Image 1920 × 1080",
                "about the image"
            ]
        );
        assert_eq!(
            titles("clip image", &history).unwrap()[0],
            "Image 1920 × 1080"
        );
        assert_eq!(
            titles("حافظة صور", &history).unwrap()[0],
            "Image 1920 × 1080"
        );
        assert_eq!(titles("clip files", &history).unwrap().len(), 2);
        assert_eq!(titles("clip report", &history).unwrap(), ["Report.pdf"]);
        let clips = history.clips();
        assert_eq!(clips[2].size(), "1920 × 1080 · 244 KB");
        assert_eq!(folder("C:\\Work\\Report.pdf"), "C:\\Work");
    }

    #[test]
    fn saves_and_loads_older_files_too() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        std::fs::write(&path, r#"[{"text":"old","at":1}]"#).unwrap();
        let mut history = History::load(Some(path.clone()));
        assert_eq!(history.clips(), [Clip::text("old", 1)]);
        history.push(Clip::image(image("a", 5), 2));
        history.push(Clip::files(vec!["/tmp/a".into()], 3));
        let id = history.clips()[0].id().to_string();
        history.set_pinned(&id, true);
        history.snapshot().save().unwrap();
        assert_eq!(History::load(Some(path)).clips(), history.clips());
    }

    #[test]
    fn deletes_images_no_clip_has() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.png", "a-tile.png", "b.png", "b-preview.png", "notes.txt"] {
            std::fs::write(dir.path().join(name), "").unwrap();
        }
        let mut history = History::default();
        history.push(Clip::image(image("a", 5), 2));
        history.snapshot().delete_strays(dir.path());
        let mut left: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|f| f.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(left, ["a-tile.png", "a.png", "notes.txt"]);
    }
}
