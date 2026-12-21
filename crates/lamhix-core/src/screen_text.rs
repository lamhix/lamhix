//! Text read from a picture of the screen, put together from the words a system's text
//! recognition found and where it found them.
//!
//! One language's recognition reads others badly, and Windows returns the words of Arabic
//! lines from left to right. So the app reads the picture once for Arabic and once for the
//! user's other language, and [`compose`] takes each word from the one that can read it.

/// A word and its place in the picture, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

pub type Line = Vec<Word>;

impl Word {
    fn right(&self) -> f32 {
        self.left + self.width
    }
    fn bottom(&self) -> f32 {
        self.top + self.height
    }
    fn is_arabic(&self) -> bool {
        self.text.chars().any(is_arabic)
    }
    fn is_latin(&self) -> bool {
        self.text
            .chars()
            .any(|c| c.is_alphabetic() && !is_arabic(c))
    }
    /// Most of the narrower one is beside the other, not under or above it.
    fn covers(&self, other: &Self) -> bool {
        overlap(self.left, self.right(), other.left, other.right()) > 0.4
    }
}

fn is_arabic(c: char) -> bool {
    c.is_alphabetic()
        && matches!(c, '\u{600}'..='\u{6FF}' | '\u{750}'..='\u{77F}' | '\u{8A0}'..='\u{8FF}'
            | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// How much of the shorter of two ranges is in the other, 0 to 1.
fn overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    let shorter = (a1 - a0).min(b1 - b0).max(1.);
    ((a1.min(b1) - a0.max(b0)) / shorter).max(0.)
}

/// Left, top, right and bottom of a line.
fn bounds(line: &[Word]) -> [f32; 4] {
    line.iter().fold([f32::MAX, f32::MAX, 0., 0.], |b, word| {
        [
            b[0].min(word.left),
            b[1].min(word.top),
            b[2].max(word.right()),
            b[3].max(word.bottom()),
        ]
    })
}

fn same_row(a: [f32; 4], b: [f32; 4]) -> bool {
    overlap(a[1], a[3], b[1], b[3]) > 0.5
}

/// The text of a picture. `arabic` are the lines Arabic recognition found, `other` those of
/// the user's other language; either can be empty.
pub fn compose(arabic: Vec<Line>, other: Vec<Line>) -> String {
    let mut other = other;
    let mut lines: Vec<Line> = Vec::new();
    for line in arabic {
        let (own, foreign): (Line, Line) = line.into_iter().partition(Word::is_arabic);
        if own.is_empty() {
            // Not Arabic; without another language it is still better than nothing.
            if other.is_empty() {
                lines.push(foreign);
            }
            continue;
        }
        let all = bounds(&[own.clone(), foreign.clone()].concat());
        // The other language's words between the Arabic ones, not what it made of those.
        let mut mixed = own;
        for line in &mut other {
            if !same_row(all, bounds(line)) {
                continue;
            }
            line.retain(|word| {
                let inside = overlap(all[0], all[2], word.left, word.right()) > 0.5;
                if inside && word.is_latin() && !mixed.iter().any(|w| w.covers(word)) {
                    mixed.push(word.clone());
                }
                !inside
            });
        }
        other.retain(|line| !line.is_empty());
        for word in foreign {
            if !mixed.iter().any(|w| w.covers(&word)) {
                mixed.push(word);
            }
        }
        lines.push(mixed);
    }
    lines.extend(other.into_iter().filter(|line| !line.is_empty()));
    rows(lines)
}

/// The lines from top to bottom. Lines side by side, like the cells of a table, become one
/// with tabs between them.
fn rows(mut lines: Vec<Line>) -> String {
    lines.sort_by(|a, b| bounds(a)[1].total_cmp(&bounds(b)[1]));
    let mut rows: Vec<Vec<Line>> = Vec::new();
    for line in lines {
        match rows.last_mut() {
            Some(row) if same_row(bounds(&row[0]), bounds(&line)) => row.push(line),
            _ => rows.push(vec![line]),
        }
    }
    let rows: Vec<String> = rows
        .into_iter()
        .map(|mut row| {
            row.sort_by(|a, b| bounds(a)[0].total_cmp(&bounds(b)[0]));
            if row.iter().filter(|line| reads_from_right(line)).count() * 2 > row.len() {
                row.reverse();
            }
            let cells: Vec<String> = row.into_iter().map(in_order).collect();
            cells.join("\t")
        })
        .collect();
    rows.join("\n")
}

/// A few Latin names don't turn an Arabic sentence around.
fn reads_from_right(line: &[Word]) -> bool {
    line.iter().filter(|word| word.is_arabic()).count() * 3 >= line.len()
}

/// The words of a line in the order they are read.
fn in_order(mut line: Line) -> String {
    let from_right = reads_from_right(&line);
    line.sort_by(|a, b| a.left.total_cmp(&b.left));
    // Words of the direction the line doesn't have keep their own order: find each run of
    // them (a number after a Latin word belongs to it) and turn it around in place.
    let mut turned: Vec<bool> = Vec::new();
    for word in &line {
        let after_run = turned.last() == Some(&true);
        turned.push(if from_right {
            word.is_latin() || (after_run && !word.is_arabic())
        } else {
            word.is_arabic()
        });
    }
    let mut start = 0;
    while start < line.len() {
        let mut end = start + 1;
        while end < line.len() && turned[end] == turned[start] {
            end += 1;
        }
        if turned[start] {
            line[start..end].reverse();
        }
        start = end;
    }
    if from_right {
        line.reverse();
    }
    let words: Vec<&str> = line.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Words side by side from `left`, 10 pixels a character, on the line at `top`.
    fn line(left: f32, top: f32, words: &[&str]) -> Line {
        let mut left = left;
        words
            .iter()
            .map(|text| {
                let width = text.chars().count() as f32 * 10.;
                let word = Word {
                    text: text.to_string(),
                    left,
                    top,
                    width,
                    height: 20.,
                };
                left += width + 10.;
                word
            })
            .collect()
    }

    #[test]
    fn arabic_words_are_put_in_order() {
        // As Windows returns them: from left to right.
        let arabic = vec![
            line(0., 0., &["للتجربة", "عربي", "نص", "هذا", "مرحبا،"]),
            line(0., 30., &["١٠", "الساعة", "الاجتماع"]),
        ];
        assert_eq!(
            compose(arabic, vec![]),
            "مرحبا، هذا نص عربي للتجربة\nالاجتماع الساعة ١٠"
        );
    }

    #[test]
    fn each_language_reads_its_own_lines() {
        let arabic = vec![
            line(0., 0., &[":Error", "refused", "port)"]),
            line(0., 30., &["بك", "أهلا"]),
        ];
        let other = vec![
            line(0., 1., &["Error:", "refused", "(port"]),
            line(0., 31., &["cU", "Jai"]),
        ];
        assert_eq!(compose(arabic, other), "Error: refused (port\nأهلا بك");
    }

    #[test]
    fn latin_names_inside_an_arabic_line() {
        // On screen: افتح VS Code 2022 الآن
        let seen = |name: &str| line(0., 0., &["الآن", name, "Code", "2022", "افتح"]);
        let other = vec![line(50., 0., &["VS", "Code", "2022"])];
        assert_eq!(compose(vec![seen("V5")], other), "افتح VS Code 2022 الآن");
        // Without the other language, as Arabic recognition read it.
        assert_eq!(compose(vec![seen("V5")], vec![]), "افتح V5 Code 2022 الآن");
    }

    #[test]
    fn an_arabic_name_inside_a_latin_line() {
        let words = ["Sent", "by", "الله", "عبد", "on", "Monday", "at", "noon"];
        let arabic = vec![line(0., 0., &words)];
        assert_eq!(
            compose(arabic, vec![]),
            "Sent by عبد الله on Monday at noon"
        );
    }

    #[test]
    fn tables_get_tabs() {
        let cells = |top| {
            vec![
                line(300., top, &["12"]),
                line(0., top + 2., &["Tea", "cup"]),
            ]
        };
        let other = [cells(0.), cells(30.)].concat();
        assert_eq!(compose(vec![], other), "Tea cup\t12\nTea cup\t12");
        assert_eq!(compose(vec![], vec![]), "");
    }
}
