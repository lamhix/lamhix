//! Finding a setting by what is typed on the settings screen.
//!
//! Every word typed has to be somewhere in the setting: at the start of a word of its title,
//! its section, its help or its other names. Nothing fuzzy: the help is whole sentences, and
//! the letters of any short word are somewhere in them.

use crate::lang::fold;

/// What a setting can be found by.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Texts {
    pub title: String,
    /// Other names for it, and what can be chosen.
    pub words: String,
    /// The section it is in, and the group there.
    pub section: String,
    pub help: String,
}

/// Indices of the settings that `query` finds, best first; those as good as each other stay
/// in their order. Nothing for an empty query.
pub fn find(query: &str, settings: &[Texts]) -> Vec<usize> {
    let folded: Vec<Texts> = settings.iter().map(Texts::folded).collect();
    let found = matches(&fold(query), &folded);
    if !found.is_empty() {
        return found;
    }
    // Typed with another keyboard on, or in another language.
    crate::layouts::query_variants(query)
        .iter()
        .map(|variant| matches(&fold(variant), &folded))
        .find(|found| !found.is_empty())
        .unwrap_or_default()
}

fn matches(query: &str, settings: &[Texts]) -> Vec<usize> {
    if query.is_empty() {
        return Vec::new();
    }
    let scored = settings.iter().enumerate();
    let mut scored: Vec<(usize, u32)> = scored
        .filter_map(|(ix, texts)| Some((ix, texts.score(query)?)))
        .collect();
    // A stable sort: the rest stays in order.
    scored.sort_by_key(|(_, score)| std::cmp::Reverse(*score));
    scored.into_iter().map(|(ix, _)| ix).collect()
}

impl Texts {
    fn folded(&self) -> Self {
        Self {
            title: fold(&self.title),
            words: fold(&self.words),
            section: fold(&self.section),
            help: fold(&self.help),
        }
    }

    /// How well a query fits, both folded; `None` if a word of it is nowhere.
    fn score(&self, query: &str) -> Option<u32> {
        let mut score = match () {
            _ if self.title == query => 200,
            _ if self.title.starts_with(query) => 100,
            _ => 0,
        };
        for word in query.split_whitespace() {
            score += match () {
                _ if begins_a_word(&self.title, word) => 50,
                _ if begins_a_word(&self.words, word) => 30,
                // "board" for the clipboard; one or two letters are in almost any title.
                _ if word.chars().count() > 2 && self.title.contains(word) => 20,
                _ if begins_a_word(&self.section, word) => 10,
                _ if begins_a_word(&self.help, word) => 1,
                _ => return None,
            };
        }
        Some(score)
    }
}

/// Whether a word in `text` begins with `word`. Chinese and Japanese have no spaces to tell
/// where one begins, so what isn't ASCII may be anywhere.
fn begins_a_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(at, _)| {
        !word.is_ascii()
            || !text[..at]
                .chars()
                .next_back()
                .is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preferences::{FIELDS, Section};

    fn found(query: &str) -> Vec<&'static str> {
        let texts: Vec<Texts> = FIELDS.iter().map(|field| field.texts()).collect();
        let found = find(query, &texts).into_iter();
        found.map(|ix| FIELDS[ix].key).collect()
    }

    #[test]
    fn the_title_comes_first() {
        assert_eq!(found("theme")[0], "theme");
        assert_eq!(found("hotkey")[0], "hotkey");
        assert_eq!(found("update")[0], "auto_update");
        // "Search the web" and "Web search" both have the two words; one begins with them.
        assert_eq!(found("search web")[..2], ["search_engine", "ai_web"]);
        assert_eq!(found("web se")[0], "search_engine");
        assert_eq!(found("  THEME "), found("theme"));
    }

    #[test]
    fn every_setting_is_found_by_its_title() {
        for field in FIELDS {
            assert_eq!(found(field.label)[0], field.key, "{}", field.label);
        }
    }

    #[test]
    fn other_names_and_choices_find_it() {
        for (query, key) in [
            ("color", "accent"),
            ("purple", "accent"),
            ("dark mode", "theme"),
            ("startup", "@autostart"),
            ("shortcut", "hotkey"),
            ("duckduckgo", "search_engine"),
            ("spanish", "translate_to"),
            ("español", "translate_to"),
            ("espanol", "translate_to"),
            ("position", "open_at"),
            ("margin", "window_gap"),
            ("chatgpt", "ai"),
            ("history", "clipboard_history"),
            ("sync", "share_copies"),
        ] {
            assert_eq!(found(query).first(), Some(&key), "{query}");
        }
    }

    #[test]
    fn a_section_finds_what_is_in_it() {
        let all = found("computers");
        for field in crate::preferences::fields(Section::Computers) {
            assert!(all.contains(&field.key), "{}", field.key);
        }
    }

    #[test]
    fn every_word_has_to_be_there() {
        assert!(found("theme zebra").is_empty());
        assert!(found("").is_empty());
        assert!(found("   ").is_empty());
        // Inside a word of the help ("the logo") is not enough.
        assert!(found("ogo").is_empty());
    }

    #[test]
    fn your_own_words_in_any_language() {
        let entry = |title: &str, help: &str| Texts {
            title: title.into(),
            help: help.into(),
            ..Texts::default()
        };
        let own = [
            entry("sig", "Best regards,\nSam"),
            entry("addr", "東京都千代田区"),
            entry("Écran", "C++ (draft)"),
        ];
        assert_eq!(find("regards", &own), [0]);
        assert_eq!(find("sam", &own), [0]);
        assert_eq!(find("千代田", &own), [1]);
        assert_eq!(find("ecran", &own), [2]);
        assert_eq!(find("c++", &own), [2]);
        assert_eq!(find("(dra", &own), [2]);
    }
}
