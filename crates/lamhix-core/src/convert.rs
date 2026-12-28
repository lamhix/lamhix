//! Turning files into other kinds: pictures, video, sound, subtitles, tables, documents. This
//! is what a file can become, how people ask for it, and where the copy goes; `ffmpeg` has
//! what that program is told, and the other modules turn what needs no program. The original
//! is never written to.

pub mod details;
pub mod documents;
pub mod fetch;
pub mod ffmpeg;
mod markup;
mod opendocument;
pub mod page;
pub mod pdf;
mod reading;
pub mod subtitles;
pub mod tables;

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Picture,
    Video,
    Sound,
    Subtitles,
    Table,
    Document,
    Pdf,
}

const PICTURES: &[&str] = &[
    "png", "jpg", "jpeg", "jfif", "webp", "avif", "heic", "heif", "gif", "bmp", "tif", "tiff",
    "ico", "svg",
];
const VIDEOS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "mpg", "mpeg", "ts", "mts", "m2ts",
    "3gp", "ogv",
];
const SOUNDS: &[&str] = &[
    "mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma", "aif", "aiff", "amr", "m4b",
];

pub fn kind(path: &Path) -> Option<Kind> {
    let ending = ending(path);
    let is = |list: &[&str]| list.contains(&ending.as_str());
    Some(match ending.as_str() {
        _ if is(PICTURES) => Kind::Picture,
        _ if is(VIDEOS) => Kind::Video,
        _ if is(SOUNDS) => Kind::Sound,
        "srt" | "vtt" => Kind::Subtitles,
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" | "csv" | "tsv" => Kind::Table,
        "docx" | "odt" => Kind::Document,
        "pdf" => Kind::Pdf,
        // A list of records, which may be a table.
        "json" => Kind::Table,
        _ => return None,
    })
}

/// The ending of a file's name in small letters, without the dot.
pub fn ending(path: &Path) -> String {
    let ending = path.extension().unwrap_or_default();
    ending.to_string_lossy().to_lowercase()
}

/// What to make of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Target {
    Png,
    Jpg,
    Webp,
    Avif,
    Bmp,
    Tiff,
    Ico,
    Mp4,
    Mov,
    Mkv,
    Webm,
    Gif,
    Mp3,
    M4a,
    Wav,
    Flac,
    Ogg,
    Opus,
    Srt,
    Vtt,
    Txt,
    Csv,
    Json,
    /// All pictures in one document, a page each.
    Pdf,
    /// Of the same kind, but smaller.
    Smaller,
    /// The same without where and with what it was taken.
    NoDetails,
    /// Several documents one after the other.
    Merged,
    /// A file for each page.
    Pages,
}

pub struct Named {
    pub target: Target,
    pub title: &'static str,
    /// How it is asked for, without "to".
    pub words: &'static [&'static str],
}

