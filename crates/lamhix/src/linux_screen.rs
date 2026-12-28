//! Letting you pick a part of the screen on Linux, and reading the text in it.
//!
//! X11 lets a program draw a frame while you drag. On Wayland that is the desktop's to do:
//! slurp and grim where they are installed, as on most sway and Hyprland setups, and the
//! screenshot dialog of GNOME, KDE and others elsewhere.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::SystemTime;

use anyhow::Context as _;
use futures_lite::future::block_on;
use image::RgbaImage;
use image::imageops::{self, FilterType};
use x11rb::connection::Connection as _;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    ConfigureWindowAux, ConnectionExt as _, CreateWindowAux, EventMask, GrabMode, GrabStatus,
    ImageFormat, StackMode, WindowClass,
};
use x11rb::rust_connection::RustConnection;

/// Smaller than this is a click, not a drag.
const SMALLEST: u16 = 6;
const FRAME: u32 = 0x9bb04f;
const ESCAPE: u32 = 0xff1b;

/// Have the user pick a part of the screen, and read it. `None` when they changed their
/// mind. Blocks until then.
pub fn read() -> anyhow::Result<Option<String>> {
    // Before they drag for nothing.
    let languages = languages()?;
    match pick()? {
        Some(picture) => recognize(&picture, &languages).map(Some),
        None => Ok(None),
    }
}

/// Have the user pick a part of the screen: a picture of it.
pub fn pick() -> anyhow::Result<Option<RgbaImage>> {
    if !crate::native::on_wayland() {
        drag_on_x11()
    } else if installed("slurp") && installed("grim") {
        slurp()
    } else {
        dialog()
    }
}

fn installed(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).any(|folder| folder.join(program).is_file())
}

/// A name in the user's own folder for such files.
fn temporary(name: &str) -> PathBuf {
    let folder = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let folder = folder.unwrap_or_else(std::env::temp_dir);
    folder.join(format!("lamhix-{}-{name}.png", std::process::id()))
}

fn slurp() -> anyhow::Result<Option<RgbaImage>> {
    let picked = Command::new("slurp").output()?;
    let area = String::from_utf8_lossy(&picked.stdout).trim().to_string();
    // Esc.
    if !picked.status.success() || area.is_empty() {
        return Ok(None);
    }
    let file = temporary("part");
    let taken = Command::new("grim")
        .args(["-g", &area])
        .arg(&file)
        .output()?;
    let error = String::from_utf8_lossy(&taken.stderr).trim().to_string();
    anyhow::ensure!(taken.status.success(), "grim: {error}");
    take(&file).map(Some)
}

/// Read a picture and delete its file.
fn take(file: &Path) -> anyhow::Result<RgbaImage> {
    let picture = std::fs::read(file)?;
    let _ = std::fs::remove_file(file);
    Ok(image::load_from_memory(&picture)?.into_rgba8())
}

fn dialog() -> anyhow::Result<Option<RgbaImage>> {
    use ashpd::desktop::{ResponseError, screenshot::Screenshot};
    let began = SystemTime::now();
    let answer = block_on(async {
        Screenshot::request()
            .interactive(true)
            .send()
            .await?
            .response()
    });
    let picture = match answer {
        Ok(picture) => picture,
        Err(ashpd::Error::Response(ResponseError::Cancelled)) => return Ok(None),
        Err(err) => {
            return Err(err).context(
                "This desktop lets no app take a picture. With slurp and grim installed it may work.",
            );
        }
    };
    let file = lamhix_core::workspaces::path_of_url(picture.uri().as_str())
        .map(PathBuf::from)
        .context("the picture isn't a file")?;
    // Some keep it among your pictures: this one was only for its text.
    let new = std::fs::metadata(&file)?.modified()? >= began;
    if new {
        return take(&file).map(Some);
    }
    Ok(Some(image::open(&file)?.into_rgba8()))
}

/// The part between two corners: x, y, width and height.
fn between(a: (i16, i16), b: (i16, i16)) -> (i16, i16, u16, u16) {
    let (x, y) = (a.0.min(b.0), a.1.min(b.1));
    (x, y, a.0.abs_diff(b.0), a.1.abs_diff(b.1))
}

fn drag_on_x11() -> anyhow::Result<Option<RgbaImage>> {
    let (x, screen) = x11rb::connect(None)?;
    let root = x.setup().roots[screen].root;
    let font = x.generate_id()?;
    x.open_font(font, b"cursor")?;
    let cross = x.generate_id()?;
    // The crosshair, 34, and its mask: black on white.
    let white = u16::MAX;
    x.create_glyph_cursor(cross, font, font, 34, 35, 0, 0, 0, white, white, white)?;
    grab(&x, root, cross)?;
    let picked = follow(&x, root);
    // The connection ends here, and with it the grab, the frame and the cursor.
    let Some((left, top, width, height)) = picked? else {
        return Ok(None);
    };
    let plane = u32::MAX;
    let picture = x
        .get_image(ImageFormat::Z_PIXMAP, root, left, top, width, height, plane)?
        .reply()?;
    let bytes = picture.data.len() / (usize::from(width) * usize::from(height));
    anyhow::ensure!(bytes == 4, "a screen with {} colours", picture.depth);
    let mut pixels = picture.data;
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
        pixel[3] = 255;
    }
    let picture = RgbaImage::from_raw(width.into(), height.into(), pixels);
    picture.context("no picture").map(Some)
}

