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

/// macOS: the bundle's `.icns` (named in `Info.plist`), decoded in pure Rust.
#[cfg(target_os = "macos")]
fn platform_load_icons(apps: &[AppEntry], size: u32) -> Vec<Option<Icon>> {
    apps.iter()
        .map(|app| match &app.launch {
            crate::apps::Launch::Open(bundle) => mac_bundle_icon(bundle, size),
            crate::apps::Launch::Exec { .. } => None,
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn mac_bundle_icon(bundle: &Path, size: u32) -> Option<Icon> {
    let contents = bundle.join("Contents");
    let info = plist::Value::from_file(contents.join("Info.plist")).ok()?;
    let name = info
        .as_dictionary()
        .and_then(|d| d.get("CFBundleIconFile"))
        .and_then(|v| v.as_string())
        .unwrap_or("AppIcon");
    let mut file = contents.join("Resources").join(name);
    if file.extension().is_none() {
        file.set_extension("icns");
    }
    let reader = std::io::BufReader::new(std::fs::File::open(file).ok()?);
    let family = icns::IconFamily::read(reader).ok()?;
    // Smallest icon at least `size` wide, else the largest there is.
    let mut types = family.available_icons();
    types.sort_by_key(|t| t.pixel_width());
    let chosen = types
        .iter()
        .find(|t| t.pixel_width() >= size)
        .or(types.last())?;
    let image = family
        .get_icon_with_type(*chosen)
        .ok()?
        .convert_to(icns::PixelFormat::RGBA);
    let (width, height) = (image.width(), image.height());
    let (width, height, rgba) = downscale(width, height, image.into_data().into_vec(), size);
    let mut bgra = rgba;
    bgra.as_chunks_mut::<4>()
        .0
        .iter_mut()
        .for_each(|p| p.swap(0, 2));
    Some(Icon::Bgra {
        width,
        height,
        pixels: bgra,
        premultiplied: false,
    })
}

/// Box-filter `rgba` down by a whole factor until it is no wider than about `size`,
/// so a 1024px icon doesn't sit in memory to be drawn at 28px.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn downscale(width: u32, height: u32, rgba: Vec<u8>, size: u32) -> (u32, u32, Vec<u8>) {
    let factor = (width / size.max(1)).max(1);
    if factor == 1 || !width.is_multiple_of(factor) || !height.is_multiple_of(factor) {
        return (width, height, rgba);
    }
    let (w, h) = (width / factor, height / factor);
    let mut out = vec![0u8; (w * h * 4) as usize];
    let area = factor * factor;
    for y in 0..h {
        for x in 0..w {
            let mut sum = [0u32; 4];
            for dy in 0..factor {
                for dx in 0..factor {
                    let i = (((y * factor + dy) * width + x * factor + dx) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += rgba[i + c] as u32;
                    }
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                out[o + c] = (sum[c] / area) as u8;
            }
        }
    }
    (w, h, out)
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
    fn downscales_by_whole_factors() {
        // 4x2 image: left half white, right half black -> 2x1 at factor 2.
        let mut rgba = Vec::new();
        for _ in 0..2 {
            rgba.extend_from_slice(&[255, 255, 255, 255, 255, 255, 255, 255]);
            rgba.extend_from_slice(&[0, 0, 0, 255, 0, 0, 0, 255]);
        }
        let (w, h, out) = downscale(4, 2, rgba, 2);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, vec![255, 255, 255, 255, 0, 0, 0, 255]);
        // Already small enough: untouched.
        assert_eq!(downscale(2, 2, vec![0; 16], 64).0, 2);
    }

    #[test]
    fn truncated_cache_files_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.bgra");
        std::fs::write(&path, [2, 0, 0, 0, 2, 0, 0, 0, 1, 9, 9]).unwrap();
        assert_eq!(read_cached(&path), None);
    }
}