const fn named(target: Target, title: &'static str, words: &'static [&'static str]) -> Named {
    Named {
        target,
        title,
        words,
    }
}

pub const TARGETS: &[Named] = &[
    named(Target::Png, "PNG", &["png"]),
    named(Target::Jpg, "JPG", &["jpg", "jpeg"]),
    named(Target::Webp, "WebP", &["webp"]),
    named(Target::Avif, "AVIF", &["avif"]),
    named(Target::Bmp, "BMP", &["bmp"]),
    named(Target::Tiff, "TIFF", &["tiff", "tif"]),
    named(Target::Ico, "ICO", &["ico", "icon"]),
    named(Target::Mp4, "MP4", &["mp4", "video"]),
    named(Target::Mov, "MOV", &["mov"]),
    named(Target::Mkv, "MKV", &["mkv"]),
    named(Target::Webm, "WebM", &["webm"]),
    named(Target::Gif, "GIF", &["gif"]),
    named(Target::Mp3, "MP3", &["mp3", "audio", "sound"]),
    named(Target::M4a, "M4A", &["m4a", "aac"]),
    named(Target::Wav, "WAV", &["wav"]),
    named(Target::Flac, "FLAC", &["flac"]),
    named(Target::Ogg, "OGG", &["ogg"]),
    named(Target::Opus, "Opus", &["opus"]),
    named(Target::Srt, "SRT", &["srt"]),
    named(Target::Vtt, "VTT", &["vtt", "webvtt"]),
    named(Target::Txt, "Text", &["txt", "text"]),
    named(Target::Csv, "CSV", &["csv"]),
    named(Target::Json, "JSON", &["json"]),
    named(Target::Pdf, "PDF", &["pdf", "one pdf"]),
    named(
        Target::Smaller,
        "Smaller",
        &["smaller", "small", "compressed"],
    ),
    named(
        Target::NoDetails,
        "Without location",
        &["without location", "no location"],
    ),
    named(Target::Merged, "One PDF", &["merged", "merged pdf"]),
    named(Target::Pages, "A file for each page", &["pages"]),
];

impl Target {
    pub fn title(self) -> &'static str {
        let mut all = TARGETS.iter();
        all.find(|named| named.target == self)
            .map_or("", |named| named.title)
    }

    /// A kind that is seldom wanted for files of `kind`: it has no button, but can be typed.
    pub fn is_rare(self, kind: Option<Kind>) -> bool {
        use Target::*;
        match kind {
            Some(Kind::Picture) => matches!(self, Avif | Ico | Tiff | Bmp | Webm),
            Some(Kind::Video) => matches!(self, Webm | Mkv | M4a | Wav),
            Some(Kind::Sound) => matches!(self, Ogg | Opus),
            _ => false,
        }
    }

    /// The ending of a copy of `source`.
    pub fn ending(self, source: &Path) -> String {
        let own = ending(source);
        match self {
            Target::Png => "png",
            Target::Jpg => "jpg",
            Target::Webp => "webp",
            Target::Avif => "avif",
            Target::Bmp => "bmp",
            Target::Tiff => "tiff",
            Target::Ico => "ico",
            Target::Mp4 => "mp4",
            Target::Mov => "mov",
            Target::Mkv => "mkv",
            Target::Webm => "webm",
            Target::Gif => "gif",
            Target::Mp3 => "mp3",
            Target::M4a => "m4a",
            Target::Wav => "wav",
            Target::Flac => "flac",
            Target::Ogg => "ogg",
            Target::Opus => "opus",
            Target::Srt => "srt",
            Target::Vtt => "vtt",
            Target::Txt => "txt",
            Target::Csv => "csv",
            Target::Json => "json",
            Target::Pdf | Target::Merged | Target::Pages => "pdf",
            Target::NoDetails => return own,
            // What nobody writes any more, or what doesn't get smaller, becomes what does.
            Target::Smaller => match kind(source) {
                Some(Kind::Video) if !["mp4", "mov", "mkv", "webm"].contains(&own.as_str()) => {
                    "mp4"
                }
                Some(Kind::Sound) if !["mp3", "m4a", "ogg", "opus"].contains(&own.as_str()) => {
                    "mp3"
                }
                Some(Kind::Picture)
                    if !["jpg", "jpeg", "png", "webp", "avif", "gif"].contains(&own.as_str()) =>
                {
                    "jpg"
                }
                _ => return own,
            },
        }
        .into()
    }

    /// Whether all files become one, by the first of them.
    pub fn joins(self, first: &Path) -> bool {
        self == Target::Merged || self == Target::Pdf && kind(first) == Some(Kind::Picture)
    }
}

