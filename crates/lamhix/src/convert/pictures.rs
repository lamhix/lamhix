//! Pictures from one kind to another, without a program for it: PNG, JPG, BMP, TIFF, ICO,
//! what is read of WebP, GIF and drawings, and small ones to show.

use std::io::Cursor;
use std::path::Path;
use std::sync::Arc;

use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::metadata::Orientation;
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader,
    RgbImage, RgbaImage,
};
use jpeg_encoder::SamplingFactor;
use lamhix_core::convert::pdf::{Picture, Pixels};
use lamhix_core::convert::{self, Target, Wish};

const UNREADABLE: &str = "It can't be read. It may be damaged.";
/// What a drawing is made as large as, along its longer side.
const DRAWING: f32 = 2048.;
/// The most colours of a small PNG.
const COLOURS: usize = 256;
/// Fewer points than this along the longer side are no picture any more.
const SMALLEST: u32 = 160;

/// A picture, the right way up, with the meaning of its colours.
struct Open {
    image: DynamicImage,
    profile: Option<Vec<u8>>,
}

fn open(path: &Path) -> Result<Open, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("It can't be read: {err}"))?;
    if convert::ending(path) == "svg" {
        return drawing(&bytes, DRAWING);
    }
    let read = || -> image::ImageResult<Open> {
        let mut reader = ImageReader::new(Cursor::new(&bytes)).with_guessed_format()?;
        // One that says it is gigantic must not take all the memory.
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(2 << 30);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let profile = decoder.icc_profile().unwrap_or_default();
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(turned);
        Ok(Open { image, profile })
    };
    read().map_err(|err| {
        log::warn!("{}: {err}", path.display());
        UNREADABLE.to_string()
    })
}

/// A drawing, as large as `side` along its longer side.
fn drawing(bytes: &[u8], side: f32) -> Result<Open, String> {
    use resvg::{tiny_skia, usvg};
    let draw = || {
        let fonts = usvg::FontdbResolver::system();
        let resolvers = usvg::Resolvers {
            font: &fonts,
            ..usvg::Resolvers::default()
        };
        let tree = usvg::Tree::from_data(bytes, &usvg::Options::default(), &resolvers).ok()?;
        let own = tree.size();
        let scale = side / own.width().max(own.height());
        let size = own.to_int_size().scale_by(scale)?;
        let mut pixels = tiny_skia::Pixmap::new(size.width(), size.height())?;
        let scale = tiny_skia::Transform::from_scale(
            size.width() as f32 / own.width(),
            size.height() as f32 / own.height(),
        );
        resvg::render(&tree, scale, &mut pixels.as_mut());
        let plain = pixels.pixels().iter().flat_map(|pixel| {
            let pixel = pixel.demultiply();
            [pixel.red(), pixel.green(), pixel.blue(), pixel.alpha()]
        });
        RgbaImage::from_raw(size.width(), size.height(), plain.collect())
    };
    let image = draw().ok_or(UNREADABLE)?.into();
    Ok(Open {
        image,
        profile: None,
    })
}

/// Without transparency: what can be seen through is white.
fn on_white(image: &DynamicImage) -> RgbImage {
    if !image.color().has_alpha() {
        return image.to_rgb8();
    }
    let image = image.to_rgba8();
    RgbImage::from_fn(image.width(), image.height(), |x, y| {
        let [r, g, b, a] = image.get_pixel(x, y).0;
        let a = u32::from(a);
        let mix = |c: u8| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
        image::Rgb([mix(r), mix(g), mix(b)])
    })
}

/// Make `copy` from `source`.
pub fn convert(source: &Path, wish: Wish, copy: &Path) -> Result<(), String> {
    let mut open = open(source)?;
    let ending = wish.target.ending(source);
    if let Some(limit) = wish.limit {
        return fit(open, &ending, limit, copy);
    }
    let smaller = wish.target == Target::Smaller;
    let bytes = match &*ending {
        "jpg" | "jpeg" => jpg(&open, if smaller { 72 } else { 90 }),
        "png" if smaller => few_colours(&open),
        "ico" => {
            // Windows shows none that is larger.
            if open.image.width().max(open.image.height()) > 256 {
                open.image = open.image.thumbnail(256, 256);
            }
            plain(&open, ImageFormat::Ico)
        }
        "png" => png(&open),
        "bmp" => plain(&open, ImageFormat::Bmp),
        "tiff" | "tif" => plain(&open, ImageFormat::Tiff),
        _ => Err("Pictures can't become that.".into()),
    }?;
    write(copy, &bytes)
}