/// Take the mouse and the keyboard. The keys of a hotkey hold on to them for a moment.
fn grab(x: &RustConnection, root: u32, cursor: u32) -> anyhow::Result<()> {
    let mask = EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE | EventMask::POINTER_MOTION;
    let now = x11rb::CURRENT_TIME;
    for _ in 0..40 {
        let mouse = x.grab_pointer(
            false,
            root,
            mask,
            GrabMode::ASYNC,
            GrabMode::ASYNC,
            x11rb::NONE,
            cursor,
            now,
        )?;
        let keys = x.grab_keyboard(false, root, now, GrabMode::ASYNC, GrabMode::ASYNC)?;
        if mouse.reply()?.status == GrabStatus::SUCCESS
            && keys.reply()?.status == GrabStatus::SUCCESS
        {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    anyhow::bail!("another program holds the mouse")
}

/// Follow the drag with a frame until the button is up.
fn follow(x: &RustConnection, root: u32) -> anyhow::Result<Option<(i16, i16, u16, u16)>> {
    let setup = x.setup();
    let keys = x
        .get_keyboard_mapping(setup.min_keycode, setup.max_keycode - setup.min_keycode + 1)?
        .reply()?;
    let is_escape = |code: u8| {
        let row = usize::from(code - setup.min_keycode) * usize::from(keys.keysyms_per_keycode);
        keys.keysyms.get(row) == Some(&ESCAPE)
    };
    let look = CreateWindowAux::new()
        .background_pixel(FRAME)
        .override_redirect(1);
    let mut sides = [0; 4];
    for side in &mut sides {
        *side = x.generate_id()?;
        let class = WindowClass::INPUT_OUTPUT;
        x.create_window(0, *side, root, -9, -9, 1, 1, 0, class, 0, &look)?;
        x.map_window(*side)?;
    }
    x.flush()?;
    let mut from: Option<(i16, i16)> = None;
    loop {
        match x.wait_for_event()? {
            Event::ButtonPress(press) if press.detail == 1 => {
                from = Some((press.root_x, press.root_y))
            }
            Event::ButtonPress(_) => return Ok(None),
            Event::KeyPress(press) if is_escape(press.detail) => return Ok(None),
            Event::MotionNotify(motion) => {
                let Some(from) = from else { continue };
                let (left, top, width, height) = between(from, (motion.root_x, motion.root_y));
                let (left, top) = (i32::from(left), i32::from(top));
                let (width, height) = (u32::from(width), u32::from(height));
                // Around the part, not over it.
                let places = [
                    (left - 2, top - 2, width + 4, 2),
                    (left - 2, top + height as i32, width + 4, 2),
                    (left - 2, top, 2, height.max(1)),
                    (left + width as i32, top, 2, height.max(1)),
                ];
                for (side, (left, top, width, height)) in sides.iter().zip(places) {
                    let place = ConfigureWindowAux::new()
                        .x(left)
                        .y(top)
                        .width(width)
                        .height(height)
                        .stack_mode(StackMode::ABOVE);
                    x.configure_window(*side, &place)?;
                }
                x.flush()?;
            }
            Event::ButtonRelease(release) if release.detail == 1 => {
                let Some(from) = from.take() else { continue };
                let part = between(from, (release.root_x, release.root_y));
                if part.2 >= SMALLEST && part.3 >= SMALLEST {
                    for side in sides {
                        x.unmap_window(side)?;
                    }
                    x.flush()?;
                    return Ok(Some(part));
                }
            }
            _ => {}
        }
    }
}

/// What Tesseract calls the languages; it has a file for each.
const LANGUAGES: &[(&str, &str)] = &[
    ("ar", "ara"),
    ("bg", "bul"),
    ("cs", "ces"),
    ("da", "dan"),
    ("de", "deu"),
    ("el", "ell"),
    ("en", "eng"),
    ("es", "spa"),
    ("fa", "fas"),
    ("fi", "fin"),
    ("fr", "fra"),
    ("hi", "hin"),
    ("hu", "hun"),
    ("id", "ind"),
    ("it", "ita"),
    ("ja", "jpn"),
    ("ko", "kor"),
    ("nl", "nld"),
    ("no", "nor"),
    ("nb", "nor"),
    ("pl", "pol"),
    ("pt", "por"),
    ("ro", "ron"),
    ("ru", "rus"),
    ("sk", "slk"),
    ("sv", "swe"),
    ("th", "tha"),
    ("tr", "tur"),
    ("uk", "ukr"),
    ("ur", "urd"),
    ("vi", "vie"),
    ("zh", "chi_sim"),
];

/// Each more makes it slower, and surer of letters that aren't there.
const MOST_LANGUAGES: usize = 3;

/// The user's languages, English and Arabic: those of them that Tesseract has here.
fn choose(users: &[String], there: &[&str]) -> Vec<String> {
    let mut chosen: Vec<String> = Vec::new();
    let wanted = users.iter().map(String::as_str).chain(["en", "ar"]);
    for tag in wanted {
        let start = tag.split(['-', '_']).next().unwrap_or(tag).to_lowercase();
        let Some((_, name)) = LANGUAGES.iter().find(|(tag, _)| *tag == start) else {
            continue;
        };
        let name = name.to_string();
        if there.contains(&&*name) && !chosen.contains(&name) && chosen.len() < MOST_LANGUAGES {
            chosen.push(name);
        }
    }
    if chosen.is_empty() {
        let any = there.iter().find(|name| **name != "osd");
        chosen.extend(any.map(|name| name.to_string()));
    }
    chosen
}

/// How to get Tesseract here, with English.
fn how_to_install() -> &'static str {
    if installed("pacman") {
        "sudo pacman -S tesseract tesseract-data-eng"
    } else if installed("dnf") {
        "sudo dnf install tesseract"
    } else if installed("zypper") {
        "sudo zypper install tesseract-ocr"
    } else if installed("apt") {
        "sudo apt install tesseract-ocr"
    } else {
        "install the package tesseract"
    }
}

fn languages() -> anyhow::Result<String> {
    let list = Command::new("tesseract").arg("--list-langs").output();
    let list = list.with_context(|| {
        format!(
            "It takes Tesseract, which reads it on this computer: {}",
            how_to_install()
        )
    })?;
    let list = String::from_utf8_lossy(&list.stdout).to_string();
    // The first line says what follows.
    let there: Vec<&str> = list.lines().skip(1).map(str::trim).collect();
    let users: Vec<String> = crate::native::system_languages()
        .split([',', ' ', ':'])
        .map(Into::into)
        .collect();
    let chosen = choose(&users, &there);
    anyhow::ensure!(
        !chosen.is_empty(),
        "Tesseract has no language yet: {}",
        how_to_install()
    );
    Ok(chosen.join("+"))
}

/// How Tesseract looks for the lines. One block of text keeps every line of a paragraph or of
/// code, down to a lone brace. But of windows side by side it loses whole lines, and a large
/// part of the screen has those: there it looks for lines of any size, wherever they are.
fn layout(width: u32, height: u32) -> &'static str {
    const LARGE: u32 = 1_000_000;
    if width.saturating_mul(height) < LARGE {
        "6"
    } else {
        "4"
    }
}