/// What a file can become, the likeliest first. Its own kind isn't in it.
pub fn targets(path: &Path) -> Vec<Target> {
    use Target::*;
    let own = ending(path);
    let all: &[Target] = match kind(path) {
        Some(Kind::Picture) => match own.as_str() {
            "gif" => &[Mp4, Webm, Smaller, Png, Jpg, Webp],
            "svg" => &[Png, Jpg, Webp, Pdf, Ico],
            "jpg" | "jpeg" | "jfif" | "png" | "webp" => &[
                Jpg, Png, Webp, Smaller, Pdf, NoDetails, Avif, Ico, Tiff, Bmp,
            ],
            _ => &[Jpg, Png, Webp, Smaller, Pdf, Avif, Ico, Tiff, Bmp],
        },
        Some(Kind::Video) => &[Mp4, Smaller, Gif, Mp3, Mov, Webm, Mkv, M4a, Wav, NoDetails],
        Some(Kind::Sound) => &[Mp3, M4a, Wav, Flac, Ogg, Opus, Smaller],
        Some(Kind::Subtitles) => &[Srt, Vtt, Txt],
        Some(Kind::Table) => &[Csv, Json],
        Some(Kind::Document) => &[Pdf, Txt],
        Some(Kind::Pdf) => &[Jpg, Png, Txt, Merged, Pages],
        None => &[],
    };
    let mut all = all.to_vec();
    let same = |target: &Target| {
        let ending = target.ending(path);
        !matches!(target, Smaller | NoDetails | Merged | Pages)
            && (ending == own || ending == "jpg" && ["jpeg", "jfif"].contains(&own.as_str()))
    };
    all.retain(|target| !same(target));
    all
}

/// What a file is already.
fn own(path: &Path) -> Option<Target> {
    let own = ending(path);
    let mut all = TARGETS.iter();
    let named = all.find(|named| named.words.contains(&own.as_str()))?;
    Some(named.target)
}

/// What all of `files` can become: only what each of them can.
pub fn targets_of(files: &[PathBuf]) -> Vec<Target> {
    let Some((first, rest)) = files.split_first() else {
        return Vec::new();
    };
    // A picture that is a JPG already doesn't keep the others from becoming one.
    let mut all = targets(first);
    for file in rest {
        let theirs = targets(file);
        let more = own(first).filter(|own| theirs.contains(own) && !all.contains(own));
        all.extend(more);
        all.retain(|target| theirs.contains(target) || own(file) == Some(*target));
    }
    if rest.is_empty() {
        all.retain(|target| *target != Target::Merged);
    }
    // Pictures become one together, and documents one each.
    if rest.iter().any(|file| kind(file) != kind(first)) {
        all.retain(|target| *target != Target::Pdf);
    }
    all
}

/// What somebody asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Wish {
    pub target: Target,
    /// No larger than this many bytes.
    pub limit: Option<u64>,
}

impl Wish {
    pub fn new(target: Target) -> Self {
        Self {
            target,
            limit: None,
        }
    }

    /// Whether each of `files` is that already.
    pub fn is_already(self, files: &[PathBuf]) -> bool {
        !files.is_empty() && files.iter().all(|file| own(file) == Some(self.target))
    }

    /// The same for `files`: "to jpg under 1 mb" makes a JPG smaller.
    pub fn of(self, files: &[PathBuf]) -> Self {
        if self.limit.is_some()
            && self.is_already(files)
            && targets_of(files).contains(&Target::Smaller)
        {
            let target = Target::Smaller;
            return Self { target, ..self };
        }
        self
    }
}

/// "to mp3", "convert to jpg under 2 mb", "compress", "merge pdf", "remove location".
pub fn parse(text: &str) -> Option<Wish> {
    let text = text.trim().to_lowercase();
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let (what, limit) = split_limit(&text);
    let plain = |target| Some(Wish { target, limit });
    match what {
        "" if limit.is_some() => return plain(Target::Smaller),
        "compress" | "shrink" | "make smaller" | "reduce size" | "صغر" | "صغّر" | "ضغط" | "اضغط" =>
        {
            return plain(Target::Smaller);
        }
        "remove location" | "remove gps" | "remove exif" | "remove metadata" | "strip metadata" => {
            return plain(Target::NoDetails);
        }
        "merge pdf" | "merge pdfs" | "combine pdf" | "combine pdfs" | "join pdf" | "دمج pdf" => {
            return plain(Target::Merged);
        }
        "split pdf" | "تقسيم pdf" => return plain(Target::Pages),
        "extract audio" | "extract sound" => return plain(Target::Mp3),
        "extract text" => return plain(Target::Txt),
        "images to pdf" | "photos to pdf" | "pictures to pdf" | "word to pdf" => {
            return plain(Target::Pdf);
        }
        "pdf to images" | "pdf to photos" | "pdf to pictures" => return plain(Target::Jpg),
        "pdf to jpg" | "pdf to jpeg" => return plain(Target::Jpg),
        "pdf to png" => return plain(Target::Png),
        "pdf to text" | "pdf to txt" | "word to text" => return plain(Target::Txt),
        _ => {}
    }
    let starts = [
        "convert to ",
        "convert into ",
        "turn into ",
        "to ",
        "make ",
        "حول الى ",
        "حول إلى ",
        "حوّل إلى ",
        "الى ",
        "إلى ",
    ];
    let word = starts.iter().find_map(|start| what.strip_prefix(start))?;
    let word = word.trim_start_matches("a ").trim_start_matches('.');
    plain(find(word)?)
}

