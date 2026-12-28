//! The pages of a PDF as pictures.

use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings, render};
use image::{DynamicImage, RgbImage};
use lamhix_core::convert::Target;

use super::pictures;

/// Points to the inch: sharp on a screen and good on paper.
const SHARP: f32 = 200.;
/// A page that says it is gigantic isn't drawn larger.
const LARGEST: f32 = 6000.;

fn open(path: &Path) -> Result<Pdf, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("It can't be read: {err}"))?;
    Pdf::new(bytes).map_err(|err| match err {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => {
            "It is closed with a password.".to_string()
        }
        err => {
            log::warn!("could not read the PDF: {err}");
            "It can't be read. It may be damaged.".to_string()
        }
    })
}

/// One page, `scale` times as large as it is on paper with 72 points to the inch.
fn drawn<'a>(page: &'a Page<'a>, cache: &RenderCache<'a>, scale: f32) -> Option<DynamicImage> {
    let scale = PixmapSettings {
        x_scale: scale,
        y_scale: scale,
        bg_color: WHITE,
    };
    let settings = (InterpreterSettings::default(), RenderSettings::default());
    let drawn = render(page, cache, &settings.0, &settings.1, &scale);
    let (width, height) = (drawn.width().into(), drawn.height().into());
    let points = drawn
        .data()
        .iter()
        .flat_map(|point| [point.r, point.g, point.b]);
    Some(RgbImage::from_raw(width, height, points.collect())?.into())
}

fn longest(page: &Page) -> f32 {
    let (width, height) = page.render_dimensions();
    width.max(height).max(1.)
}

/// Make a picture of each page: `copy` itself for one, else a folder with that name.
/// `told` hears how far it is.
pub fn convert(
    source: &Path,
    target: Target,
    copy: &Path,
    told: impl Fn(f32) + Sync,
) -> Result<(), String> {
    let pdf = open(source)?;
    let pages = pdf.pages();
    let count = pages.len();
    if count == 0 {
        return Err("There are no pages in it.".into());
    }
    let ending = target.ending(source);
    let alone = count == 1;
    if !alone {
        std::fs::create_dir(copy).map_err(|err| format!("The copies can't be written: {err}"))?;
    }
    // "01", so that they stay in order.
    let digits = count.to_string().len();
    let (next, over) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let problem: Mutex<Option<String>> = Mutex::new(None);
    let work = || {
        let cache = RenderCache::new();
        loop {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(page) = pages.get(at) else { return };
            if problem.lock().unwrap().is_some() {
                return;
            }
            let path = match alone {
                true => copy.to_path_buf(),
                false => copy.join(format!("Page {:0digits$}.{ending}", at + 1)),
            };
            let scale = (SHARP / 72.).min(LARGEST / longest(page));
            let done = drawn(page, &cache, scale)
                .ok_or_else(|| format!("Page {} can't be drawn.", at + 1))
                .and_then(|image| pictures::save(image, &ending, &path));
            if let Err(err) = done {
                *problem.lock().unwrap() = Some(err);
                return;
            }
            told((over.fetch_add(1, Ordering::Relaxed) + 1) as f32 / count as f32);
        }
    };
    let processors = std::thread::available_parallelism().map_or(2, |count| count.get());
    std::thread::scope(|scope| {
        for _ in 0..(processors / 2).clamp(1, 6).min(count) {
            scope.spawn(work);
        }
    });
    match problem.into_inner().unwrap() {
        Some(problem) => Err(problem),
        None => Ok(()),
    }
}

/// How the first page looks, no larger than this.
pub fn first(source: &Path, copy: &Path, width: f32, height: f32) -> Result<(), String> {
    let pdf = open(source)?;
    let page = pdf.pages().first().ok_or("There are no pages in it.")?;
    let (own_width, own_height) = page.render_dimensions();
    let scale = (width / own_width.max(1.)).min(height / own_height.max(1.));
    let image = drawn(page, &RenderCache::new(), scale).ok_or("It can't be drawn.")?;
    pictures::save(image, "png", copy)
}
