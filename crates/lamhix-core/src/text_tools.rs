//! Text tools: `json …` formats JSON, `sha256 …` hashes, `case …` converts the case,
//! `count …` counts. Typed alone, each works on the last thing you copied.

use md5::Md5;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};

use crate::items::{Action, Glyph, Item};

/// Tool rows for `query`. `clip` is the latest clipboard text, used when the tool's name
/// is typed with nothing after it.
pub fn answers(query: &str, clip: Option<&str>) -> Vec<Item> {
    let query = query.trim_start();
    let (name, typed) = match query.split_once(' ') {
        Some((name, rest)) => (name, rest.trim()),
        None => (query, ""),
    };
    let name = name.to_lowercase();
    if !TOOLS.contains(&name.as_str()) {
        return Vec::new();
    }
    let (input, from_clip) = if typed.is_empty() {
        match clip.map(str::trim).filter(|c| !c.is_empty()) {
            Some(clip) => (clip, true),
            None => return Vec::new(),
        }
    } else {
        (typed, false)
    };
    let mut items = match name.as_str() {
        "json" => json(input, true),
        "jsonmin" => json(input, false),
        "md5" => vec![hash_row("md5", hex(&Md5::digest(input)))],
        "sha1" => vec![hash_row("sha1", hex(&Sha1::digest(input)))],
        "sha256" => vec![hash_row("sha256", hex(&Sha256::digest(input)))],
        "sha512" => vec![hash_row("sha512", hex(&Sha512::digest(input)))],
        "hash" => vec![
            hash_row("sha256", hex(&Sha256::digest(input))),
            hash_row("sha1", hex(&Sha1::digest(input))),
            hash_row("md5", hex(&Md5::digest(input))),
        ],
        "case" => cases(input),
        "upper" => vec![row("upper", input.to_uppercase(), "UPPER CASE")],
        "lower" => vec![row("lower", input.to_lowercase(), "lower case")],
        "count" => vec![count(input)],
        "reverse" => vec![row("reverse", input.chars().rev().collect(), "Reversed")],
        "trim" => vec![row("trim", squeeze(input), "Extra spaces removed")],
        _ => Vec::new(),
    };
    if from_clip {
        for item in &mut items {
            let what = item.subtitle.take().unwrap_or_default();
            item.subtitle = Some(format!("{what}, of the copied text"));
        }
    }
    items
}

const TOOLS: &[&str] = &[
    "json", "jsonmin", "md5", "sha1", "sha256", "sha512", "hash", "case", "upper", "lower",
    "count", "reverse", "trim",
];

fn row(id: &str, text: String, subtitle: &str) -> Item {
    // The title is one line; Enter copies the whole result.
    let title = one_line(&text);
    Item::new(format!("text:{id}"), title, Action::Copy(text))
        .subtitle(subtitle)
        .kind("Text")
        .glyph(Glyph::Text("¶".into()))
}

fn hash_row(name: &str, digest: String) -> Item {
    row(name, digest, &name.to_uppercase())
}

