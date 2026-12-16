//! Emoji search: `:` then a word (`:fire`, `:thumbs`, `:قلب`). Enter copies the emoji.

use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first switches to emoji search.
pub const PREFIX: &str = ":";
const LIMIT: usize = 80;

/// Arabic words for common emoji, to the English words in their names.
/// Keys normalized (see `layouts::normalize_arabic`).
const ARABIC: &[(&str, &str)] = &[
    ("قلب", "heart"),
    ("حب", "heart"),
    ("ضحك", "joy"),
    ("ضحكه", "laughing"),
    ("ابتسامه", "smile"),
    ("بكاء", "crying"),
    ("حزن", "sad"),
    ("نار", "fire"),
    ("تمام", "thumbs up"),
    ("لايك", "thumbs up"),
    ("صح", "check mark"),
    ("غلط", "cross mark"),
    ("نجمه", "star"),
    ("شمس", "sun"),
    ("قمر", "moon"),
    ("مطر", "rain"),
    ("ورده", "rose"),
    ("قهوه", "coffee"),
    ("شاي", "tea"),
    ("اكل", "food"),
    ("قطه", "cat"),
    ("كلب", "dog"),
    ("سياره", "car"),
    ("طياره", "airplane"),
    ("بيت", "house"),
    ("هديه", "gift"),
    ("احتفال", "party"),
    ("صلاه", "folded hands"),
    ("دعاء", "folded hands"),
    ("تفكير", "thinking"),
    ("غضب", "angry"),
    ("خوف", "fearful"),
    ("تصفيق", "clapping"),
    ("عضلات", "flexed biceps"),
    ("كتاب", "book"),
    ("فلوس", "money"),
    ("مال", "money"),
    ("ساعه", "clock"),
    ("هاتف", "phone"),
    ("جوال", "phone"),
    ("كمبيوتر", "computer"),
    ("علم فلسطين", "flag palestinian"),
    ("فلسطين", "palestinian"),
];

/// Emoji rows for a query that starts with [`PREFIX`]; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    frecency: &Frecency,
    now: u64,
) -> Option<Vec<Item>> {
    let words = query.trim_start().strip_prefix(PREFIX)?.trim();
    let normalized = crate::layouts::normalize_arabic(words);
    let words = ARABIC
        .iter()
        .find(|(arabic, _)| *arabic == normalized)
        .map_or(words, |(_, english)| *english);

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
