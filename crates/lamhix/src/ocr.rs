//! Text recognition with what the system has: Windows.Media.Ocr, and Vision on macOS. On
//! Linux it is Tesseract's, in [`linux_screen`](crate::linux_screen).
//! Nothing leaves the computer. Slow (tens to hundreds of milliseconds): off the UI thread.

/// The text in a picture of `width` x `height` BGRA pixels from a display with this `scale`.
#[cfg(target_os = "windows")]
pub fn read(pixels: &[u8], width: u32, height: u32, scale: f32) -> anyhow::Result<String> {
    use windows::Media::Ocr::OcrEngine;
    use windows::core::Interface as _;

    let available: Vec<(String, _)> = OcrEngine::AvailableRecognizerLanguages()?
        .into_iter()
        .filter_map(|language| Some((language.LanguageTag().ok()?.to_string(), language)))
        .collect();
    let tags: Vec<&str> = available.iter().map(|(tag, _)| tag.as_str()).collect();
    log::debug!("text recognition for: {}", tags.join(", "));
    let is_arabic = |tag: &str| tag == "ar" || tag.starts_with("ar-");
    // The other language: the user's own, then English, then whatever there is.
    let users = OcrEngine::TryCreateFromUserProfileLanguages()
        .ok()
        .filter(|engine| !engine.as_raw().is_null())
        .and_then(|engine| engine.RecognizerLanguage().ok()?.LanguageTag().ok())
        .map(|tag| tag.to_string())
        .filter(|tag| !is_arabic(tag));
    let other = available
        .iter()
        .filter(|(tag, _)| !is_arabic(tag))
        .min_by_key(|(tag, _)| (users.as_ref() != Some(tag), !tag.starts_with("en")));
    let arabic = available.iter().find(|(tag, _)| is_arabic(tag));
    anyhow::ensure!(
        arabic.is_some() || other.is_some(),
        "Windows has no text recognition installed. Add a language in Settings > Time & \
         language > Language & region."
    );

    let started = std::time::Instant::now();
    let zoom = zoom(
        width,
        height,
        scale,
        OcrEngine::MaxImageDimension()?,
        BORDER,
    );
    let picture = enlarged(pixels, width, height, zoom)?;
    let lines = |language: Option<&(String, windows::Globalization::Language)>| match language {
        Some((_, language)) => recognize(&picture, language),
        None => Ok(Vec::new()),
    };
    let (arabic, other) = std::thread::scope(|threads| {
        let arabic = threads.spawn(|| lines(arabic));
        let other = lines(other);
        (arabic.join().unwrap_or_else(|_| Ok(Vec::new())), other)
    });
    log::debug!("read at {zoom}x in {:?}", started.elapsed());
    Ok(lamhix_core::screen_text::compose(arabic?, other?))
}

/// An empty edge around the picture: letters that touch its side are read badly.
#[cfg(target_os = "windows")]
const BORDER: u32 = 16;

/// How much to enlarge the picture. Text on a screen is small for recognition made for
/// photos and scans: at three times the size, a ninth as many letters of 9 to 14 point text
/// were wrong. A large part of the screen gets less, to not take seconds.
#[cfg(not(target_os = "macos"))]
pub fn zoom(width: u32, height: u32, scale: f32, limit: u32, border: u32) -> f32 {
    const MOST_PIXELS: f32 = 9_000_000.;
    let most = (MOST_PIXELS / (width as f32 * height as f32)).sqrt();
    let fits = limit.saturating_sub(2 * border) as f32 / width.max(height) as f32;
    (3. / scale).min(most).max(1.).min(fits)
}

#[cfg(target_os = "windows")]
fn enlarged(
    pixels: &[u8],
    width: u32,
    height: u32,
    zoom: f32,
) -> anyhow::Result<windows::Graphics::Imaging::SoftwareBitmap> {
    use image::RgbaImage;
    use image::imageops::{self, FilterType};
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Security::Cryptography::CryptographicBuffer;

    // The channels stay in BGRA order; for resizing it makes no difference.
    let picture = RgbaImage::from_raw(width, height, pixels.to_vec())
        .ok_or_else(|| anyhow::anyhow!("no picture"))?;
    let size = |side: u32| ((side as f32 * zoom) as u32).max(1);
    let picture = imageops::resize(&picture, size(width), size(height), FilterType::CatmullRom);
    let background = *picture.get_pixel(0, 0);
    let mut framed = RgbaImage::from_pixel(
        picture.width() + 2 * BORDER,
        picture.height() + 2 * BORDER,
        background,
    );
    imageops::replace(&mut framed, &picture, BORDER.into(), BORDER.into());
    let buffer = CryptographicBuffer::CreateFromByteArray(framed.as_raw())?;
    Ok(SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Bgra8,
        framed.width() as i32,
        framed.height() as i32,
    )?)
}

