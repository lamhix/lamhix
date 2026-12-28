//! What an AI command changed in a text, word by word.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Removed,
    Added,
}

/// Both texts in one, with the parts that only one of them has.
#[derive(Debug, Clone, PartialEq)]
pub struct Changes {
    pub text: String,
    /// Parts of `text`, in bytes, in order.
    pub marks: Vec<(Range<usize>, Change)>,
}

/// More words than this on both sides, multiplied, take too long to compare.
const MOST: usize = 4_000_000;

/// Words, the blanks between them, and each other sign by itself.
fn pieces(text: &str) -> Vec<&str> {
    #[derive(PartialEq, Clone, Copy)]
    enum Kind {
        Word,
        Blank,
        Sign,
    }
    let kind = |c: char| match c {
        _ if c.is_whitespace() => Kind::Blank,
        // Marks over letters belong to the word: it's, سلامٌ.
        _ if c.is_alphanumeric() || "'’_".contains(c) || ('\u{64b}'..='\u{65f}').contains(&c) => {
            Kind::Word
        }
        _ => Kind::Sign,
    };
    let mut pieces = Vec::new();
    let mut start = 0;
    let mut last = None;
    for (at, c) in text.char_indices() {
        let now = kind(c);
        if last.is_some_and(|last| last != now || now == Kind::Sign) {
            pieces.push(&text[start..at]);
            start = at;
        }
        last = Some(now);
    }
    if start < text.len() {
        pieces.push(&text[start..]);
    }
    pieces
}

/// What became of `old` in `new`; `None` when they are the same, or have so little in
/// common that showing both would only be hard to read.
pub fn between(old: &str, new: &str) -> Option<Changes> {
    let (old, new) = (old.trim(), new.trim());
    if old == new || old.is_empty() || new.is_empty() {
        return None;
    }
    let (a, b) = (pieces(old), pieces(new));
    let before = a.iter().zip(&b).take_while(|(a, b)| a == b).count();
    let (rest_a, rest_b) = (&a[before..], &b[before..]);
    let ends = rest_a.iter().rev().zip(rest_b.iter().rev());
    let after = ends.take_while(|(a, b)| a == b).count();
    let (mid_a, mid_b) = (
        &rest_a[..rest_a.len() - after],
        &rest_b[..rest_b.len() - after],
    );
    let (rows, columns) = (mid_a.len(), mid_b.len());
    if rows * columns > MOST {
        return None;
    }
    // The most that both have in the same order, from each place to the end. A word that
    // stays says more than a blank that does.
    let worth = |piece: &str| if piece.trim().is_empty() { 1 } else { 3 };
    let width = columns + 1;
    let mut longest = vec![0u32; (rows + 1) * width];
    for i in (0..rows).rev() {
        for j in (0..columns).rev() {
            longest[i * width + j] = if mid_a[i] == mid_b[j] {
                longest[(i + 1) * width + j + 1] + worth(mid_a[i])
            } else {
                longest[(i + 1) * width + j].max(longest[i * width + j + 1])
            };
        }
    }
    let mut steps: Vec<(Option<Change>, &str)> = Vec::with_capacity(a.len() + b.len());
    steps.extend(a[..before].iter().map(|piece| (None, *piece)));
    let (mut i, mut j) = (0, 0);
    while i < rows || j < columns {
        if i < rows && j < columns && mid_a[i] == mid_b[j] {
            steps.push((None, mid_a[i]));
            i += 1;
            j += 1;
        } else if j == columns
            || (i < rows && longest[(i + 1) * width + j] >= longest[i * width + j + 1])
        {
            steps.push((Some(Change::Removed), mid_a[i]));
            i += 1;
        } else {
            steps.push((Some(Change::Added), mid_b[j]));
            j += 1;
        }
    }
    steps.extend(a[a.len() - after..].iter().map(|piece| (None, *piece)));

    let letters = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
    let kept: usize = steps
        .iter()
        .filter(|(change, _)| change.is_none())
        .map(|(_, piece)| letters(piece))
        .sum();
    if kept * 5 < 2 * letters(old).max(letters(new)) {
        return None;
    }
    Some(put_together(&steps))
}