pub fn icon() -> Glyph {
    Glyph::Svg(include_str!("convert/icon.svg").into())
}

impl Wish {
    /// "Convert to MP3", "Make smaller, under 10 MB".
    pub fn title(self) -> String {
        let what = match self.target {
            Target::Smaller => "Make smaller".into(),
            Target::NoDetails => "Remove where it was taken".into(),
            Target::Merged => "Join PDFs into one".into(),
            Target::Pages => "Make a PDF of each page".into(),
            Target::Txt => "Text only".into(),
            target => format!("Convert to {}", target.title()),
        };
        match self.limit {
            Some(limit) => format!("{what}, under {}", size(limit)),
            None => what,
        }
    }
}

/// The row for a query that asks for it: "to mp3".
pub fn asked(query: &str) -> Option<Item> {
    let wish = parse(query)?;
    let action = Action::ConvertSelected(Some(wish));
    let item = Item::new("convert", wish.title(), action).kind("Files");
    let item = item.subtitle("The files selected in your file manager, or copied there");
    Some(item.glyph(icon()))
}

/// What can be done with a file that was found or copied, for its actions.
pub fn action_for(item: &Item) -> Option<(String, Action)> {
    let files: Vec<PathBuf> = match &item.action {
        Action::Open(path) if item.id.starts_with("file:") => vec![path.into()],
        Action::PasteClip(clip) if clip.remote.is_none() => match &clip.image {
            Some(image) => vec![image.full()?],
            None => clip.files.iter().map(Into::into).collect(),
        },
        _ => return None,
    };
    let can = !targets_of(&files).is_empty();
    can.then(|| ("Convert…".into(), Action::Convert(files, None)))
}

/// The same where nothing but this can be meant: "mp3" and "10 mb" are enough.
pub fn understood(text: &str) -> Option<Wish> {
    let alone = match text.trim().to_lowercase().as_str() {
        "merge" | "join" | "combine" | "دمج" => Some(Target::Merged),
        "split" | "تقسيم" => Some(Target::Pages),
        _ => None,
    };
    if let Some(target) = alone {
        return Some(Wish::new(target));
    }
    let has_unit = text.trim().ends_with(|c: char| !c.is_ascii_digit());
    let limit = || {
        let limit = bytes(text).filter(|_| has_unit)?;
        Some(Wish {
            target: Target::Smaller,
            limit: Some(limit),
        })
    };
    parse(text)
        .or_else(|| parse(&format!("to {}", text.trim())))
        .or_else(limit)
}

/// The files in what a file manager copied: a line for each, as `file://` or a plain path.
pub fn paths(copied: &str) -> Vec<PathBuf> {
    let path = |line: &str| {
        let line = line.trim();
        let path = match line.strip_prefix("file://") {
            // A computer may be named before the path.
            Some(rest) => decoded(&rest[rest.find('/')?..])?,
            None => line.to_string(),
        };
        let path = PathBuf::from(path);
        (path.is_absolute() && path.is_file()).then_some(path)
    };
    copied.lines().filter_map(path).collect()
}

