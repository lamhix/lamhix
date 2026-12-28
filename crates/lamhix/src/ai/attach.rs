//! The files that go with a question: read when it is asked, and the pictures that Lamhix
//! itself makes for one kept as long as their conversation.

use std::io::Cursor;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, bail};
use image::{DynamicImage, ImageFormat, ImageReader};
use lamhix_core::ai::Turn;
use lamhix_core::ai::files::{self, Content, Files};

/// Larger pictures are made smaller: no AI looks at more, and it takes longer to send.
const LONGEST_SIDE: u32 = 2000;

fn folder() -> Option<PathBuf> {
    lamhix_core::data_dir().map(|dir| dir.join("chat-files"))
}

/// Read the files of `turns`. One that is gone is left out; the AI is told so.
pub fn read(turns: &[Turn]) -> Result<Files, String> {
    let paths = turns.iter().flat_map(|turn| &turn.files);
    let mut read = Files::new();
    for path in paths.filter(|path| path.exists()) {
        if !read.contains_key(path) {
            read.insert(path.clone(), one(path)?);
        }
    }
    Ok(read)
}

/// Whether a file can go with a question, before anything is asked about it.
pub fn problem(path: &Path) -> Option<String> {
    let name = files::name(path);
    let Ok(about) = path.metadata() else {
        return Some(format!("{name} can't be read."));
    };
    if about.is_dir() {
        return Some(format!("{name} is a folder. Pick the files in it."));
    }
    if about.len() > files::MOST_BYTES {
        return Some(format!("{name} is too large to ask about."));
    }
    if files::is_picture(path) || files::is_pdf(path) {
        return None;
    }
    // The start of it says whether it is text.
    use std::io::Read as _;
    let mut start = Vec::new();
    let read = std::fs::File::open(path).and_then(|file| file.take(4096).read_to_end(&mut start));
    // It may end inside a letter.
    let is_text = !start.contains(&0)
        && match std::str::from_utf8(&start) {
            Ok(_) => true,
            Err(err) => err.error_len().is_none(),
        };
    (read.is_err() || !is_text)
        .then(|| format!("{name} can't be read. Pictures, PDFs and text files can."))
}

fn one(path: &Path) -> Result<Content, String> {
    if let Some(problem) = problem(path) {
        return Err(problem);
    }
    let name = files::name(path);
    let failed = |err: anyhow::Error| {
        log::warn!("could not read {name}: {err:#}");
        format!("{name} can't be read.")
    };
    let bytes = std::fs::read(path).map_err(|err| failed(err.into()))?;
    if files::is_picture(path) {
        let (kind, bytes) = picture(bytes).map_err(failed)?;
        return Ok(Content::Picture(kind, files::base64(&bytes)));
    }
    if files::is_pdf(path) {
        return Ok(Content::Pdf(files::base64(&bytes)));
    }
    let text = files::text(&bytes);
    text.map(Content::Text)
        .ok_or_else(|| format!("{name} can't be read. Pictures, PDFs and text files can."))
}

/// A picture as every AI takes it: as it is where it can be.
fn picture(bytes: Vec<u8>) -> anyhow::Result<(&'static str, Vec<u8>)> {
    let reader = || ImageReader::new(Cursor::new(&bytes)).with_guessed_format();
    let format = reader()?.format().context("not a picture")?;
    let (width, height) = reader()?.into_dimensions()?;
    if u64::from(width) * u64::from(height) > 100_000_000 {
        bail!("{width} x {height} is too large");
    }
    let kind = match format {
        ImageFormat::Png => Some("image/png"),
        ImageFormat::Jpeg => Some("image/jpeg"),
        ImageFormat::WebP => Some("image/webp"),
        _ => None,
    };
    if let Some(kind) = kind.filter(|_| width.max(height) <= LONGEST_SIDE) {
        return Ok((kind, bytes));
    }
    let whole = reader()?.decode()?;
    let small = match width.max(height) > LONGEST_SIDE {
        true => whole.resize(
            LONGEST_SIDE,
            LONGEST_SIDE,
            image::imageops::FilterType::Triangle,
        ),
        false => whole,
    };
    let mut out = Cursor::new(Vec::new());
    if format == ImageFormat::Jpeg {
        DynamicImage::from(small.to_rgb8()).write_to(&mut out, ImageFormat::Jpeg)?;
        return Ok(("image/jpeg", out.into_inner()));
    }
    small.write_to(&mut out, ImageFormat::Png)?;
    Ok(("image/png", out.into_inner()))
}

/// Keep a picture that is in no file: a part of the screen, or a copied one.
pub fn keep(png: &[u8], what: &str) -> anyhow::Result<PathBuf> {
    let folder = folder().context("no data folder")?;
    std::fs::create_dir_all(&folder)?;
    let number = lamhix_core::clipboard::fingerprint(&[png]);
    let start: String = number.chars().take(8).collect();
    let path = folder.join(format!("{what} {start}.png"));
    std::fs::write(&path, png)?;
    Ok(path)
}

/// Delete the kept pictures of `turns`. Files of the user stay, of course.
pub fn forget(turns: &[Turn]) {
    let Some(folder) = folder() else { return };
    for path in turns.iter().flat_map(|turn| &turn.files) {
        if path.parent() == Some(&folder) {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Delete the kept pictures that no conversation has any more.
pub fn tidy(kept: &[lamhix_core::ai::chats::Saved]) {
    let Some(files) = folder().and_then(|folder| folder.read_dir().ok()) else {
        return;
    };
    for file in files.flatten() {
        let path = file.path();
        let turns = kept.iter().flat_map(|saved| &saved.turns);
        if !turns.flat_map(|turn| &turn.files).any(|used| *used == path) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_for_the_ai() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        DynamicImage::new_rgb8(3000, 10)
            .save(path("wide.png"))
            .unwrap();
        DynamicImage::new_rgb8(10, 10)
            .save(path("small.bmp"))
            .unwrap();
        std::fs::write(path("notes.txt"), "hello").unwrap();
        std::fs::write(path("a.pdf"), "%PDF-1.4").unwrap();
        std::fs::write(path("a.zip"), b"PK\x03\x04\x00\x00").unwrap();
        // Three letters of two bytes each, cut in the middle by the first look.
        std::fs::write(path("long.txt"), format!("a{}", "é".repeat(4000))).unwrap();

        let names = ["wide.png", "small.bmp", "notes.txt", "a.pdf", "gone.txt"];
        let turn = Turn {
            files: names.iter().map(|name| path(name)).collect(),
            ..Turn::mine("?")
        };
        let read = read(&[turn]).unwrap();
        assert_eq!(read.len(), 4);
        for name in ["wide.png", "small.bmp"] {
            let Content::Picture("image/png", data) = &read[&path(name)] else {
                panic!("{name}");
            };
            let bytes = files::from_base64(data).unwrap();
            let picture = image::load_from_memory(&bytes).unwrap();
            assert!(picture.width() <= LONGEST_SIDE, "{name}");
        }
        assert_eq!(read[&path("notes.txt")], Content::Text("hello".into()));
        assert_eq!(problem(&path("long.txt")), None);
        assert!(problem(&path("a.zip")).unwrap().contains("Pictures"));
        assert!(problem(dir.path()).unwrap().contains("folder"));
        assert!(problem(&path("gone.txt")).is_some());
    }
}
