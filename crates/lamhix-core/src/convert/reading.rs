//! The text of a PDF. There are no words in one, only letters with their places, so what is
//! a word, a line and the order of Arabic ones is found from those.

use hayro_interpret::font::GlyphRun;
use hayro_interpret::hayro_cmap::BfString;
use hayro_interpret::hayro_syntax::page::Page;
use hayro_interpret::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro_interpret::kurbo::{BezPath, Point, Rect};
use hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, TransformExt, interpret_page,
};
use unicode_normalization::UnicodeNormalization;

/// A letter where it is: along its line and across it, from the top.
#[derive(Debug, Clone, PartialEq)]
struct Letter {
    text: String,
    from: f64,
    to: f64,
    line: f64,
    size: f64,
    /// Which way its line goes.
    way: (f64, f64),
}

/// Takes the letters of a page, and leaves out what is drawn.
struct Letters(Vec<Letter>);

impl Device<'_> for Letters {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        for glyph in run.glyphs() {
            let text = match glyph.as_unicode() {
                Some(BfString::Char(letter)) => letter.to_string(),
                Some(BfString::String(text)) => text,
                None => continue,
            };
            let wide = match &**glyph {
                hayro_interpret::font::Glyph::Outline(glyph) => glyph.advance_width(),
                hayro_interpret::font::Glyph::Type3(glyph) => glyph.advance_width(),
            };
            // Letters are drawn on a square of 1000.
            let place = props.transform * glyph.transform();
            let start = place * Point::ZERO;
            let along = place * Point::new(1000., 0.) - start;
            let up = place * Point::new(0., 1000.) - start;
            let (wide_as, size) = (along.hypot(), up.hypot());
            if !(size > 0.01 && size < 1e5 && wide_as > 0.) {
                continue;
            }
            let way = (along.x / wide_as, along.y / wide_as);
            let from = start.x * way.0 + start.y * way.1;
            self.0.push(Letter {
                text,
                from,
                to: from + f64::from(wide.unwrap_or(500.)) / 1000. * wide_as,
                line: start.y * way.0 - start.x * way.1,
                size,
                way,
            });
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(
        &mut self,
        _: f32,
        _: Option<SoftMask<'_>>,
        _: BlendMode,
        _: bool,
        _: bool,
    ) {
    }
    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// The text of each page.
pub fn pages(bytes: &[u8]) -> Result<Vec<String>, String> {
    let pdf = Pdf::new(bytes.to_vec()).map_err(|err| match err {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => super::pdf::LOCKED.into(),
        err => {
            log::warn!("could not read the PDF: {err}");
            "It can't be read. It may be damaged.".to_string()
        }
    })?;
    let cache = InterpreterCache::new();
    let read = |page| written(&letters(page, &pdf, &cache));
    let pages: Vec<String> = pdf.pages().iter().map(read).collect();
    // Letters of other languages that only such a text has.
    let others = |page: &String| page.contains(|letter| "پچژگکٹڈڑںےہ".contains(letter));
    match pages.iter().any(others) {
        true => Ok(pages),
        false => Ok(pages.iter().map(|page| arabic(page)).collect()),
    }
}

/// Fonts draw some letters of Arabic and Persian alike within a word, and a PDF may say it is
/// the other one.
fn arabic(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        let goes_on = letters
            .peek()
            .is_some_and(|next| next.is_alphabetic() || is_mark(*next));
        out.push(match letter {
            'ی' if goes_on => 'ي',
            'ھ' => 'ه',
            letter => letter,
        });
    }
    out
}

fn letters<'a>(page: &'a Page<'a>, pdf: &'a Pdf, cache: &InterpreterCache<'a>) -> Vec<Letter> {
    let (width, height) = page.render_dimensions();
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        Rect::new(0., 0., width.into(), height.into()),
        cache,
        pdf.xref(),
        InterpreterSettings::default(),
    );
    let mut letters = Letters(Vec::new());
    interpret_page(page, &mut context, &mut letters);
    letters.0
}