/// `files` as a file manager copies them.
pub fn uris(files: &[String]) -> String {
    let safe = |byte: &u8| byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte);
    let uri = |file: &String| {
        let path = file.bytes().map(|byte| match safe(&byte) {
            true => char::from(byte).to_string(),
            false => format!("%{byte:02X}"),
        });
        format!("file://{}\r\n", path.collect::<String>())
    };
    files.iter().map(uri).collect()
}

/// "a%20b" is "a b".
fn decoded(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((first, after)) = rest.split_first() {
        rest = after;
        bytes.push(match first {
            b'%' => {
                let digits = std::str::from_utf8(after.get(..2)?).ok()?;
                rest = &after[2..];
                u8::from_str_radix(digits, 16).ok()?
            }
            other => *other,
        });
    }
    String::from_utf8(bytes).ok()
}

/// The target with this name.
pub fn find(word: &str) -> Option<Target> {
    let named = TARGETS.iter().find(|named| named.words.contains(&word));
    named.map(|named| named.target)
}

/// "to mp4 under 10 mb" is "to mp4", and ten million bytes.
fn split_limit(text: &str) -> (&str, Option<u64>) {
    const WORDS: &[&str] = &[
        "under",
        "below",
        "less than",
        "smaller than",
        "max",
        "up to",
        "أقل من",
        "اقل من",
        "تحت",
    ];
    for word in WORDS {
        let Some(at) = text.find(word) else { continue };
        let before = &text[..at];
        if !before.is_empty() && !before.ends_with(' ') {
            continue;
        }
        if let Some(limit) = bytes(&text[at + word.len()..]) {
            let before = before.trim();
            let before = before.strip_suffix(" to").unwrap_or(before);
            return (before, Some(limit));
        }
    }
    (text, None)
}

/// "10 mb", "500kb", "1.5 GB". A thousand is a thousand here, so that what a website means
/// is met either way.
pub fn bytes(text: &str) -> Option<u64> {
    let text = text.trim().to_lowercase();
    let digits = text
        .find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',')
        .unwrap_or(text.len());
    let number: f64 = text[..digits].replace(',', ".").parse().ok()?;
    let unit = match text[digits..].trim() {
        "k" | "kb" | "كيلو" => 1e3,
        "" | "m" | "mb" | "meg" | "ميغا" | "ميجا" => 1e6,
        "g" | "gb" | "جيجا" | "غيغا" => 1e9,
        _ => return None,
    };
    let bytes = number * unit;
    (bytes >= 1e4).then_some(bytes as u64)
}

/// A size as people read it: "3.4 MB".
pub fn size(bytes: u64) -> String {
    let bytes = bytes as f64;
    let shown = |number: f64, unit: &str| match number < 10. {
        true => format!("{number:.1} {unit}").replace(".0 ", " "),
        false => format!("{number:.0} {unit}"),
    };
    match bytes {
        _ if bytes < 1e3 => format!("{bytes} bytes"),
        _ if bytes < 999.5e3 => shown(bytes / 1e3, "KB"),
        _ if bytes < 999.5e6 => shown(bytes / 1e6, "MB"),
        _ => shown(bytes / 1e9, "GB"),
    }
}

/// How the copy compares: "78% smaller". Nothing where they are nearly the same.
pub fn compared(before: u64, after: u64) -> Option<String> {
    if before == 0 {
        return None;
    }
    let part = after as f64 / before as f64;
    match part {
        _ if part <= 0.99 => {
            let less = ((1. - part) * 100.).round().clamp(1., 99.);
            Some(format!("{less:.0}% smaller"))
        }
        // A drawing of a few lines that became a picture, say: nothing to compare.
        _ if part >= 9.5 => None,
        _ if part >= 1.95 => Some(format!("{part:.0} times as large")),
        _ if part >= 1.01 => Some(format!("{:.0}% larger", ((part - 1.) * 100.).max(1.))),
        _ => None,
    }
}

/// One thing to do: one file, or several that become one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Job {
    pub sources: Vec<PathBuf>,
    pub wish: Wish,
    /// The file to make; for [`Target::Pages`] the folder to make them in.
    pub copy: PathBuf,
}