/// Write a picture that was made here.
pub fn save(image: DynamicImage, ending: &str, copy: &Path) -> Result<(), String> {
    let open = Open {
        image,
        profile: None,
    };
    let bytes = match ending {
        "jpg" => jpg(&open, 90)?,
        _ => png(&open)?,
    };
    write(copy, &bytes)
}

fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|err| format!("The copy can't be written: {err}"))
}

/// Under `limit` bytes: first with fewer details, then with fewer points.
fn fit(mut open: Open, ending: &str, limit: u64, copy: &Path) -> Result<(), String> {
    let is_jpg = ["jpg", "jpeg"].contains(&ending);
    if !is_jpg && ending != "png" {
        return Err("This kind can't be made to fit a size. JPG can.".into());
    }
    let make = |open: &Open, quality: u8| match is_jpg {
        true => jpg(open, quality),
        false => few_colours(open),
    };
    let fits = |bytes: &Vec<u8>| bytes.len() as u64 <= limit;
    if !is_jpg {
        let whole = png(&open)?;
        if fits(&whole) {
            return write(copy, &whole);
        }
    }
    loop {
        let best = make(&open, 90)?;
        if fits(&best) {
            return write(copy, &best);
        }
        // The best that fits, but none so bad that fewer points look better.
        if is_jpg {
            let (mut low, mut high) = (50, 90);
            let mut found = None;
            while low < high {
                let middle = (low + high) / 2;
                let bytes = make(&open, middle)?;
                if fits(&bytes) {
                    low = middle + 1;
                    found = Some(bytes);
                } else {
                    high = middle;
                }
            }
            if let Some(found) = found {
                return write(copy, &found);
            }
        }
        let (width, height) = (open.image.width(), open.image.height());
        if width.max(height) <= SMALLEST {
            return Err("It can't be made that small.".into());
        }
        let part = (limit as f64 / best.len() as f64).sqrt().clamp(0.5, 0.85);
        let less = |side: u32| ((f64::from(side) * part) as u32).max(1);
        open.image = open.image.resize(
            less(width).max(SMALLEST),
            less(height).max(SMALLEST),
            image::imageops::FilterType::Lanczos3,
        );
    }
}

fn jpg(open: &Open, quality: u8) -> Result<Vec<u8>, String> {
    let image = on_white(&open.image);
    let sides = |side: u32| u16::try_from(side).map_err(|_| "It is too large for a JPG.");
    let (width, height) = (sides(image.width())?, sides(image.height())?);
    let mut bytes = Vec::new();
    let mut encoder = jpeg_encoder::Encoder::new(&mut bytes, quality);
    encoder.set_progressive(true);
    encoder.set_optimized_huffman_tables(true);
    encoder.set_sampling_factor(match quality >= 90 {
        true => SamplingFactor::F_1_1,
        false => SamplingFactor::F_2_2,
    });
    if let Some(profile) = &open.profile {
        let _ = encoder.add_icc_profile(profile);
    }
    let color = jpeg_encoder::ColorType::Rgb;
    encoder
        .encode(&image, width, height, color)
        .map_err(|err| format!("The JPG can't be made: {err}"))?;
    Ok(bytes)
}

fn png(open: &Open) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder =
        PngEncoder::new_with_quality(&mut bytes, CompressionType::Default, FilterType::Adaptive);
    if let Some(profile) = &open.profile {
        let _ = encoder.set_icc_profile(profile.clone());
    }
    let written = open.image.write_with_encoder(encoder);
    written.map_err(|err| format!("The PNG can't be made: {err}"))?;
    Ok(bytes)
}

