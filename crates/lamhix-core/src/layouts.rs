//! Typing in the wrong keyboard layout, and searching in Arabic.
//!
//! People who type in two languages often start typing with the other layout still on:
//! "ؤاقخةث" is what "chrome" looks like on an Arabic keyboard, "срщьу" on a Russian one.
//! [`query_variants`] turns such a query back into what the keys spelled in US QWERTY, and
//! maps common Arabic words ("إعدادات", "حاسبة") to the English app names they mean.

/// Keys of other layouts, as the US QWERTY letter in the same position. Unshifted keys,
/// plus the shifted Arabic letters people reach for.
const LAYOUTS: &[(&str, &[(&str, char)])] = &[
    (
        "arabic",
        &[
            // Ligatures first: one key types two characters.
            ("لا", 'b'),
            ("لأ", 'g'),
            ("لإ", 't'),
            ("لآ", 'b'),
            ("ض", 'q'),
            ("ص", 'w'),
            ("ث", 'e'),
            ("ق", 'r'),
            ("ف", 't'),
            ("غ", 'y'),
            ("ع", 'u'),
            ("ه", 'i'),
            ("خ", 'o'),
            ("ح", 'p'),
            ("ج", '['),
            ("د", ']'),
            ("ش", 'a'),
            ("س", 's'),
            ("ي", 'd'),
            ("ب", 'f'),
            ("ل", 'g'),
            ("ا", 'h'),
            ("أ", 'h'),
            ("ت", 'j'),
            ("ن", 'k'),
            ("م", 'l'),
            ("ك", ';'),
            ("ط", '\''),
            ("ئ", 'z'),
            ("ء", 'x'),
            ("ؤ", 'c'),
            ("ر", 'v'),
            ("ى", 'n'),
            ("آ", 'n'),
            ("ة", 'm'),
            ("و", ','),
            ("ز", '.'),
            ("ظ", '/'),
            ("ذ", '`'),
            ("إ", 'y'),
        ],
    ),
    (
        "russian",
        &[
            ("й", 'q'),
            ("ц", 'w'),
            ("у", 'e'),
            ("к", 'r'),
            ("е", 't'),
            ("н", 'y'),
            ("г", 'u'),
            ("ш", 'i'),
            ("щ", 'o'),
            ("з", 'p'),
            ("х", '['),
            ("ъ", ']'),
            ("ф", 'a'),
            ("ы", 's'),
            ("в", 'd'),
            ("а", 'f'),
            ("п", 'g'),
            ("р", 'h'),
            ("о", 'j'),
            ("л", 'k'),
            ("д", 'l'),
            ("ж", ';'),
            ("э", '\''),
            ("я", 'z'),
            ("ч", 'x'),
            ("с", 'c'),
            ("м", 'v'),
            ("и", 'b'),
            ("т", 'n'),
            ("ь", 'm'),
            ("б", ','),
            ("ю", '.'),
            ("ё", '`'),
        ],
    ),
    (
        "greek",
        &[
            ("ς", 'w'),
            ("ε", 'e'),
            ("ρ", 'r'),
            ("τ", 't'),
            ("υ", 'y'),
            ("θ", 'u'),
            ("ι", 'i'),
            ("ο", 'o'),
            ("π", 'p'),
            ("α", 'a'),
            ("σ", 's'),
            ("δ", 'd'),
            ("φ", 'f'),
            ("γ", 'g'),
            ("η", 'h'),
            ("ξ", 'j'),
            ("κ", 'k'),
            ("λ", 'l'),
            ("ζ", 'z'),
            ("χ", 'x'),
            ("ψ", 'c'),
            ("ω", 'v'),
            ("β", 'b'),
            ("ν", 'n'),
            ("μ", 'm'),
        ],
    ),
];

/// Arabic words for apps, to the English words their names contain.
/// Keys are normalized (see [`normalize_arabic`]).
const ARABIC_ALIASES: &[(&str, &str)] = &[
    ("اعدادات", "settings"),
    ("الاعدادات", "settings"),
    ("حاسبه", "calculator"),
    ("اله حاسبه", "calculator"),
    ("الحاسبه", "calculator"),
    ("مفكره", "notepad"),
    ("ملاحظات", "notes"),
    ("رسام", "paint"),
    ("كاميرا", "camera"),
    ("الكاميرا", "camera"),
    ("صور", "photos"),
    ("الصور", "photos"),
    ("ساعه", "clock"),
    ("الساعه", "clock"),
    ("تقويم", "calendar"),
    ("التقويم", "calendar"),
    ("بريد", "mail"),
    ("البريد", "mail"),
    ("متجر", "store"),
    ("المتجر", "store"),
    ("طرفيه", "terminal"),
    ("موجه الاوامر", "command prompt"),
    ("مستكشف", "explorer"),
    ("مستكشف الملفات", "file explorer"),
    ("الملفات", "files"),
    ("لوحه التحكم", "control panel"),
    ("خرائط", "maps"),
    ("الخرائط", "maps"),
    ("طقس", "weather"),
    ("الطقس", "weather"),
    ("مسجل الصوت", "sound recorder"),
    ("قصاصه", "snipping"),
    ("اداه القصاصه", "snipping tool"),
    ("متصفح", "browser"),
    ("موسيقى", "music"),
    ("فيديو", "video"),
    ("ترجمه", "translate"),
    ("مساعده", "help"),
    ("مدير المهام", "task manager"),
    ("الالعاب", "games"),
    ("رسائل", "messages"),
    ("الرسائل", "messages"),
    ("تيرمنال", "terminal"),
];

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
    if query.is_empty() || query.is_ascii() {
        return variants;
    }

    let normalized = normalize_arabic(&query.to_lowercase());
    if normalized.chars().count() >= 2 {
        for (arabic, english) in ARABIC_ALIASES {
            if arabic.starts_with(normalized.as_str()) && !variants.iter().any(|v| v == english) {
                variants.push((*english).to_string());
            }
        }
    }

    for (_, keys) in LAYOUTS {
        if let Some(spelled) = respell(query, keys)
            && spelled != query
            && !variants.contains(&spelled)
        {
            variants.push(spelled);
        }
    }
    variants
}

/// Map every non-ASCII character of `text` through one layout; `None` if some character
/// isn't on it (so a Russian query isn't half-read as Arabic).
fn respell(text: &str, keys: &[(&str, char)]) -> Option<String> {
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
        let (prefix, key) = keys.iter().find(|(prefix, _)| rest.starts_with(prefix))?;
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
