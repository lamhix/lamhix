//! App icons, loaded after the app list so the launcher never waits on them.
//!
//! Pixel icons (Windows) are cached on disk: extracting one through the shell can take tens
//! of milliseconds, reading it back takes microseconds.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use crate::apps::AppEntry;

/// An app icon, ready to hand to a renderer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Icon {
    /// Raw pixels, rows top to bottom, BGRA byte order.
    Bgra {
        width: u32,
        height: u32,
        pixels: Vec<u8>,
        premultiplied: bool,
    },
    /// An image file (PNG or SVG) the renderer can load itself.
    File(PathBuf),
}

/// Where cached icons live.
pub fn default_cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("lamhix").join("icons"))
}

/// Icons for `apps`, same order, `None` where none was found. Reads `cache_dir` first and
/// fills it with anything it had to extract. Slow on a cold cache: run it off the UI thread.
/// `size` is the wanted edge in pixels.
pub fn load_icons(apps: &[AppEntry], size: u32, cache_dir: Option<&Path>) -> Vec<Option<Icon>> {
    let mut icons: Vec<Option<Icon>> = apps
        .iter()
        .map(|app| cache_dir.and_then(|dir| read_cached(&cache_file(dir, app, size))))
        .collect();
    let missing: Vec<usize> = (0..apps.len()).filter(|&i| icons[i].is_none()).collect();
    if missing.is_empty() {
        return icons;
    }
    let wanted: Vec<AppEntry> = missing.iter().map(|&i| apps[i].clone()).collect();
    let loaded = platform_load_icons(&wanted, size);
    for (i, icon) in missing.into_iter().zip(loaded) {
        if let (Some(dir), Some(icon @ Icon::Bgra { .. })) = (cache_dir, &icon)
            && let Err(err) = write_cached(&cache_file(dir, &apps[i], size), icon)
        {
            log::debug!("could not cache icon for {}: {err}", apps[i].name);
        }
        icons[i] = icon;
    }
    icons
}

fn cache_file(dir: &Path, app: &AppEntry, size: u32) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    app.id.hash(&mut hasher);
    dir.join(format!("{:016x}-{size}.bgra", hasher.finish()))
}

/// Format: width u32 LE, height u32 LE, premultiplied u8, then pixels.
fn write_cached(path: &Path, icon: &Icon) -> std::io::Result<()> {
    let Icon::Bgra {
        width,
        height,
        pixels,
        premultiplied,
    } = icon
    else {
        return Ok(());
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut bytes = Vec::with_capacity(9 + pixels.len());
    bytes.extend_from_slice(&width.to_le_bytes());
    bytes.extend_from_slice(&height.to_le_bytes());
    bytes.push(*premultiplied as u8);
    bytes.extend_from_slice(pixels);
    std::fs::write(path, bytes)
}

fn read_cached(path: &Path) -> Option<Icon> {
    let bytes = std::fs::read(path).ok()?;
    let width = u32::from_le_bytes(bytes.get(0..4)?.try_into().ok()?);
    let height = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?);
    let premultiplied = *bytes.get(8)? != 0;
    let pixels = bytes.get(9..)?.to_vec();
    (pixels.len() == (width * height * 4) as usize).then_some(Icon::Bgra {
        width,
        height,
        pixels,
        premultiplied,
    })
}

/// Shell icon extraction is slow per call but scales across threads (one COM apartment each).
#[cfg(target_os = "windows")]
fn platform_load_icons(apps: &[AppEntry], size: u32) -> Vec<Option<Icon>> {
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, 8);
    let chunk = apps.len().div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        let workers: Vec<_> = apps
            .chunks(chunk)
            .map(|part| scope.spawn(move || crate::win::load_icons(part, size)))
            .collect();
        workers
            .into_iter()
            .flat_map(|w| w.join().unwrap_or_default())
            .collect()
    })
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_load_icons(apps: &[AppEntry], size: u32) -> Vec<Option<Icon>> {
    apps.iter()
        .map(|app| {
            let name = app.icon.as_deref()?;
            // `Icon=` may be an absolute path instead of a theme name.
            let path = Path::new(name);
            if path.is_absolute() {
                return path.exists().then(|| Icon::File(path.to_path_buf()));
            }
            freedesktop_icons::lookup(name)
                .with_size(size as u16)
                .with_cache()
                .find()
                .map(Icon::File)
        })
        .collect()
}

/// macOS icons need AppKit (`NSWorkspace iconForFile:`); not wired up yet.
#[cfg(target_os = "macos")]
fn platform_load_icons(apps: &[AppEntry], _size: u32) -> Vec<Option<Icon>> {
    vec![None; apps.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_icons_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub").join("x.bgra");
        let icon = Icon::Bgra {
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8],
            premultiplied: true,
        };
        write_cached(&path, &icon).unwrap();
        assert_eq!(read_cached(&path), Some(icon));
    }

    #[test]
    fn truncated_cache_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.bgra");
        std::fs::write(&path, [2, 0, 0, 0, 2, 0, 0, 0, 1, 9, 9]).unwrap();
        assert_eq!(read_cached(&path), None);
    }
}
