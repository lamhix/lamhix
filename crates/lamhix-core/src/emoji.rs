//! Emoji search: `:` then a word (`:fire`, `:thumbs`, `:قلب`). Enter copies the emoji.

use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first switches to emoji search.
pub const PREFIX: &str = ":";
const LIMIT: usize = 80;

/// Emoji rows for a query that starts with [`PREFIX`]; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    frecency: &Frecency,
    now: u64,
) -> Option<Vec<Item>> {
    let words = query.trim_start().strip_prefix(PREFIX)?.trim();
    // ":قلب": a word in another language, as the English words of emoji names.
    let words = match crate::lang::get().emoji(words) {
        // Unless it is a word of the English names too, such as "pan".
        Some(english) if !(words.is_ascii() && is_english(words)) => english,
        _ => words,
    };

    let mut scored: Vec<(&'static emojis::Emoji, f32)> = emojis::iter()
        .filter_map(|emoji| {
            let id = format!("emoji:{}", emoji.as_str());
            let texts = std::iter::once(emoji.name()).chain(emoji.shortcodes());
            let score = searcher.score(words, texts, &id, frecency, now)?;
            Some((emoji, score))
        })
        .collect();
    // Equal scores: the shorter name is the tighter match ("fire" before "heart on fire");
    // after that Unicode's order (smileys first), as the sort is stable.
    let searching = !words.is_empty();
    scored.sort_by(|(ea, a), (eb, b)| {
        b.total_cmp(a).then_with(|| {
            if searching {
                ea.name().len().cmp(&eb.name().len())
            } else {
                std::cmp::Ordering::Equal
            }
        })
    });
    Some(
        scored
            .into_iter()
            .take(LIMIT)
            .map(|(emoji, _)| item(emoji))
            .collect(),
    )
}

/// Whether the name or a shortcode of an emoji has this word.
fn is_english(word: &str) -> bool {
    let has = |text: &str| {
        let mut parts = text.split(|c: char| !c.is_alphanumeric());
        parts.any(|part| part.eq_ignore_ascii_case(word))
    };
    emojis::iter().any(|emoji| has(emoji.name()) || emoji.shortcodes().any(has))
}

fn item(emoji: &emojis::Emoji) -> Item {
    let mut name = emoji.name().to_string();
    if let Some(first) = name.get_mut(0..1) {
        first.make_ascii_uppercase();
    }
    let mut item = Item::new(
        format!("emoji:{}", emoji.as_str()),
        name,
        Action::Paste(emoji.as_str().to_string()),
    )
    .kind("Emoji")
    .glyph(Glyph::Text(emoji.as_str().to_string()))
    .highlighted();
    if let Some(code) = emoji.shortcode() {
        item = item.subtitle(format!(":{code}:"));
    }
    item
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str) -> Option<String> {
        let found = search(&mut Searcher::default(), query, &Frecency::default(), 0)?;
        found.first().map(|item| match &item.action {
            Action::Paste(text) => text.clone(),
            _ => unreachable!(),
        })
    }

    #[test]
    fn finds_emoji_by_name_shortcode_and_arabic() {
        assert_eq!(first(":fire").as_deref(), Some("🔥"));
        assert_eq!(first(":thumbsup").as_deref(), Some("👍"));
        assert_eq!(first(":نار").as_deref(), Some("🔥"));
        assert_eq!(first(":قهوة").as_deref(), Some("☕"));
    }

    #[test]
    fn only_answers_the_prefix() {
        assert!(first("fire").is_none());
        let all = search(&mut Searcher::default(), ":", &Frecency::default(), 0).unwrap();
        assert_eq!(all.len(), LIMIT);
    }
}
