use std::collections::BTreeMap;

use jiff::Zoned;

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

pub const PREFIX: &str = ";";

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

pub fn get(
    name: &str,
    snippets: &BTreeMap<String, String>,
    clipboard: Option<&str>,
) -> Option<Item> {
    let (name, text) = snippets.get_key_value(name)?;
    Some(item(name, text, clipboard))
}

pub const TRIGGERS: [char; 2] = [';', '؛'];

const KEEP: usize = 48;

pub fn keywords(snippets: &BTreeMap<String, String>) -> Vec<String> {
    snippets
        .keys()
        .filter(|name| !name.is_empty() && !name.chars().any(char::is_whitespace))
        .map(|name| name.to_lowercase())
        .collect()
}

pub fn by_keyword<'a>(snippets: &'a BTreeMap<String, String>, keyword: &str) -> Option<&'a str> {
    snippets
        .iter()
        .find(|(name, _)| name.to_lowercase() == keyword)
        .map(|(_, text)| text.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expansion {
    pub keyword: String,
    pub erase: usize,
    pub then_space: bool,
}

#[derive(Debug, Default)]
pub struct Typed {
    chars: Vec<char>,
}

impl Typed {
    pub const fn new() -> Self {
        Self { chars: Vec::new() }
    }

    pub fn reset(&mut self) {
        self.chars.clear();
    }

    pub fn backspace(&mut self) {
        self.chars.pop();
    }

    pub fn push(&mut self, c: char, keywords: &[String]) -> Option<Expansion> {
        let found = if c == ' ' {
            self.keyword_at_end(keywords, true)
                .map(|(keyword, erase)| Expansion {
                    keyword,
                    erase,
                    then_space: true,
                })
        } else {
            self.chars.push(c);
            if self.chars.len() > KEEP {
                self.chars.drain(..self.chars.len() - KEEP);
            }
            self.keyword_at_end(keywords, false)
                .map(|(keyword, erase)| Expansion {
                    keyword,
                    erase,
                    then_space: false,
                })
        };
        match found {
            Some(expansion) => {
                self.reset();
                Some(expansion)
            }
            None => {
                if c == ' ' {
                    self.chars.push(c);
                }
                None
            }
        }
    }

    fn keyword_at_end(&self, keywords: &[String], ambiguous: bool) -> Option<(String, usize)> {
        let at = self.chars.iter().rposition(|c| TRIGGERS.contains(c))?;
        if at > 0 && self.chars[at - 1].is_alphanumeric() {
            return None;
        }
        let word: String = self.chars[at + 1..]
            .iter()
            .collect::<String>()
            .to_lowercase();
        if word.is_empty() || !keywords.contains(&word) {
            return None;
        }
        let longer = keywords
            .iter()
            .any(|k| k.len() > word.len() && k.starts_with(&word));
        (longer == ambiguous).then(|| (word, self.chars.len() - at))
    }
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

    fn type_all(typed: &mut Typed, text: &str, keywords: &[String]) -> Option<Expansion> {
        let mut last = None;
        for c in text.chars() {
            last = typed.push(c, keywords);
        }
        last
    }

    #[test]
    fn keywords_expand_as_typed() {
        let mut snippets = snippets();
        snippets.insert("Signature".into(), "Sam, Lamhix".into());
        snippets.insert("two words".into(), "skipped".into());
        let keywords = keywords(&snippets);
        assert_eq!(keywords.len(), 4);
        assert_eq!(by_keyword(&snippets, "signature"), Some("Sam, Lamhix"));

        let mut typed = Typed::default();
        let found = type_all(&mut typed, "hello ;ADDR", &keywords).unwrap();
        assert_eq!(
            (found.keyword.as_str(), found.erase, found.then_space),
            ("addr", 5, false)
        );
        assert!(type_all(&mut typed, "؛today", &keywords).is_some());
        assert_eq!(type_all(&mut typed, ";sig", &keywords), None);
        let found = typed.push(' ', &keywords).unwrap();
        assert_eq!(
            (found.keyword.as_str(), found.erase, found.then_space),
            ("sig", 4, true)
        );
        assert!(type_all(&mut typed, ";signature", &keywords).is_some());
        assert_eq!(type_all(&mut typed, "a;addr", &keywords), None);
        typed.reset();
        assert_eq!(type_all(&mut typed, ";nope ", &keywords), None);
        typed.reset();
        type_all(&mut typed, ";adx", &keywords);
        typed.backspace();
        assert!(typed.push('d', &keywords).is_none());
        assert!(typed.push('r', &keywords).is_some());
    }
}
