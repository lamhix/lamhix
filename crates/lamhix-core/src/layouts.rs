//! Typing in the wrong keyboard layout, and searching in Arabic.
//!
//! People who type in two languages often start typing with the other layout still on:
//! "ؤاقخةث" is what "chrome" looks like on an Arabic keyboard, "срщьу" on a Russian one.
//! [`query_variants`] turns such a query back into what the keys spelled in US QWERTY, and
//! maps words for apps in other languages ("إعدادات", "حاسبة") to the English app names
//! they mean. The keyboards and words come from the language files (see `lang.rs`).

/// Unify spellings that people type interchangeably: alef forms, taa marbuta, alef maqsura,
/// and drop tatweel and short vowels.
pub fn normalize_arabic(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            'أ' | 'إ' | 'آ' => Some('ا'),
            'ة' => Some('ه'),
            'ى' => Some('ي'),
            'ـ' | '\u{064B}'..='\u{0652}' => None,
            _ => Some(c),
        })
        .collect()
}

/// What `query` might have meant, best guess first, never including `query` itself.
pub fn query_variants(query: &str) -> Vec<String> {
    let query = query.trim();
    let mut variants = Vec::new();
    if query.is_empty() {
        return variants;
    }
    let languages = crate::lang::get();

    let folded = crate::lang::fold(query);
    if folded.chars().count() >= 2 {
        for (word, english) in &languages.apps {
            if word.starts_with(folded.as_str()) && !variants.contains(english) {
                variants.push(english.clone());
            }
        }
    }

    if !query.is_ascii() {
        for keyboard in &languages.keyboards {
            if let Some(spelled) = respell(query, &keyboard.keys)
                && spelled != query
                && !variants.contains(&spelled)
            {
                variants.push(spelled);
            }
        }
    }
    variants
}

/// Map every non-ASCII character of `text` through one layout; `None` if some character
/// isn't on it (so a Russian query isn't half-read as Arabic).
fn respell(text: &str, keys: &[(String, char)]) -> Option<String> {
    let lower = text.to_lowercase();
    let mut rest = lower.as_str();
    let mut out = String::with_capacity(lower.len());
    let mut used_layout = false;
    while let Some(c) = rest.chars().next() {
        if c.is_ascii() {
            out.push(c);
            rest = &rest[1..];
            continue;
        }
        let (prefix, key) = keys
            .iter()
            .find(|(prefix, _)| rest.starts_with(prefix.as_str()))?;
        out.push(*key);
        rest = &rest[prefix.len()..];
        used_layout = true;
    }
    used_layout.then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_arabic_typed_on_the_wrong_layout() {
        assert_eq!(query_variants("ؤاقخةث"), vec!["chrome"]);
        // "لا" is one key: b.
        assert_eq!(query_variants("لاقشرث"), vec!["brave"]);
    }

    #[test]
    fn reads_other_layouts() {
        assert_eq!(query_variants("ыуеештпы"), vec!["settings"]);
        assert_eq!(query_variants("στεαμ"), vec!["steam"]);
    }

    #[test]
    fn maps_arabic_words_to_app_names() {
        assert!(query_variants("إعدادات").contains(&"settings".to_string()));
        assert!(query_variants("حاس").contains(&"calculator".to_string()));
        assert!(query_variants("آلة حاسبة").contains(&"calculator".to_string()));
    }

    #[test]
    fn leaves_ascii_and_mixed_scripts_alone() {
        assert!(query_variants("chrome").is_empty());
        assert!(query_variants("").is_empty());
        // Cyrillic and Arabic together fit no single layout.
        assert!(query_variants("ыؤ").is_empty());
    }

    #[test]
    fn normalizes_arabic_spellings() {
        assert_eq!(normalize_arabic("إعدادات"), "اعدادات");
        assert_eq!(normalize_arabic("آلة حاسبة"), "اله حاسبه");
        assert_eq!(normalize_arabic("مُستكشف"), "مستكشف");
    }
}