fn plain(open: &Open, format: ImageFormat) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let image = match format {
        ImageFormat::Ico => open.image.to_rgba8().into(),
        ImageFormat::Bmp if open.image.color().has_alpha() => open.image.to_rgba8().into(),
        ImageFormat::Bmp => open.image.to_rgb8().into(),
        _ => open.image.clone(),
    };
    let image: DynamicImage = image;
    let written = image.write_to(&mut Cursor::new(&mut bytes), format);
    written.map_err(|err| format!("The copy can't be made: {err}"))?;
    Ok(bytes)
}

/// A PNG of at most [`COLOURS`] colours: a third of the size, and hard to tell apart.
fn few_colours(open: &Open) -> Result<Vec<u8>, String> {
    let image = open.image.to_rgba8();
    let (width, height) = image.dimensions();
    let mut own = std::collections::HashSet::new();
    let few = image
        .pixels()
        .all(|pixel| own.len() <= COLOURS && (own.insert(pixel.0) || own.len() <= COLOURS))
        && own.len() <= COLOURS;
    let (palette, points, flat) = if few {
        // It has no more than that: nothing is lost.
        let palette: Vec<[u8; 4]> = own.into_iter().collect();
        let at: std::collections::HashMap<_, _> = palette.iter().zip(0u8..=255).collect();
        let points: Vec<u8> = image.pixels().map(|pixel| at[&pixel.0]).collect();
        (palette, points, None)
    } else {
        // A sample is enough to find them by.
        let step = (width * height / 100_000).clamp(1, 30);
        let quant = color_quant::NeuQuant::new(step as i32, COLOURS, &image);
        let map = quant.color_map_rgba();
        let palette = map.as_chunks::<4>().0.to_vec();
        let points = spread(&image, &palette, |colour| quant.index_of(colour));
        let nearest = |pixel: &image::Rgba<u8>| quant.index_of(&pixel.0) as u8;
        let flat: Vec<u8> = image.pixels().map(nearest).collect();
        (palette, points, Some(flat))
    };
    let smooth = indexed(width, height, &palette, &points)?;
    let Some(flat) = flat else {
        return Ok(smooth);
    };
    // Much smaller without the dots that make a sky smooth: then it has little of one.
    let flat = indexed(width, height, &palette, &flat)?;
    Ok(match flat.len() * 3 < smooth.len() * 2 {
        true => flat,
        false => smooth,
    })
}

/// A PNG whose points are places in `palette`.
fn indexed(width: u32, height: u32, palette: &[[u8; 4]], points: &[u8]) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    let rgb: Vec<u8> = palette.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    encoder.set_palette(rgb);
    if palette.iter().any(|colour| colour[3] < 255) {
        encoder.set_trns(palette.iter().map(|colour| colour[3]).collect::<Vec<_>>());
    }
    encoder.set_compression(png::Compression::High);
    // Neighbours in a palette have nothing in common.
    encoder.set_filter(png::Filter::NoFilter);
    let failed = |err: png::EncodingError| format!("The PNG can't be made: {err}");
    let mut writer = encoder.write_header().map_err(failed)?;
    writer.write_image_data(points).map_err(failed)?;
    writer.finish().map_err(failed)?;
    Ok(bytes)
}

/// The nearest colour for each point. What it is off by goes to its neighbours (Floyd and
/// Steinberg), so that a sky has no steps.
fn spread(image: &RgbaImage, palette: &[[u8; 4]], nearest: impl Fn(&[u8]) -> usize) -> Vec<u8> {
    let width = image.width() as usize;
    let mut points = Vec::with_capacity(image.len() / 4);
    // One more on each side, so that the first and the last have neighbours.
    let mut this = vec![[0i32; 4]; width + 2];
    let mut next = this.clone();
    for row in image.rows() {
        for (x, pixel) in row.enumerate() {
            let own = pixel.0;
            // Sixteenths; not all of it, which would show as noise.
            let wanted: [i32; 4] = std::array::from_fn(|c| {
                (i32::from(own[c]) + this[x + 1][c] * 3 / 64).clamp(0, 255)
            });
            let colour = match own[3] {
                0 => [0; 4],
                255 => [wanted[0], wanted[1], wanted[2], 255].map(|c| c as u8),
                _ => wanted.map(|c| c as u8),
            };
            let at = nearest(&colour);
            points.push(at as u8);
            for c in 0..4 {
                let off = i32::from(colour[c]) - i32::from(palette[at][c]);
                this[x + 2][c] += off * 7;
                next[x][c] += off * 3;
                next[x + 1][c] += off * 5;
                next[x + 2][c] += off;
            }
        }
        std::mem::swap(&mut this, &mut next);
        next.fill([0; 4]);
    }
    points
}