#[cfg(target_os = "windows")]
fn recognize(
    picture: &windows::Graphics::Imaging::SoftwareBitmap,
    language: &windows::Globalization::Language,
) -> anyhow::Result<Vec<lamhix_core::screen_text::Line>> {
    use lamhix_core::screen_text::Word;

    let engine = windows::Media::Ocr::OcrEngine::TryCreateFromLanguage(language)?;
    let result = engine.RecognizeAsync(picture)?.join()?;
    let mut lines = Vec::new();
    for line in result.Lines()? {
        let mut words = Vec::new();
        for word in line.Words()? {
            let at = word.BoundingRect()?;
            words.push(Word {
                text: word.Text()?.to_string(),
                left: at.X,
                top: at.Y,
                width: at.Width,
                height: at.Height,
            });
        }
        lines.push(words);
    }
    Ok(lines)
}

/// The text in an image file, as Vision reads it (it knows about Arabic's direction itself).
#[cfg(target_os = "macos")]
pub fn read_file(path: &std::path::Path) -> anyhow::Result<String> {
    mac::read_file(path)
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;

    use crate::objc::{Id, Pool, class, items, responds, send, send2, string, text};

    #[link(name = "Vision", kind = "framework")]
    unsafe extern "C" {}

    pub fn read_file(path: &Path) -> anyhow::Result<String> {
        let _pool = Pool::new();
        // SAFETY: what is made there is gone before the pool is.
        unsafe { recognize(path) }
    }

    unsafe fn recognize(path: &Path) -> anyhow::Result<String> {
        // SAFETY: the methods exist since macOS 10.15 (GPUI needs that too), except the
        // ones checked for; a missing class is null, which answers null to everything.
        unsafe {
            let url = send(
                class(c"NSURL"),
                c"fileURLWithPath:",
                string(&path.to_string_lossy()) as usize,
            );
            let options = send(class(c"NSDictionary"), c"dictionary", 0);
            let handler = send(class(c"VNImageRequestHandler"), c"alloc", 0);
            let handler = send2(
                handler,
                c"initWithURL:options:",
                url as usize,
                options as usize,
            );
            let request = send(class(c"VNRecognizeTextRequest"), c"alloc", 0);
            let request = send(request, c"init", 0);
            anyhow::ensure!(
                !handler.is_null() && !request.is_null(),
                "no text recognition on this version of macOS"
            );
            // VNRequestTextRecognitionLevelAccurate.
            send(request, c"setRecognitionLevel:", 0);
            choose_languages(request);
            let requests = send(class(c"NSArray"), c"arrayWithObject:", request as usize);
            send2(handler, c"performRequests:error:", requests as usize, 0);
            let lines: Vec<String> = items(send(request, c"results", 0))
                .into_iter()
                .filter_map(|found| {
                    let best = items(send(found, c"topCandidates:", 1)).first().copied()?;
                    Some(text(send(best, c"string", 0)))
                })
                .collect();
            send(request, c"release", 0);
            send(handler, c"release", 0);
            Ok(lines.join("\n"))
        }
    }

    /// The user's languages that Vision reads, then English and Arabic. Newer systems also
    /// work out which one a text is in.
    unsafe fn choose_languages(request: Id) {
        // SAFETY: as in `recognize`; the array holds NSStrings.
        unsafe {
            if !responds(request, c"supportedRecognitionLanguagesAndReturnError:") {
                return;
            }
            let list = send(request, c"supportedRecognitionLanguagesAndReturnError:", 0);
            let supported: Vec<String> = items(list).into_iter().map(|s| text(s)).collect();
            let locale = class(c"NSLocale");
            let mut wanted: Vec<String> = items(send(locale, c"preferredLanguages", 0))
                .into_iter()
                .map(|s| text(s))
                .collect();
            wanted.extend(["en".into(), "ar".into()]);
            let start = |tag: &str| tag.split('-').next().unwrap_or_default().to_string();
            let mut chosen: Vec<&String> = Vec::new();
            for wanted in &wanted {
                let same = |tag: &&String| start(tag) == start(wanted);
                if let Some(tag) = supported.iter().find(same)
                    && !chosen.contains(&tag)
                {
                    chosen.push(tag);
                }
            }
            log::debug!("text recognition for: {chosen:?}");
            if chosen.is_empty() {
                return;
            }
            let languages = send(class(c"NSMutableArray"), c"array", 0);
            for tag in chosen {
                send(languages, c"addObject:", string(tag) as usize);
            }
            send(request, c"setRecognitionLanguages:", languages as usize);
            if responds(request, c"setAutomaticallyDetectsLanguage:") {
                send(request, c"setAutomaticallyDetectsLanguage:", 1);
            }
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::{BORDER, zoom as within};

    fn zoom(width: u32, height: u32, scale: f32, limit: u32) -> f32 {
        within(width, height, scale, limit, BORDER)
    }

    #[test]
    fn small_parts_are_enlarged_most() {
        assert_eq!(zoom(600, 200, 1., 10_000), 3.);
        assert_eq!(zoom(600, 200, 1.5, 10_000), 2.);
        let whole = zoom(1920, 1080, 1., 10_000);
        assert!((2. ..2.2).contains(&whole), "{whole}");
        let whole = zoom(3840, 2160, 2., 10_000);
        assert!((1. ..1.1).contains(&whole), "{whole}");
        // Older Windows takes 2600 pixels at most.
        assert!(zoom(3840, 2160, 2., 2600) * 3840. < 2600.);
    }
}