fn recognize(picture: &RgbaImage, languages: &str) -> anyhow::Result<String> {
    /// An empty edge: letters that touch the side are read badly.
    const BORDER: u32 = 16;
    let began = std::time::Instant::now();
    let (width, height) = picture.dimensions();
    let zoom = crate::ocr::zoom(width, height, 1., 20_000, BORDER);
    let size = |side: u32| ((side as f32 * zoom) as u32).max(1);
    let large = imageops::resize(picture, size(width), size(height), FilterType::CatmullRom);
    let mut framed = RgbaImage::from_pixel(
        large.width() + 2 * BORDER,
        large.height() + 2 * BORDER,
        *large.get_pixel(0, 0),
    );
    imageops::replace(&mut framed, &large, BORDER.into(), BORDER.into());
    let file = temporary("text");
    image::DynamicImage::ImageRgba8(framed)
        .into_rgb8()
        .save(&file)?;
    let read = Command::new("tesseract")
        .arg(&file)
        .args(["stdout", "-l", languages, "--dpi", "300"])
        .args(["--psm", layout(width, height)])
        .output();
    let _ = std::fs::remove_file(&file);
    let read = read?;
    let error = String::from_utf8_lossy(&read.stderr);
    anyhow::ensure!(read.status.success(), "Tesseract: {}", error.trim());
    log::debug!("read at {zoom}x in {:?} ({languages})", began.elapsed());
    let text = String::from_utf8_lossy(&read.stdout);
    let lines = text.trim().lines().map(str::trim_end);
    Ok(lines.collect::<Vec<_>>().join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_goes_any_way() {
        assert_eq!(between((10, 20), (110, 50)), (10, 20, 100, 30));
        assert_eq!(between((110, 50), (10, 20)), (10, 20, 100, 30));
        assert_eq!(between((-300, 5), (-100, 0)), (-300, 0, 200, 5));
    }

    #[test]
    fn a_large_part_of_the_screen_is_more_than_one_block() {
        assert_eq!(layout(600, 400), "6");
        assert_eq!(layout(1280, 1024), "4");
    }

    #[test]
    fn reads_the_users_languages_first() {
        let there = ["ara", "deu", "eng", "fra", "osd", "spa"];
        let users = |tags: &[&str]| tags.iter().map(|tag| tag.to_string()).collect::<Vec<_>>();
        assert_eq!(
            choose(&users(&["de-DE", "fr"]), &there),
            ["deu", "fra", "eng"]
        );
        assert_eq!(choose(&users(&["en_US"]), &there), ["eng", "ara"]);
        assert_eq!(choose(&users(&["tlh"]), &["osd", "epo"]), ["epo"]);
        assert!(choose(&[], &["osd"]).is_empty());
    }
}