/// All of `sources` as one document.
pub fn to_pdf(sources: &[impl AsRef<Path>], copy: &Path) -> Result<(), String> {
    let pages = sources.iter().map(|source| page(source.as_ref()));
    write(copy, &convert::pdf::pictures(pages)?)
}

fn page(source: &Path) -> Result<Picture, String> {
    let named = |problem: String| {
        let name = source.file_name().unwrap_or_default();
        format!("{}: {problem}", name.to_string_lossy())
    };
    if ["jpg", "jpeg", "jfif"].contains(&&*convert::ending(source))
        && let Some(page) = as_it_is(source)
    {
        return Ok(page);
    }
    let open = open(source).map_err(named)?;
    let (width, height) = (open.image.width(), open.image.height());
    // A photo stays small as a JPG; a screenshot is small, and sharper, without that.
    let bytes = jpg(&open, 90).map_err(named)?;
    let pixels = if bytes.len() < (width * height / 4) as usize {
        Pixels::Rgb(on_white(&open.image).into_raw())
    } else {
        Pixels::Jpeg(bytes, 3)
    };
    Ok(Picture {
        width,
        height,
        pixels,
    })
}

/// A photo that needs no turning goes into the document untouched.
fn as_it_is(source: &Path) -> Option<Picture> {
    let bytes = std::fs::read(source).ok()?;
    let reader = ImageReader::with_format(Cursor::new(&bytes), ImageFormat::Jpeg);
    let mut decoder = reader.into_decoder().ok()?;
    let upright = decoder.orientation().ok()? == Orientation::NoTransforms;
    let colours = match decoder.original_color_type() {
        ExtendedColorType::L8 => 1,
        ExtendedColorType::Rgb8 => 3,
        _ => return None,
    };
    let (width, height) = decoder.dimensions();
    drop(decoder);
    let (bytes, _) = convert::details::strip(&bytes)?;
    upright.then_some(Picture {
        width,
        height,
        pixels: Pixels::Jpeg(bytes, colours),
    })
}

/// The same for the bytes of one.
pub fn small_of(
    bytes: &[u8],
    width: u32,
    height: u32,
) -> Option<(Arc<gpui::RenderImage>, (u32, u32))> {
    let image = image::load_from_memory(bytes).ok()?;
    let size = (image.width(), image.height());
    Some((for_gpui(image.thumbnail(width, height).to_rgba8()), size))
}

/// How a picture looks, no larger than `width` by `height`, and its real size.
pub fn small(path: &Path, width: u32, height: u32) -> Option<(Arc<gpui::RenderImage>, (u32, u32))> {
    let image = match convert::ending(path) == "svg" {
        true => drawing(&std::fs::read(path).ok()?, width.max(height) as f32).ok()?,
        false => open(path).ok()?,
    }
    .image;
    let size = (image.width(), image.height());
    let small = match size.0 > width || size.1 > height {
        true => image.thumbnail(width, height),
        false => image,
    };
    Some((for_gpui(small.to_rgba8()), size))
}