/// Put letters together to lines. They come as they were written, which is the order to read
/// them in, so nothing but a line itself is put in order.
fn written(letters: &[Letter]) -> String {
    let mut lines: Vec<Vec<Letter>> = Vec::new();
    for letter in letters {
        let on_it = lines.last().and_then(|line| {
            let largest = line.iter().max_by(|a, b| a.size.total_cmp(&b.size))?;
            let same_way =
                (largest.way.0 - letter.way.0).abs() + (largest.way.1 - letter.way.1).abs();
            let off = (largest.line - letter.line).abs();
            (same_way < 0.1 && off < 0.45 * largest.size.max(letter.size)).then_some(())
        });
        match (on_it, lines.last_mut()) {
            (Some(()), Some(line)) => line.push(letter.clone()),
            _ => lines.push(vec![letter.clone()]),
        }
    }
    let mut out = String::new();
    let mut last: Option<(f64, f64)> = None;
    for line in lines {
        let size = line.iter().map(|letter| letter.size).fold(0., f64::max);
        let at = line[0].line;
        let text = in_order(line);
        if text.is_empty() {
            continue;
        }
        if let Some((last, last_size)) = last {
            let room = at - last;
            // Further away than lines are, or somewhere else.
            if room < 0. || room > 1.75 * size.max(last_size) {
                out.push('\n');
            }
        }
        last = Some((at, size));
        out += &text;
        out.push('\n');
    }
    out
}

fn is_mark(letter: char) -> bool {
    matches!(letter as u32, 0x300..=0x36f | 0x610..=0x61a | 0x64b..=0x65f | 0x670 | 0x6d6..=0x6dc | 0x6df..=0x6e8 | 0x6ea..=0x6ed)
}

#[derive(Clone, Copy, PartialEq)]
enum Goes {
    Right,
    Left,
    /// A digit; it goes to the right, also between Arabic words.
    Number,
    Either,
}

fn goes(text: &str) -> Goes {
    for letter in text.chars() {
        match letter as u32 {
            0x660..=0x669 | 0x6f0..=0x6f9 => return Goes::Number,
            0x600..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff => return Goes::Left,
            _ if letter.is_ascii_digit() => return Goes::Number,
            _ if letter.is_alphabetic() => return Goes::Right,
            _ => {}
        }
    }
    Goes::Either
}

/// The other one of a pair: what was drawn as `(` is `)` where text goes to the left.
fn turned(text: &str) -> String {
    let pairs = "()[]{}<>«»";
    let other = |letter: char| {
        let at = pairs.chars().position(|one| one == letter);
        at.and_then(|at| pairs.chars().nth(at ^ 1))
            .unwrap_or(letter)
    };
    text.chars().map(other).collect()
}

/// The letters of a line as text.
fn in_order(line: Vec<Letter>) -> String {
    let (marks, mut line): (Vec<Letter>, Vec<Letter>) = line
        .into_iter()
        .partition(|letter| !letter.text.is_empty() && letter.text.chars().all(is_mark));
    line.retain(|letter| !letter.text.chars().all(char::is_control));
    line.sort_by(|a, b| a.from.total_cmp(&b.from));
    // Some make letters bold by drawing them twice.
    line.dedup_by(|b, a| {
        a.text == b.text && !a.text.trim().is_empty() && b.from - a.from < 0.1 * a.size
    });
    // The signs above and below belong to the letter they are at.
    let middle = |letter: &Letter| (letter.from + letter.to) / 2.;
    for mark in &marks {
        let away = |letter: &Letter| match mark.from >= letter.from && mark.from <= letter.to {
            true => 0.,
            false => (middle(letter) - middle(mark)).abs(),
        };
        let all = line
            .iter_mut()
            .filter(|letter| !letter.text.trim().is_empty());
        if let Some(letter) = all.min_by(|a, b| away(a).total_cmp(&away(b))) {
            letter.text += &mark.text;
        }
    }
    // From left to right, with the spaces that are only room.
    let mut seen: Vec<String> = Vec::new();
    let mut last: Option<f64> = None;
    for letter in &line {
        let is_space = letter.text.trim().is_empty();
        let was_space = seen.last().is_some_and(|last| last.trim().is_empty());
        if let Some(last) = last {
            let room = letter.from - last;
            if room > 1.5 * letter.size {
                if was_space {
                    seen.pop();
                }
                seen.push("\t".into());
            } else if room > 0.17 * letter.size && !is_space && !was_space {
                seen.push(" ".into());
            }
        }
        if is_space {
            // It counts as room if more comes after it.
            if seen.last().is_some_and(|last| !last.trim().is_empty()) {
                seen.push(" ".into());
            }
            last = last.or(Some(letter.from));
            continue;
        }
        last = Some(letter.to);
        // Joined letters as the ones they are made of.
        let text = letter.text.chars();
        let plain = |letter: char| match letter as u32 {
            0xfb00..=0xfdff | 0xfe70..=0xfeff => letter.nfkc().collect::<String>(),
            _ => letter.to_string(),
        };
        seen.push(text.map(plain).collect());
    }
    logical(seen).trim().to_string()
}

