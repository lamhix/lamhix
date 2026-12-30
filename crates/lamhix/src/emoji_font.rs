use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use gpui::{App, FontFallbacks, SharedString, TextStyleRefinement};

static FONT: &[u8] = include_bytes!("../resources/twemoji.ttf");
const FAMILY: &str = "Twemoji Mozilla";

const INTERFACE: [&str; 9] = [
    "IBM Plex Sans",
    "Lilex",
    "Helvetica",
    "Segoe UI",
    "Ubuntu",
    "Adwaita Sans",
    "Cantarell",
    "Noto Sans",
    "DejaVu Sans",
];

static USED: OnceLock<(SharedString, bool)> = OnceLock::new();

pub fn init(cx: &App) {
    let fonts = installed();
    let mut added = false;
    if fonts.is_empty() || fonts.contains(&false) {
        match cx.text_system().add_fonts(vec![FONT.into()]) {
            Ok(()) => added = true,
            Err(err) => log::warn!("adding the emoji font: {err:#}"),
        }
    }
    let names = cx.text_system().all_font_names();
    let family = INTERFACE
        .into_iter()
        .find(|family| names.iter().any(|name| name == family));
    log::info!("the font is {family:?}, with emoji from Lamhix: {added}");
    if let Some(family) = family {
        USED.set((family.into(), added)).ok();
    }
}

pub fn apply(text: &mut TextStyleRefinement) {
    if let Some((family, emoji)) = USED.get() {
        text.font_family = Some(family.clone());
        if *emoji {
            text.font_fallbacks = Some(FontFallbacks::from_fonts(vec![FAMILY.into()]));
        }
    }
}

fn installed() -> Vec<bool> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut folders: Vec<PathBuf> = [
        "/usr/share/fonts",
        "/usr/local/share/fonts",
        "/run/current-system/sw/share/X11/fonts",
    ]
    .map(PathBuf::from)
    .into();
    folders.extend(
        home.iter()
            .flat_map(|home| [home.join(".local/share/fonts"), home.join(".fonts")]),
    );
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                folders.push(path);
            } else if is_emoji_font(&path) {
                found.extend(File::open(&path).ok().and_then(drawable));
            }
        }
    }
    found
}

fn is_emoji_font(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let name = name.to_lowercase();
    name.ends_with(".ttf") && (name.contains("emoji") || name.contains("colr"))
}

fn drawable(mut font: impl Read + Seek) -> Option<bool> {
    let mut header = [0; 12];
    font.read_exact(&mut header).ok()?;
    let mut layers_at = None;
    for _ in 0..u16::from_be_bytes([header[4], header[5]]) {
        let mut table = [0; 16];
        font.read_exact(&mut table).ok()?;
        match &table[..4] {
            b"CBDT" | b"sbix" => return Some(true),
            b"COLR" => {
                layers_at = Some(u32::from_be_bytes([
                    table[8], table[9], table[10], table[11],
                ]));
            }
            _ => {}
        }
    }
    font.seek(SeekFrom::Start(layers_at?.into())).ok()?;
    let mut version = [0; 2];
    font.read_exact(&mut version).ok()?;
    Some(version == [0, 0])
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    fn font(table: &[u8; 4], version: u8) -> Cursor<Vec<u8>> {
        let mut bytes = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
        bytes.extend(table);
        bytes.extend([0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 2]);
        bytes.extend([0, version]);
        Cursor::new(bytes)
    }

    #[test]
    fn tells_which_emoji_fonts_work() {
        assert_eq!(drawable(Cursor::new(FONT)), Some(true));
        assert_eq!(drawable(font(b"CBDT", 0)), Some(true));
        assert_eq!(drawable(font(b"COLR", 0)), Some(true));
        assert_eq!(drawable(font(b"COLR", 1)), Some(false));
        assert_eq!(drawable(font(b"glyf", 0)), None);
        assert_eq!(drawable(Cursor::new(b"no".to_vec())), None);
        assert!(is_emoji_font(Path::new("/usr/share/fonts/Noto-COLRv1.ttf")));
        assert!(!is_emoji_font(Path::new("/usr/share/fonts/NotoSans.ttf")));
    }
}