fn one_line(text: &str) -> String {
    const MAX: usize = 160;
    let flat: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(MAX) {
        Some((cut, _)) => format!("{}…", &flat[..cut]),
        None => flat,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn json(input: &str, pretty: bool) -> Vec<Item> {
    match serde_json::from_str::<serde_json::Value>(input) {
        Ok(value) => {
            let text = if pretty {
                serde_json::to_string_pretty(&value)
            } else {
                serde_json::to_string(&value)
            }
            .unwrap_or_default();
            let lines = text.lines().count();
            let what = if pretty {
                format!("Formatted JSON, {lines} lines")
            } else {
                "Minified JSON".to_string()
            };
            vec![row(if pretty { "json" } else { "jsonmin" }, text, &what)]
        }
        Err(err) => vec![
            Item::new(
                "text:json-error",
                "Not valid JSON",
                Action::Copy(err.to_string()),
            )
            .subtitle(err.to_string())
            .kind("Text")
            .glyph(Glyph::Text("!".into())),
        ],
    }
}

/// Words of `text`, split on spaces, punctuation and camelCase humps.
fn words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut previous: Option<char> = None;
    for c in text.chars() {
        if !c.is_alphanumeric() {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous = None;
            continue;
        }
        if c.is_uppercase() && previous.is_some_and(|p| p.is_lowercase() || p.is_numeric()) {
            words.push(std::mem::take(&mut current));
        }
        current.push(c);
        previous = Some(c);
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(first) => first
            .to_uppercase()
            .chain(chars.flat_map(char::to_lowercase))
            .collect(),
        None => String::new(),
    }
}

fn cases(input: &str) -> Vec<Item> {
    let words = words(input);
    if words.is_empty() {
        return Vec::new();
    }
    let lower: Vec<String> = words.iter().map(|w| w.to_lowercase()).collect();
    let camel: String = lower
        .iter()
        .enumerate()
        .map(|(i, w)| if i == 0 { w.clone() } else { capitalized(w) })
        .collect();
    vec![
        row(
            "title",
            words
                .iter()
                .map(|w| capitalized(w))
                .collect::<Vec<_>>()
                .join(" "),
            "Title Case",
        ),
        row("camel", camel, "camelCase"),
        row(
            "pascal",
            words.iter().map(|w| capitalized(w)).collect(),
            "PascalCase",
        ),
        row("snake", lower.join("_"), "snake_case"),
        row("kebab", lower.join("-"), "kebab-case"),
        row("constant", lower.join("_").to_uppercase(), "CONSTANT_CASE"),
        row("upper", input.to_uppercase(), "UPPER CASE"),
        row("lower", input.to_lowercase(), "lower case"),
    ]
}

fn count(input: &str) -> Item {
    let characters = input.chars().count();
    let words = input.split_whitespace().count();
    let lines = input.lines().count().max(1);
    let plural = |n: usize, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    let summary = format!(
        "{}, {}, {}",
        plural(characters, "character"),
        plural(words, "word"),
        plural(lines, "line")
    );
    Item::new("text:count", summary.clone(), Action::Copy(summary))
        .subtitle("Count")
        .kind("Text")
        .glyph(Glyph::Text("#".into()))
}

fn squeeze(input: &str) -> String {
    input
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copied(query: &str, clip: Option<&str>) -> Vec<String> {
        answers(query, clip)
            .into_iter()
            .map(|item| match item.action {
                Action::Copy(text) => text,
                other => panic!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn formats_json() {
        assert_eq!(
            copied("json {\"a\":[1,2]}", None),
            vec!["{\n  \"a\": [\n    1,\n    2\n  ]\n}"]
        );
        assert_eq!(copied("jsonmin { \"a\" : 1 }", None), vec!["{\"a\":1}"]);
        assert_eq!(answers("json {oops", None)[0].title, "Not valid JSON");
    }

    #[test]
    fn hashes() {
        assert_eq!(
            copied("md5 abc", None),
            vec!["900150983cd24fb0d6963f7d28e17f72"]
        );
        assert_eq!(
            copied("sha1 abc", None),
            vec!["a9993e364706816aba3e25717850c26c9cd0d89d"]
        );
        assert_eq!(
            copied("sha256 abc", None),
            vec!["ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"]
        );
        assert_eq!(copied("hash abc", None).len(), 3);
    }

    #[test]
    fn converts_case() {
        let all = copied("case helloWorld foo-bar", None);
        assert_eq!(all[0], "Hello World Foo Bar");
        assert_eq!(all[1], "helloWorldFooBar");
        assert_eq!(all[2], "HelloWorldFooBar");
        assert_eq!(all[3], "hello_world_foo_bar");
        assert_eq!(all[4], "hello-world-foo-bar");
        assert_eq!(all[5], "HELLO_WORLD_FOO_BAR");
    }

    #[test]
    fn uses_the_clipboard_when_nothing_is_typed() {
        assert_eq!(copied("upper", Some("abc")), vec!["ABC"]);
        assert!(
            answers("upper", Some("abc"))[0]
                .subtitle
                .as_deref()
                .unwrap()
                .ends_with("of the copied text")
        );
        assert!(answers("upper", None).is_empty());
    }

    #[test]
    fn counts_and_stays_quiet_otherwise() {
        assert_eq!(
            copied("count hello big world", None),
            vec!["15 characters, 3 words, 1 line"]
        );
        assert!(answers("chrome", Some("x")).is_empty());
        assert!(answers("jsonx {}", None).is_empty());
    }
}
