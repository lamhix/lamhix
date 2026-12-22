//! Copied images: written to the clipboard history's folder as PNG with two small copies
//! (one for the preview, one for the row), and put back on the clipboard for pasting.
//! All of it is slow enough to stay off the UI thread.

use std::io::Cursor;
use std::path::Path;

use anyhow::{Context as _, bail};
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{DynamicImage, ImageFormat, ImageReader, RgbaImage};
use lamhix_core::clipboard::{ClipImage, fingerprint};

/// Larger images are left out of the history.
const MAX_PIXELS: u64 = 50_000_000;
/// The preview pane, at twice its size for sharp screens.
const PREVIEW: (u32, u32) = (800, 640);
const TILE: u32 = 96;

/// A copied image, not written yet.
pub struct Prepared {
    pub image: ClipImage,
    /// In the order of [`ClipImage::SIZES`].
    files: [Vec<u8>; 3],
}

impl Prepared {
    /// The whole image as PNG.
    pub fn into_png(self) -> Vec<u8> {
        let [png, ..] = self.files;
        png
    }

    /// Write it to `dir`.
    pub fn store(&self, dir: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(dir)?;
        for (ending, bytes) in ClipImage::SIZES.iter().zip(&self.files) {
            std::fs::write(dir.join(format!("{}{ending}", self.image.name)), bytes)?;
        }
        Ok(())
    }
}

/// Read a copied image. The same picture always gets the same name, whatever format an app
/// copied it in.
pub fn prepare(bytes: &[u8]) -> anyhow::Result<Prepared> {
    let image = decode(bytes)?;
    let (width, height) = image.dimensions();
    let name = fingerprint(&[&width.to_le_bytes(), &height.to_le_bytes(), image.as_raw()]);
    let png = encode(&image)?;
    let stored = ClipImage {
        name,
        width,
        height,
        bytes: png.len() as u64,
        ..ClipImage::default()
    };
    let image = DynamicImage::from(image);
    let small = |width, height| {
        // Never larger than the image itself.
        let fits = image.width() <= width && image.height() <= height;
        let small = if fits {
            image.to_rgba8()
        } else {
            image.thumbnail(width, height).to_rgba8()
        };
        encode(&small)
    };
    let files = [png, small(PREVIEW.0, PREVIEW.1)?, small(TILE, TILE)?];
    Ok(Prepared {
        image: stored,
        files,
    })
}

fn decode(bytes: &[u8]) -> anyhow::Result<RgbaImage> {
    let reader = || ImageReader::new(Cursor::new(bytes)).with_guessed_format();
    let (width, height) = reader()?.into_dimensions().context("not an image")?;
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        bail!("{width} x {height} is too large to keep");
    }
    let mut image = reader()?.decode()?.to_rgba8();
    // Some apps leave the transparency of a screenshot at nothing at all.
    if image.pixels().all(|pixel| pixel.0[3] == 0) {
        image.pixels_mut().for_each(|pixel| pixel.0[3] = 255);
    }
    Ok(image)
}

fn encode(image: &RgbaImage) -> anyhow::Result<Vec<u8>> {
    let mut png = Vec::new();
    let encoder =
        PngEncoder::new_with_quality(&mut png, CompressionType::Fast, FilterType::Adaptive);
    image.write_with_encoder(encoder)?;
    Ok(png)
}

/// An image from the history, ready for the clipboard.
pub struct Ready {
    png: Vec<u8>,
    /// The bitmap older Windows apps look for.
    #[cfg(target_os = "windows")]
    dib: Vec<u8>,
}

pub fn load(path: &Path) -> anyhow::Result<Ready> {
    let png = std::fs::read(path)?;
    #[cfg(target_os = "windows")]
    let dib = to_dib(&image::load_from_memory_with_format(&png, ImageFormat::Png)?.to_rgba8());
    #[cfg(not(target_os = "windows"))]
    let _ = ImageFormat::Png;
    Ok(Ready {
        png,
        #[cfg(target_os = "windows")]
        dib,
    })
}

pub fn copy(ready: Ready, cx: &mut gpui::App) {
    #[cfg(target_os = "windows")]
    {
        let _ = cx;
        crate::native::write_image(&ready.png, &ready.dib);
    }
    #[cfg(not(target_os = "windows"))]
    cx.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(
        gpui::ImageFormat::PNG,
        ready.png,
    )));
}

/// CF_DIB: a 40-byte header, then rows of BGR from the bottom up, each padded to 4 bytes.
/// It has no transparency, so that is drawn on white.
#[cfg(target_os = "windows")]
fn to_dib(image: &RgbaImage) -> Vec<u8> {
    let (width, height) = image.dimensions();
    let row = (width as usize * 3).next_multiple_of(4);
    let size = row * height as usize;
    let mut dib = Vec::with_capacity(40 + size);
    dib.extend(40u32.to_le_bytes());
    dib.extend(width.to_le_bytes());
    dib.extend(height.to_le_bytes());
    dib.extend(1u16.to_le_bytes()); // planes
    dib.extend(24u16.to_le_bytes()); // bits per pixel
    dib.extend(0u32.to_le_bytes()); // not compressed
    dib.extend((size as u32).to_le_bytes());
    dib.extend([0u8; 16]); // resolution and palette: none
    for y in (0..height).rev() {
        let start = dib.len();
        for x in 0..width {
            let [r, g, b, a] = image.get_pixel(x, y).0;
            let on_white = |c: u8| {
                let a = u32::from(a);
                ((u32::from(c) * a + 255 * (255 - a)) / 255) as u8
            };
            dib.extend([on_white(b), on_white(g), on_white(r)]);
        }
        dib.resize(start + row, 0);
    }
    dib
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture() -> RgbaImage {
        RgbaImage::from_fn(1000, 3, |x, y| {
            image::Rgba([(x % 256) as u8, y as u8 * 100, 7, 255])
        })
    }

    #[test]
    fn the_same_picture_has_one_name_in_any_format() {
        let dir = std::env::temp_dir().join(format!("lamhix-clip-images-{}", std::process::id()));
        let picture = picture();
        let mut bmp = Vec::new();
        DynamicImage::from(picture.clone())
            .to_rgb8()
            .write_to(&mut Cursor::new(&mut bmp), ImageFormat::Bmp)
            .unwrap();
        let store = |bytes: &[u8]| {
            let prepared = prepare(bytes).unwrap();
            prepared.store(&dir).unwrap();
            prepared.image
        };
        let from_bmp = store(&bmp);
        let from_png = store(&encode(&picture).unwrap());
        assert_eq!(from_bmp, from_png);
        assert_eq!((from_png.width, from_png.height), (1000, 3));
        let open =
            |ending: &str| image::open(dir.join(format!("{}{ending}", from_png.name))).unwrap();
        assert_eq!(open(".png").to_rgba8(), picture);
        assert_eq!(open("-preview.png").width(), PREVIEW.0);
        assert_eq!(open("-tile.png").width(), TILE);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn turns_down_what_is_not_an_image() {
        assert!(prepare(b"hello").is_err());
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn a_dib_is_upside_down_bgr_on_white() {
        let mut image = RgbaImage::from_pixel(1, 2, image::Rgba([1, 2, 3, 255]));
        image.put_pixel(0, 1, image::Rgba([0, 0, 0, 0]));
        let dib = to_dib(&image);
        assert_eq!(dib.len(), 40 + 8);
        assert_eq!(dib[40..], [255, 255, 255, 0, 3, 2, 1, 0]);
    }
}
