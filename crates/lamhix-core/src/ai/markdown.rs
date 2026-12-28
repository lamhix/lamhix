//! The little Markdown that answers come in, taken apart to be drawn.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    Bold,
    Italic,
    Code,
    /// Opens the page that [`Block::links`] has for it.
    Link,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Paragraph,
    Heading,
    /// With what stands before it: "•" or "2.", and how deep it is.
    Entry(String, usize),
    /// Lines of code, drawn as they are.
    Code,
    Quote,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub kind: Kind,
    /// Without the marks.
    pub text: String,
    /// Parts of `text`, in bytes, in order.
    pub styles: Vec<(Range<usize>, Style)>,
    /// Parts of `text` that lead to a page of the web, and which.
    pub links: Vec<(Range<usize>, String)>,
}

/// Take `text` apart. It may end anywhere: an answer is drawn while it comes.
pub fn parse(text: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut lines = text.lines();
    // Whether the next line goes on with the paragraph before it.
    let mut open = false;
    while let Some(line) = lines.next() {
        let trimmed = line.trim();
        if let Some(fence) = fence(trimmed) {
            let code: Vec<&str> = lines
                .by_ref()
                .take_while(|line| {
                    !(line.trim().starts_with(fence)
                        && line.trim().trim_start_matches(&fence[..1]).is_empty())
                })
                .collect();
            blocks.push(Block {
                kind: Kind::Code,
                text: code.join("\n"),
                styles: Vec::new(),
                links: Vec::new(),
            });
            open = false;
            continue;
        }
        if trimmed.is_empty() || is_rule(trimmed) {
            open = false;
            continue;
        }
        let depth = (line.len() - line.trim_start().len()) / 2;
        let (kind, rest) = kind(trimmed, depth);
        if kind == Kind::Paragraph && open {
            let last = blocks.last_mut().expect("an open paragraph");
            let raw = format!("{}\n{rest}", last.text);
            last.text = raw;
            continue;
        }
        open = matches!(kind, Kind::Paragraph | Kind::Entry(..));
        blocks.push(Block {
            kind,
            text: rest.to_string(),
            styles: Vec::new(),
            links: Vec::new(),
        });
    }
    for block in &mut blocks {
        if block.kind != Kind::Code {
            (block.text, block.styles, block.links) = inline(&block.text);
        }
    }
    blocks
}

fn fence(line: &str) -> Option<&'static str> {
    ["```", "~~~"]
        .into_iter()
        .find(|fence| line.starts_with(fence))
}

fn is_rule(line: &str) -> bool {
    line.len() >= 3
        && ["-", "*", "_"]
            .iter()
            .any(|mark| line.replace(mark, "").is_empty())
}