/// Pieces from left to right in the order they are read.
fn logical(seen: Vec<String>) -> String {
    let mut ways: Vec<Goes> = seen.iter().map(|piece| goes(piece)).collect();
    let count = |way: Goes| ways.iter().filter(|own| **own == way).count();
    if count(Goes::Left) == 0 {
        return seen.concat();
    }
    let to_left = count(Goes::Left) >= count(Goes::Right);
    // What is in a number, like a point, goes with it.
    for at in 1..ways.len().saturating_sub(1) {
        let is_in = matches!(seen[at].as_str(), "." | "," | ":" | "/" | "-" | "٫" | "٬");
        if is_in && ways[at - 1] == Goes::Number && ways[at + 1] == Goes::Number {
            ways[at] = Goes::Number;
        }
    }
    // Between two that go one way it goes that way too, else as the line.
    let line = if to_left { Goes::Left } else { Goes::Right };
    let strong = |way: Goes| match way {
        Goes::Number if to_left => Goes::Right,
        Goes::Number => Goes::Number,
        way => way,
    };
    let mut resolved: Vec<Goes> = ways.iter().map(|way| strong(*way)).collect();
    let mut at = 0;
    while at < resolved.len() {
        if resolved[at] != Goes::Either {
            at += 1;
            continue;
        }
        let end = (at..resolved.len())
            .find(|at| resolved[*at] != Goes::Either)
            .unwrap_or(resolved.len());
        let before = at.checked_sub(1).map(|at| resolved[at]);
        let same = before.is_some() && before == resolved.get(end).copied();
        // The columns of a table are in the order of the line.
        let is_column = seen[at..end].iter().any(|piece| piece == "\t");
        let way = before.filter(|_| same && !is_column).unwrap_or(line);
        resolved[at..end].fill(way);
        at = end;
    }
    let pieces: Vec<(String, Goes)> = seen.into_iter().zip(resolved).collect();
    let mut runs: Vec<(Vec<String>, bool)> = Vec::new();
    for (piece, way) in pieces {
        let left = way == Goes::Left;
        match runs.last_mut() {
            Some((run, last)) if *last == left => run.push(piece),
            _ => runs.push((vec![piece], left)),
        }
    }
    if to_left {
        runs.reverse();
    }
    let mut out = String::new();
    for (mut run, left) in runs {
        if left {
            run.reverse();
            run.iter_mut().for_each(|piece| *piece = turned(piece));
        }
        out += &run.concat();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(seen: &str) -> String {
        logical(seen.chars().map(String::from).collect())
    }

    #[test]
    fn arabic_is_read_from_the_right() {
        // As it is seen, from the left.
        let seen = |text: &str| text.chars().rev().collect::<String>();
        assert_eq!(said("one two"), "one two");
        let title = "تقرير الربع الأول";
        assert_eq!(said(&seen(title)), title);
        let line = format!("{}Lamhix App{}", seen(" في الجملة."), seen("مثل "));
        assert_eq!(said(&line), "مثل Lamhix App في الجملة.");
        assert_eq!(said(&format!("3.14{}", seen("العدد هو "))), "العدد هو 3.14");
        assert_eq!(said(&format!("({})", seen("سلام"))), "(سلام)");
        // Columns.
        let line = format!("40\t12\t{}", seen("رام الله"));
        assert_eq!(said(&line), "رام الله\t12\t40");
        assert_eq!(arabic("عربیة فیھا علی"), "عربية فيها علی");
        let line = format!("The word {} means peace", seen("سلام"));
        assert_eq!(said(&line), "The word سلام means peace");
    }

    fn letter(text: &str, from: f64, line: f64) -> Letter {
        Letter {
            text: text.into(),
            from,
            to: from + 5.,
            line,
            size: 10.,
            way: (1., 0.),
        }
    }

    #[test]
    fn room_is_a_space() {
        let line = |texts: &[(&str, f64)]| {
            let letters = texts.iter().map(|(text, at)| letter(text, *at, 0.));
            in_order(letters.collect())
        };
        assert_eq!(line(&[("a", 0.), ("b", 5.2), ("c", 13.)]), "ab c");
        assert_eq!(line(&[("b", 40.), ("a", 0.)]), "a\tb");
        assert_eq!(line(&[("a", 0.), ("a", 0.3), (" ", 5.), ("b", 10.)]), "a b");
        assert_eq!(line(&[("\u{fb01}", 0.), ("x", 5.)]), "fix");
        // A sign that is drawn at its letter.
        assert_eq!(line(&[("\u{64e}", 6.), ("م", 5.), ("ن", 0.)]), "مَن");
    }

    #[test]
    fn lines_and_paragraphs() {
        let letters = [
            letter("a", 0., 0.),
            letter("b", 5., 3.),
            letter("c", 0., 14.),
            letter("d", 0., 50.),
        ];
        assert_eq!(written(&letters), "ab\nc\n\nd\n");
    }
}