/// Neighbours that changed the same way become one mark, and what was removed comes before
/// what took its place: "[teh cat][the dog]", not word by word.
fn put_together(steps: &[(Option<Change>, &str)]) -> Changes {
    let mut changes = Changes {
        text: String::new(),
        marks: Vec::new(),
    };
    let (mut removed, mut added) = (String::new(), String::new());
    let settle = |removed: &mut String, added: &mut String, changes: &mut Changes| {
        for (part, change) in [(removed, Change::Removed), (added, Change::Added)] {
            if !part.is_empty() {
                let start = changes.text.len();
                changes.text.push_str(part);
                changes.marks.push((start..changes.text.len(), change));
                part.clear();
            }
        }
    };
    for (at, (change, piece)) in steps.iter().enumerate() {
        match change {
            Some(Change::Removed) => removed.push_str(piece),
            Some(Change::Added) => added.push_str(piece),
            None => {
                // A blank between two changed words doesn't tear them apart.
                let blank = piece.chars().all(|c| c == ' ');
                let goes_on = steps.get(at + 1).is_some_and(|(next, _)| next.is_some());
                if blank && goes_on && !removed.is_empty() && !added.is_empty() {
                    removed.push_str(piece);
                    added.push_str(piece);
                    continue;
                }
                settle(&mut removed, &mut added, &mut changes);
                changes.text.push_str(piece);
            }
        }
    }
    settle(&mut removed, &mut added, &mut changes);
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "[-removed-]" and "[+added+]" in the text.
    fn shown(old: &str, new: &str) -> Option<String> {
        let changes = between(old, new)?;
        let mut out = String::new();
        let mut at = 0;
        for (range, change) in &changes.marks {
            out.push_str(&changes.text[at..range.start]);
            let sign = if *change == Change::Added { '+' } else { '-' };
            out.push_str(&format!("[{sign}{}{sign}]", &changes.text[range.clone()]));
            at = range.end;
        }
        Some(out + &changes.text[at..])
    }

    #[test]
    fn words_that_changed_are_marked() {
        assert_eq!(
            shown("teh sky is blue", "the sky is blue.").unwrap(),
            "[-teh-][+the+] sky is blue[+.+]"
        );
        assert_eq!(
            shown("i has went their today", "I went there today").unwrap(),
            "[-i has-][+I+] went [-their-][+there+] today"
        );
        assert_eq!(
            shown("ذهبت الى المدرسه اليوم", "ذهبت إلى المدرسة اليوم").unwrap(),
            "ذهبت [-الى المدرسه-][+إلى المدرسة+] اليوم"
        );
    }

    #[test]
    fn nothing_is_shown_where_it_would_not_help() {
        assert_eq!(between("the same", " the same\n"), None);
        assert_eq!(
            between("all of this is new", "nothing stayed as it was"),
            None
        );
        assert_eq!(between("", "something"), None);
        let (old, new) = ("a b ".repeat(3000), "b a ".repeat(3000));
        assert_eq!(between(&old, &new), None);
    }

    /// The parts without a mark, with one kind of the others, are each of the texts.
    #[test]
    fn both_texts_are_in_it() {
        for (old, new) in [
            (
                "one two three four five six",
                "one 2 three four, five six seven",
            ),
            ("a\nb\nc d e", "a\nx\nc d e f"),
            ("it's a test of words here", "it is a test of some words"),
        ] {
            let changes = between(old, new).unwrap();
            let without = |gone: Change| {
                let mut text = String::new();
                let mut at = 0;
                for (range, change) in &changes.marks {
                    text.push_str(&changes.text[at..range.start]);
                    if *change != gone {
                        text.push_str(&changes.text[range.clone()]);
                    }
                    at = range.end;
                }
                text + &changes.text[at..]
            };
            assert_eq!(without(Change::Added), old);
            assert_eq!(without(Change::Removed), new);
        }
    }
}