fn for_gpui(mut image: RgbaImage) -> Arc<gpui::RenderImage> {
    // It wants blue first.
    image.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Arc::new(gpui::RenderImage::new([image::Frame::new(image)]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sky with a sun, and nothing behind it on the right.
    fn picture(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| {
            let sun = (x as i32 - 60).pow(2) + (y as i32 - 60).pow(2) < 900;
            let part = |at: u32, of: u32| (at * 255 / of) as u8;
            let clear = if x + 20 > width { 0 } else { 255 };
            // As from a camera: no two points quite the same.
            let grain = (x * 7919 + y * 104_729 + x * y * 31) % 7;
            match sun {
                true => image::Rgba([250, 220, 90, 255]),
                false => image::Rgba([
                    part(y, height).saturating_add(grain as u8),
                    part(x, width).saturating_add((grain * 3 % 7) as u8),
                    226 + grain as u8,
                    clear,
                ]),
            }
        })
    }

    fn off(a: &RgbImage, b: &RgbImage) -> f64 {
        assert_eq!(a.dimensions(), b.dimensions());
        let sum: u64 = a
            .iter()
            .zip(b.iter())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum();
        sum as f64 / a.len() as f64
    }

    #[test]
    fn pictures_become_other_kinds() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("sky.png");
        picture(400, 300).save(&source).unwrap();
        let before = on_white(&image::open(&source).unwrap());
        for target in [Target::Jpg, Target::Bmp, Target::Tiff, Target::Smaller] {
            let copy = dir.path().join(format!("copy.{}", target.ending(&source)));
            convert(&source, Wish::new(target), &copy).unwrap();
            let after = on_white(&image::open(&copy).unwrap());
            let off = off(&before, &after);
            assert!(off < 4., "{target:?} is off by {off}");
        }
        let small = dir.path().join("copy.png").metadata().unwrap().len();
        let large = source.metadata().unwrap().len();
        assert!(small < large * 6 / 10, "{small} of {large}");
        let icon = dir.path().join("copy.ico");
        convert(&source, Wish::new(Target::Ico), &icon).unwrap();
        let bytes = std::fs::read(&icon).unwrap();
        // One picture, 256 (which it calls 0) by 192.
        assert_eq!(bytes[..8], [0, 0, 1, 0, 1, 0, 0, 192]);
        let broken = dir.path().join("broken.png");
        std::fs::write(&broken, "no picture").unwrap();
        assert!(convert(&broken, Wish::new(Target::Jpg), &icon).is_err());
    }

    #[test]
    fn a_picture_fits_a_size() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("noise.png");
        // Nothing is harder to make small.
        let mut seed = 7u32;
        let noise = RgbImage::from_fn(600, 400, |_, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgb([(seed >> 24) as u8, (seed >> 16) as u8, (seed >> 8) as u8])
        });
        noise.save(&source).unwrap();
        for (target, limit) in [
            (Target::Jpg, 150_000),
            (Target::Jpg, 20_000),
            (Target::Smaller, 100_000),
        ] {
            let copy = dir.path().join("copy");
            let wish = Wish {
                target,
                limit: Some(limit),
            };
            convert(&source, wish, &copy).unwrap();
            let size = copy.metadata().unwrap().len();
            assert!(size <= limit && size > limit / 4, "{size} of {limit}");
        }
    }

    #[test]
    fn drawings_and_photos_become_pages() {
        let dir = tempfile::tempdir().unwrap();
        let path = |name: &str| dir.path().join(name);
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10">
            <rect width="10" height="10" fill="#ff0000"/></svg>"##;
        std::fs::write(path("a.svg"), svg).unwrap();
        convert(&path("a.svg"), Wish::new(Target::Png), &path("a.png")).unwrap();
        let drawn = image::open(path("a.png")).unwrap().to_rgba8();
        assert_eq!(drawn.dimensions(), (2048, 1024));
        assert_eq!(drawn.get_pixel(5, 5).0, [255, 0, 0, 255]);
        assert_eq!(drawn.get_pixel(2000, 5).0[3], 0);
        convert(&path("a.png"), Wish::new(Target::Jpg), &path("b.jpg")).unwrap();
        to_pdf(&[path("a.svg"), path("b.jpg")], &path("c.pdf")).unwrap();
        let made = std::fs::read(path("c.pdf")).unwrap();
        assert!(made.starts_with(b"%PDF"));
        assert_eq!(convert::pdf::split(&made).unwrap().len(), 2);
        let (_, size) = small(&path("b.jpg"), 100, 100).unwrap();
        assert_eq!(size, (2048, 1024));
    }
}