/// What to do for `wish`: the copies are beside their originals, under names that are free.
/// `folder`: where they go when that can't be written to.
pub fn jobs(files: &[PathBuf], wish: Wish, folder: &Path) -> Vec<Job> {
    let mut taken = Vec::new();
    let mut job = |sources: Vec<PathBuf>, name: String, ending: &str| {
        let beside = sources[0].parent().unwrap_or(folder);
        let there = if can_write(beside) { beside } else { folder };
        let copy = free_in(there, &name, ending, &taken);
        taken.push(copy.clone());
        Job {
            sources,
            wish,
            copy,
        }
    };
    let name = |path: &Path| {
        let name = path.file_stem().unwrap_or_default();
        name.to_string_lossy().into_owned()
    };
    let Some(first) = files.first() else {
        return Vec::new();
    };
    if wish.target.joins(first) {
        let name = match files.len() {
            1 => name(first),
            _ if wish.target == Target::Merged => format!("{} merged", name(first)),
            more => format!("{} and {} more", name(first), more - 1),
        };
        return vec![job(files.to_vec(), name, "pdf")];
    }
    files
        .iter()
        .map(|file| {
            let own = name(file);
            let ending = wish.target.ending(file);
            match wish.target {
                Target::Pages => job(vec![file.clone()], format!("{own} pages"), ""),
                Target::Smaller => job(vec![file.clone()], format!("{own} smaller"), &ending),
                Target::NoDetails => job(
                    vec![file.clone()],
                    format!("{own} without location"),
                    &ending,
                ),
                _ => job(vec![file.clone()], own, &ending),
            }
        })
        .collect()
}

/// `path`, or one like it that nothing has.
pub fn free(path: &Path) -> PathBuf {
    let name = path.file_stem().unwrap_or_default().to_string_lossy();
    let ending = path.extension().unwrap_or_default().to_string_lossy();
    free_in(path.parent().unwrap_or(path), &name, &ending, &[])
}

/// A name in `folder` that nothing has: "name.mp3", or "name 2.mp3".
fn free_in(folder: &Path, name: &str, ending: &str, taken: &[PathBuf]) -> PathBuf {
    let dot = if ending.is_empty() { "" } else { "." };
    let names = std::iter::once(format!("{name}{dot}{ending}"))
        .chain((2..).map(|number| format!("{name} {number}{dot}{ending}")));
    let mut paths = names.map(|name| folder.join(name));
    let is_free = |path: &PathBuf| !path.exists() && !taken.contains(path);
    paths.find(is_free).expect("there is no last number")
}

/// Whether a file can be made in `folder`. Asking for its permissions doesn't say it on
/// every system, so one is made.
fn can_write(folder: &Path) -> bool {
    let probe = folder.join(format!(".lamhix-{}", std::process::id()));
    let made = std::fs::File::create_new(&probe).is_ok();
    if made {
        let _ = std::fs::remove_file(probe);
    }
    made
}

