//! Snippets: saved text pasted into whatever you were typing in. Type a snippet's name,
//! or `;` to browse them all. Placeholders: {date}, {time}, {datetime}, {clipboard}, {uuid}.
//!
//! Defined under `[snippets]` in settings.toml.

use std::collections::BTreeMap;

use jiff::Zoned;

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first lists snippets.
pub const PREFIX: &str = ";";

/// Fill in placeholders. `clipboard` is the latest copied text, if known.
pub fn expand(text: &str, clipboard: Option<&str>) -> String {
    let mut out = text.to_string();
    if out.contains('{') {
        let now = Zoned::now();
        for (key, value) in [
            ("{date}", now.strftime("%Y-%m-%d").to_string()),
            ("{time}", now.strftime("%H:%M").to_string()),
            ("{datetime}", now.strftime("%Y-%m-%d %H:%M").to_string()),
            ("{clipboard}", clipboard.unwrap_or_default().to_string()),
        ] {
            out = out.replace(key, &value);
        }
        while out.contains("{uuid}") {
            out = out.replacen("{uuid}", &crate::tools::uuid_v4(), 1);
        }
    }
    out
}

fn item(name: &str, text: &str, clipboard: Option<&str>) -> Item {
    let expanded = expand(text, clipboard);
    let preview: String = expanded
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(100)
        .collect();
    Item::new(format!("snippet:{name}"), name, Action::Paste(expanded))
        .subtitle(preview)
        .kind("Snippet")
        .glyph(Glyph::Text("✎".into()))
        .highlighted()
}

/// All snippets for a `;` query (filtered by what follows); `None` for other queries.
pub fn browse(
    searcher: &mut Searcher,
    query: &str,
    snippets: &BTreeMap<String, String>,
    clipboard: Option<&str>,
) -> Option<Vec<Item>> {
    let rest = query.trim_start().strip_prefix(PREFIX)?.trim();
    let frecency = crate::frecency::Frecency::default();
    let mut scored: Vec<(&String, &String, f32)> = snippets
        .iter()
        .filter_map(|(name, text)| {
            let score = searcher.score(rest, [name.as_str(), text.as_str()], "", &frecency, 0)?;
            Some((name, text, score))
        })
        .collect();
    scored.sort_by(|a, b| b.2.total_cmp(&a.2));
    Some(
        scored
            .into_iter()
            .map(|(name, text, _)| item(name, text, clipboard))
            .collect(),
    )
}

/// Snippets whose name starts with `query`, exact name first (shown with other results).
pub fn named(
    query: &str,
    snippets: &BTreeMap<String, String>,
    clipboard: Option<&str>,
) -> Vec<Item> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(&String, &String)> = snippets
        .iter()
        .filter(|(name, _)| name.to_lowercase().starts_with(&query))
        .collect();
    found.sort_by_key(|(name, _)| (name.to_lowercase() != query, name.len()));
    found
        .into_iter()
        .map(|(name, text)| item(name, text, clipboard))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snippets() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("sig".into(), "Best,\nSam".into()),
            ("addr".into(), "Amman, Jordan".into()),
            ("today".into(), "Today is {date}".into()),
        ])
    }

    #[test]
    fn expands_placeholders() {
        assert_eq!(expand("a {clipboard} b", Some("X")), "a X b");
        assert_eq!(expand("{date}", None).len(), 10);
        let two = expand("{uuid} {uuid}", None);
        let (a, b) = two.split_once(' ').unwrap();
        assert_ne!(a, b);
        assert_eq!(expand("no placeholders", None), "no placeholders");
    }

    #[test]
    fn finds_by_name_or_browses() {
        let found = named("sig", &snippets(), None);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].action, Action::Paste("Best,\nSam".into()));
        assert!(named("x", &snippets(), None).is_empty());
        let all = browse(&mut Searcher::default(), ";", &snippets(), None).unwrap();
        assert_eq!(all.len(), 3);
        let amman = browse(&mut Searcher::default(), "; amman", &snippets(), None).unwrap();
        assert_eq!(amman[0].title, "addr");
        assert!(browse(&mut Searcher::default(), "sig", &snippets(), None).is_none());
    }
}