fn kind(line: &str, depth: usize) -> (Kind, &str) {
    let hashes = line.len() - line.trim_start_matches('#').len();
    if (1..=6).contains(&hashes)
        && let Some(rest) = line[hashes..].strip_prefix(' ')
    {
        return (Kind::Heading, rest.trim_end_matches('#').trim());
    }
    for mark in ["- ", "* ", "+ ", "• "] {
        if let Some(rest) = line.strip_prefix(mark) {
            return (Kind::Entry("•".into(), depth), rest);
        }
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if (1..=3).contains(&digits)
        && let Some(rest) = line[digits..]
            .strip_prefix(". ")
            .or(line[digits..].strip_prefix(") "))
    {
        return (Kind::Entry(format!("{}.", &line[..digits]), depth), rest);
    }
    match line.strip_prefix('>') {
        Some(rest) => (Kind::Quote, rest.trim_start()),
        None => (Kind::Paragraph, line),
    }
}

/// The text without its marks, and what they were for.
#[allow(clippy::type_complexity)]
fn inline(
    text: &str,
) -> (
    String,
    Vec<(Range<usize>, Style)>,
    Vec<(Range<usize>, String)>,
) {
    let mut out = String::with_capacity(text.len());
    let mut styles = Vec::new();
    let mut links = Vec::new();
    let mut rest = text;
    while let Some(next) = rest.chars().next() {
        if next == '\\'
            && let Some(mark) = rest[1..].chars().next().filter(char::is_ascii_punctuation)
        {
            out.push(mark);
            rest = &rest[1 + mark.len_utf8()..];
            continue;
        }
        // The word before "*" or "_" makes it a part of that word: 2*3, snake_case.
        let after_word = out.chars().next_back().is_some_and(char::is_alphanumeric);
        let marked = [("**", Style::Bold), ("__", Style::Bold), ("`", Style::Code)]
            .into_iter()
            .chain([("*", Style::Italic), ("_", Style::Italic)])
            .filter(|(mark, style)| *style == Style::Code || *mark == "**" || !after_word)
            .find_map(|(mark, style)| {
                let inner = rest.strip_prefix(mark)?;
                let end = inner.find(mark).filter(|end| *end > 0)?;
                let inside = &inner[..end];
                let tight = !inside.starts_with(' ') && !inside.ends_with(' ');
                (tight || style == Style::Code).then_some((
                    inside,
                    style,
                    &inner[end + mark.len()..],
                ))
            });
        if let Some((inside, style, after)) = marked {
            let start = out.len();
            if style == Style::Code {
                out.push_str(inside);
                styles.push((start..out.len(), style));
            } else {
                // Marks inside marks, such as code in bold: what is inside decides how it looks.
                let (text, inner, pages) = inline(inside);
                out.push_str(&text);
                let moved = |range: Range<usize>| start + range.start..start + range.end;
                let mut at = start;
                for (range, inner) in inner {
                    let range = moved(range);
                    if at < range.start {
                        styles.push((at..range.start, style));
                    }
                    at = range.end;
                    styles.push((range, inner));
                }
                if at < out.len() {
                    styles.push((at..out.len(), style));
                }
                links.extend(pages.into_iter().map(|(range, url)| (moved(range), url)));
            }
            rest = after;
            continue;
        }
        if next == '['
            && let Some((label, after)) = rest[1..].split_once("](")
            && let Some((url, after)) = after.split_once(')')
            && !label.contains(['[', '\n'])
            && !url.contains(char::is_whitespace)
        {
            let start = out.len();
            out.push_str(label);
            // Only pages: an answer can't open a file or a program.
            if url.starts_with("https://") || url.starts_with("http://") {
                if !label.is_empty() {
                    styles.push((start..out.len(), Style::Link));
                    links.push((start..out.len(), url.to_string()));
                }
            } else if label != url {
                out.push_str(&format!(" ({url})"));
            }
            rest = after;
            continue;
        }
        out.push(next);
        rest = &rest[next.len_utf8()..];
    }
    (out, styles, links)
}

/// Whether `text` is read from right to left: its first letter decides.
pub fn right_to_left(text: &str) -> bool {
    text.chars().find(|c| c.is_alphabetic()).is_some_and(
        |c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}'),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(Kind, String)> {
        parse(text)
            .into_iter()
            .map(|block| (block.kind, block.text))
            .collect()
    }

    #[test]
    fn takes_an_answer_apart() {
        let text = "## Why\nIt is **blue**\nup there.\n\n- one\n  - two\n2. three\n---\n> said\n\n```rust\nlet a = 1;\n\n# b\n```\nafter";
        let entry = |mark: &str, depth| Kind::Entry(mark.into(), depth);
        assert_eq!(
            kinds(text),
            [
                (Kind::Heading, "Why".into()),
                (Kind::Paragraph, "It is blue\nup there.".into()),
                (entry("•", 0), "one".into()),
                (entry("•", 1), "two".into()),
                (entry("2.", 0), "three".into()),
                (Kind::Quote, "said".into()),
                (Kind::Code, "let a = 1;\n\n# b".into()),
                (Kind::Paragraph, "after".into()),
            ]
        );
    }

    #[test]
    fn marks_become_styles() {
        let text =
            "a **b c** `d*e*` *f* snake_case_name 2*3*4 [x](https://x.y) [z](file:z) \\*g\\*";
        let (out, styles, links) = inline(text);
        assert_eq!(out, "a b c d*e* f snake_case_name 2*3*4 x z (file:z) *g*");
        assert_eq!(links.len(), 1);
        assert_eq!(
            (&out[links[0].0.clone()], links[0].1.as_str()),
            ("x", "https://x.y")
        );
        let styled: Vec<(&str, Style)> = styles
            .iter()
            .map(|(range, style)| (&out[range.clone()], *style))
            .collect();
        assert_eq!(
            styled,
            [
                ("b c", Style::Bold),
                ("d*e*", Style::Code),
                ("f", Style::Italic),
                ("x", Style::Link)
            ]
        );
    }

    #[test]
    fn marks_go_inside_marks() {
        let (out, styles, links) = inline("**`#FFF`** **a [b](https://b.c) c** *`x` y*");
        assert_eq!(out, "#FFF a b c x y");
        let styled: Vec<_> = styles
            .iter()
            .map(|(range, style)| (&out[range.clone()], *style))
            .collect();
        assert_eq!(
            styled,
            [
                ("#FFF", Style::Code),
                ("a ", Style::Bold),
                ("b", Style::Link),
                (" c", Style::Bold),
                ("x", Style::Code),
                (" y", Style::Italic),
            ]
        );
        assert_eq!(&out[links[0].0.clone()], "b");
    }

    /// An answer is drawn at every length it has while it comes.
    #[test]
    fn an_unfinished_answer_is_fine() {
        let text = "# é **b** `c` [l](u)\n```\nكود **x\n```\n1. ٣ _a_";
        for (end, _) in text.char_indices() {
            for block in parse(&text[..end]) {
                for (range, _) in block.styles {
                    assert!(block.text.get(range).is_some());
                }
            }
        }
        assert_eq!(kinds("```\na")[0], (Kind::Code, "a".into()));
    }

    #[test]
    fn knows_the_direction() {
        assert!(right_to_left("1. مرحبا world") && !right_to_left("hello مرحبا"));
        assert!(!right_to_left("123"));
    }
}