/// Whether this needs FFmpeg. macOS reads the photos of iPhones itself.
pub fn needs_ffmpeg(source: &Path, wish: Wish) -> bool {
    let own = ending(source);
    match kind(source) {
        Some(Kind::Video | Kind::Sound) => true,
        Some(Kind::Picture) => {
            let to = wish.target.ending(source);
            let foreign = |ending: &str| match ending {
                "heic" | "heif" => !cfg!(target_os = "macos"),
                ending => ending == "avif",
            };
            foreign(&own)
                || ["webp", "avif", "mp4", "webm"].contains(&to.as_str())
                    && wish.target != Target::NoDetails
                || own == "gif" && wish.target == Target::Smaller
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_ask_for_it_in_many_ways() {
        let wish = |target, limit| Some(Wish { target, limit });
        for (text, wanted) in [
            ("to mp3", wish(Target::Mp3, None)),
            ("Convert to  JPG", wish(Target::Jpg, None)),
            ("to .png", wish(Target::Png, None)),
            ("to a gif", wish(Target::Gif, None)),
            ("to mp4 under 10 mb", wish(Target::Mp4, Some(10_000_000))),
            (
                "compress to under 500kb",
                wish(Target::Smaller, Some(500_000)),
            ),
            ("under 2.5 MB", wish(Target::Smaller, Some(2_500_000))),
            ("under 8", wish(Target::Smaller, Some(8_000_000))),
            ("merge pdfs", wish(Target::Merged, None)),
            ("split pdf", wish(Target::Pages, None)),
            ("word to pdf", wish(Target::Pdf, None)),
            ("pdf to jpg", wish(Target::Jpg, None)),
            ("remove location", wish(Target::NoDetails, None)),
            ("حول الى pdf", wish(Target::Pdf, None)),
            ("to do", None),
            ("to", None),
            ("mp3", None),
            ("under", None),
            ("under 3 bytes", None),
            ("thunder 3", None),
            ("to london", None),
        ] {
            assert_eq!(parse(text), wanted, "{text}");
        }
    }

    #[test]
    fn a_word_is_enough_once_files_are_there() {
        let wish = |target, limit| Some(Wish { target, limit });
        assert_eq!(understood("mp3"), wish(Target::Mp3, None));
        assert_eq!(understood("to mp3"), wish(Target::Mp3, None));
        assert_eq!(understood("10 mb"), wish(Target::Smaller, Some(10_000_000)));
        assert_eq!(
            understood("mp4 under 10 mb"),
            wish(Target::Mp4, Some(10_000_000))
        );
        assert_eq!(understood("split"), wish(Target::Pages, None));
        assert_eq!(understood("1000"), None);
        assert_eq!(understood("m"), None);
    }

    #[test]
    fn it_is_offered_where_it_can_be_done() {
        let row = asked("to mp4 under 10 mb").unwrap();
        assert_eq!(row.title, "Convert to MP4, under 10 MB");
        assert_eq!(asked("to do list"), None);
        let file = |path: &str| {
            let item = Item::new(format!("file:{path}"), path, Action::Open(path.into()));
            action_for(&item).map(|(_, action)| action)
        };
        let convert = Action::Convert(vec!["a.png".into()], None);
        assert_eq!(file("a.png"), Some(convert));
        assert_eq!(file("a.exe"), None);
        let app = Item::new("app", "a.png", Action::Open("a.png".into()));
        assert_eq!(action_for(&app), None);
    }

    #[test]
    fn copied_files_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a b.png");
        std::fs::write(&file, "x").unwrap();
        let plain = file.display().to_string();
        assert_eq!(
            paths(&format!("{plain}\r\n/no/such/file\n")),
            [file.as_path()]
        );
        assert!(paths("just text").is_empty());
        if cfg!(unix) {
            let link = plain.replace(' ', "%20");
            let list = [plain];
            assert_eq!(uris(&list), format!("file://{link}\r\n"));
            assert_eq!(paths(&uris(&list)), [file.as_path()]);
            assert_eq!(paths(&format!("file://my-computer{link}")), [file]);
        }
        assert_eq!(decoded("%D9%85%zz"), None);
        assert_eq!(decoded("%D9%85.png").unwrap(), "م.png");
    }

    #[test]
    fn a_file_becomes_what_it_can() {
        let of = |names: &[&str]| {
            let files: Vec<PathBuf> = names.iter().map(PathBuf::from).collect();
            targets_of(&files)
        };
        assert_eq!(of(&["a.MP4"])[0], Target::Smaller);
        assert!(!of(&["a.mp4"]).contains(&Target::Mp4));
        assert_eq!(of(&["a.heic"])[0], Target::Jpg);
        assert!(!of(&["a.jpeg"]).contains(&Target::Jpg));
        // One of them is a JPG already: the other can still become one.
        assert!(of(&["a.jpg", "b.png"]).contains(&Target::Jpg));
        assert!(of(&["a.png", "b.jpg"]).contains(&Target::Jpg));
        assert!(!of(&["a.png", "b.mp4"]).contains(&Target::Webp));
        assert!(!of(&["a.pdf"]).contains(&Target::Merged));
        assert!(of(&["a.pdf"]).contains(&Target::Jpg));
        assert!(of(&["a.docx", "b.docx"]).contains(&Target::Pdf));
        assert!(!of(&["a.docx", "b.png"]).contains(&Target::Pdf));
        assert!(of(&["a.pdf", "b.pdf"]).contains(&Target::Merged));
        assert_eq!(of(&["a.xlsx"]), [Target::Csv, Target::Json]);
        assert_eq!(of(&["a.csv"]), [Target::Json]);
        assert!(of(&["a.exe"]).is_empty() && of(&[]).is_empty());
        for named in TARGETS {
            assert_eq!(named.target.title(), named.title);
        }
        // What has a button is never all or nothing.
        for name in [
            "a.png", "a.heic", "a.gif", "a.svg", "a.mp4", "a.webm", "a.mp3",
        ] {
            let kind = kind(Path::new(name));
            let shown = of(&[name]).into_iter().filter(|it| !it.is_rare(kind));
            assert!((3..=6).contains(&shown.count()), "{name}");
        }
    }

    #[test]
    fn its_own_kind_with_a_size_makes_it_smaller() {
        let files = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let wish = parse("to jpg under 1 mb").unwrap();
        let smaller = Wish {
            target: Target::Smaller,
            limit: Some(1_000_000),
        };
        assert_eq!(wish.of(&files(&["a.jpg"])), smaller);
        assert_eq!(wish.of(&files(&["a.JPEG", "b.jpg"])), smaller);
        assert_eq!(wish.of(&files(&["a.jpg", "b.png"])), wish);
        assert_eq!(wish.of(&files(&["a.png"])), wish);
        let plain = parse("to jpg").unwrap();
        assert_eq!(plain.of(&files(&["a.jpg"])), plain);
        assert!(plain.is_already(&files(&["a.jpg"])));
    }

    #[test]
    fn copies_get_free_names() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        for name in ["a.png", "a.bmp", "a.jpg", "one.pdf", "two.pdf"] {
            std::fs::write(path(name), "x").unwrap();
        }
        let names = |files: &[&str], target| {
            let files: Vec<PathBuf> = files.iter().map(|name| path(name)).collect();
            let jobs = jobs(&files, Wish::new(target), dir.path());
            let name = |job: &Job| job.copy.strip_prefix(dir.path()).unwrap().to_owned();
            let names = jobs.iter().map(name);
            names
                .map(|name| name.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(&["a.png", "a.bmp"], Target::Jpg),
            ["a 2.jpg", "a 3.jpg"]
        );
        assert_eq!(names(&["a.png"], Target::Smaller), ["a smaller.png"]);
        assert_eq!(names(&["a.bmp"], Target::Smaller), ["a smaller.jpg"]);
        assert_eq!(
            names(&["a.png", "a.bmp"], Target::Pdf),
            ["a and 1 more.pdf"]
        );
        assert_eq!(
            names(&["one.pdf", "two.pdf"], Target::Merged),
            ["one merged.pdf"]
        );
        assert_eq!(names(&["one.pdf"], Target::Pages), ["one pages"]);
        // Each document is a PDF of its own.
        assert_eq!(names(&["a.docx", "b.odt"], Target::Pdf), ["a.pdf", "b.pdf"]);
        // Nothing is left of the look whether it can be written to.
        assert_eq!(dir.path().read_dir().unwrap().count(), 5);
    }

    #[test]
    fn sizes_are_told_as_people_read_them() {
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(3_440_000), "3.4 MB");
        assert_eq!(size(2_000_000), "2 MB");
        assert_eq!(size(999_900), "1 MB");
        assert_eq!(size(48_600_000), "49 MB");
        assert_eq!(compared(100, 22).unwrap(), "78% smaller");
        assert_eq!(compared(1000, 3), Some("99% smaller".into()));
        assert_eq!(compared(100, 130).unwrap(), "30% larger");
        assert_eq!(compared(100, 300).unwrap(), "3 times as large");
        assert_eq!(compared(1000, 999), None);
    }
}
