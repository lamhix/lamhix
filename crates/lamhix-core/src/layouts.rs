use std::sync::RwLock;

use crate::hangul;
use crate::lang::Keyboard;

static INSTALLED: RwLock<String> = RwLock::new(String::new());

pub fn set_installed(installed: &str) {
    *INSTALLED.write().unwrap_or_else(|err| err.into_inner()) = installed.to_string();
}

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
            let latin = word.is_ascii();
            if !latin && word.starts_with(folded.as_str()) && !variants.contains(english) {
                variants.push(english.clone());
            }
        }
    }

    for spelled in on_other_keyboards(query) {
        if !variants.contains(&spelled) {
            variants.push(spelled);
        }
    }
    variants
}

pub fn on_other_keyboards(query: &str) -> Vec<String> {
    let query = query.trim();
    if query.is_ascii() {
        return Vec::new();
    }
    let installed = INSTALLED.read().unwrap_or_else(|err| err.into_inner());
    let yours = |k: &&Keyboard| !k.rare || k.place_in(&installed).is_some();
    let keyboards = crate::lang::get().keyboards.iter().filter(yours);
    keyboards
        .filter_map(|keyboard| respell(query, &keyboard.keys))
        .filter(|spelled| spelled != query)
        .collect()
}

pub fn app_words(query: &str) -> Vec<(&'static str, &'static str)> {
    let folded = crate::lang::fold(query);
    let apps = crate::lang::get().apps.iter();
    apps.filter(|(word, _)| word.is_ascii() && crate::lang::begins(word, &folded))
        .map(|(word, english)| (word.as_str(), english.as_str()))
        .collect()
}

fn respell(text: &str, keys: &[(String, char)]) -> Option<String> {
    let lower = hangul::split(&text.to_lowercase());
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
        rest = &rest[prefix.len()..];
        if prefix == LAM_ALEF && *key == 'b' && is_g_and_h(&out, next_key(rest, keys)) {
            out.push_str("gh");
        } else {
            out.push(key.to_ascii_lowercase());
        }
        used_layout = true;
    }
    used_layout.then_some(out)
}

const LAM_ALEF: &str = "لا";

fn next_key(rest: &str, keys: &[(String, char)]) -> Option<char> {
    let first = rest.chars().next()?;
    let key = if first.is_ascii_alphabetic() {
        first
    } else {
        keys.iter().find(|(typed, _)| rest.starts_with(typed))?.1
    };
    key.is_ascii_alphabetic().then(|| key.to_ascii_lowercase())
}

fn is_g_and_h(before: &str, next: Option<char>) -> bool {
    let mut back = before.chars().rev().map(|c| c.to_ascii_lowercase());
    let (last, second, third) = (back.next(), back.next(), back.next());
    match last {
        Some('i') => {
            next == Some('t')
                || second == Some('e')
                || (next.is_none() && matches!(second, Some('h' | 's' | 'n')))
        }
        Some('u') => match second {
            Some('a') => !matches!(next, Some('u' | 'r')),
            Some('o') => next != Some('l') && !(third == Some('d') && next == Some('t')),
            _ => false,
        },
        _ => false,
    }
}

pub fn fix(text: &str, installed: &str) -> Option<String> {
    let keyboards = &crate::lang::get().keyboards;
    let original = text;
    let text = &*hangul::split(text);
    let latin = text.chars().filter(char::is_ascii_alphabetic).count();
    let typed = |keyboard: &Keyboard| {
        text.chars()
            .filter(|c| !c.is_ascii())
            .filter(|c| {
                let c = c.to_lowercase().to_string();
                keyboard.keys.iter().any(|(typed, _)| *typed == c)
            })
            .count()
    };
    let (count, other) = keyboards
        .iter()
        .map(|keyboard| (typed(keyboard), keyboard))
        .rev()
        .max_by_key(|(count, k)| (*count > 0 && k.place_in(installed).is_some(), *count))?;
    let fixed = if count > latin {
        to_latin(text, &other.keys)
    } else if latin > 0 {
        let yours = keyboards
            .iter()
            .filter_map(|k| Some((k.place_in(installed)?, k)))
            .min_by_key(|(at, _)| *at)
            .map(|(_, k)| k);
        from_latin(text, &yours.or(keyboards.first())?.keys)
    } else {
        return None;
    };
    let fixed = hangul::join(&fixed);
    (fixed != original).then_some(fixed)
}

const SHIFTED: [(char, char); 21] = [
    ('`', '~'),
    ('1', '!'),
    ('2', '@'),
    ('3', '#'),
    ('4', '$'),
    ('5', '%'),
    ('6', '^'),
    ('7', '&'),
    ('8', '*'),
    ('9', '('),
    ('0', ')'),
    ('-', '_'),
    ('=', '+'),
    ('[', '{'),
    (']', '}'),
    ('\\', '|'),
    (';', ':'),
    ('\'', '"'),
    (',', '<'),
    ('.', '>'),
    ('/', '?'),
];

fn shift(key: char) -> char {
    SHIFTED
        .iter()
        .find(|(plain, _)| *plain == key)
        .map_or(key.to_ascii_uppercase(), |(_, shifted)| *shifted)
}

fn unshift(key: char) -> char {
    SHIFTED
        .iter()
        .find(|(_, shifted)| *shifted == key)
        .map_or(key.to_ascii_lowercase(), |(plain, _)| *plain)
}

fn to_latin(text: &str, keys: &[(String, char)]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let found = keys.iter().find_map(|(typed, key)| {
            let mut chars = rest.chars();
            typed
                .chars()
                .all(|t| chars.next().is_some_and(|c| c.to_lowercase().eq([t])))
                .then_some((typed.as_str(), *key, chars.as_str()))
        });
        let Some((typed, key, after)) = found else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
            continue;
        };
        rest = after;
        if typed == LAM_ALEF && key == 'b' && is_g_and_h(&out, next_key(rest, keys)) {
            out.push_str("gh");
        } else if first.is_uppercase() {
            out.push(shift(key));
        } else {
            out.push(key);
        }
    }
    out
}

fn from_latin(text: &str, keys: &[(String, char)]) -> String {
    let typed_by = |key: char| {
        keys.iter()
            .find(|(_, k)| *k == key)
            .map(|(t, _)| t.as_str())
    };
    let has_case = keys.iter().any(|(typed, _)| typed.to_uppercase() != *typed);
    let letters = || text.chars().filter(char::is_ascii_alphabetic);
    let caps_lock = !has_case && letters().count() > 1 && letters().all(|c| c.is_ascii_uppercase());
    let mut out = String::with_capacity(text.len() * 2);
    for c in text.chars() {
        let key = if caps_lock { c.to_ascii_lowercase() } else { c };
        let plain = unshift(key);
        if let Some(typed) = typed_by(key) {
            out.push_str(typed);
        } else if let Some(typed) = typed_by(plain)
            && plain != key
            && (typed.to_uppercase() != typed || key.is_ascii_alphabetic())
        {
            out.push_str(&typed.to_uppercase());
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_arabic_typed_on_the_wrong_layout() {
        assert_eq!(query_variants("ؤاقخةث"), vec!["chrome"]);
        assert_eq!(query_variants("لاقشرث"), vec!["brave"]);
    }

    #[test]
    fn tells_gh_from_b_on_the_arabic_keyboard() {
        let keys = &crate::lang::get().keyboards[0].keys;
        for word in [
            "light", "night", "high", "weigh", "eight", "neighbor", "laugh", "laughing", "taught",
            "though", "thought", "enough", "library", "about", "double", "trouble", "doubt",
            "github", "brave", "job", "auburn",
        ] {
            assert_eq!(to_latin(&from_latin(word, keys), keys), word);
        }
        assert_eq!(query_variants("مهلاف"), vec!["light"]);
    }

    #[test]
    fn fixes_text_typed_on_the_other_keyboard() {
        let installed = "English Arabic";
        let fixed = |text: &str| fix(text, installed).unwrap();
        assert_eq!(fixed("hgsghl ugd;l"), "السلام عليكم");
        assert_eq!(fixed("lvpfh K ;dt hgphg?"), "مرحبا ، كيف الحال؟");
        assert_eq!(fixed("Hpl]"), "أحمد");
        assert_eq!(fixed("HGSGHL"), "السلام");
        assert_eq!(fixed("ؤاقخةث"), "chrome");
        assert_eq!(fixed("اخص شقث غخع؟"), "how are you?");
        assert_eq!(fixed("أثممخ"), "Hello");
        assert_eq!(fixed("hgsghl\n12 🙂"), "السلام\n12 🙂");
        assert_eq!(fix("12 + 3 🙂", installed), None);
        assert_eq!(fix("", installed), None);
    }

    #[test]
    fn picks_the_keyboard_you_have() {
        assert_eq!(fix("ghbdtn", "English, Russian").unwrap(), "привет");
        assert_eq!(fix("Ghbdtn", "Russian Arabic").unwrap(), "Привет");
        assert_eq!(fix("GHBDTN", "Russian").unwrap(), "ПРИВЕТ");
        assert_eq!(fix("ghbdtn", "English Arabic").unwrap()[..2], *"ل");
        assert_eq!(fix("Руддщ", "").unwrap(), "Hello");
        assert_eq!(fix(":bpym", "Russian").unwrap(), "Жизнь");
        assert_eq!(fix("Жизнь", "Russian").unwrap(), ":bpym");
        assert_eq!(fix("kalhmera", "Greek").unwrap(), "καλημερα");
    }

    #[test]
    fn fixes_a_word_of_every_keyboard() {
        let words = [
            ("Arabic", "hgsbl", "السلام"),
            ("Armenian", "baryw", "բարեւ"),
            ("Assamese", "vcmdkej", "নমস্কাৰ"),
            ("Belarusian", "ghsdbnfyyt", "прывітанне"),
            ("Bengali", "vcmdkej", "নমস্কার"),
            ("Bulgarian", "po,dlex", "здравей"),
            ("Georgian", "gamarjoba", "გამარჯობა"),
            ("Greek", "geia", "γεια"),
            ("Gujarati", "vcmdls", "નમસ્તે"),
            ("Hindi", "vcmdls", "नमस्ते"),
            ("Kannada", "vcmdkej", "ನಮಸ್ಕಾರ"),
            ("Kazakh", "c2ktv", "сәлем"),
            ("Khmer", "sYsjtI", "សួស្តី"),
            ("Korean", "dkssud", "안녕"),
            ("Kurdish", "sLaw", "سڵاو"),
            ("Kyrgyz", "cfkfv", "салам"),
            ("Lao", "lt[kpfu", "ສະບາຍດີ"),
            ("Macedonian", "zdravo", "здраво"),
            ("Malayalam", "vcmdkejx", "നമസ്കാരം"),
            ("Marathi", "vcmdkej", "नमस्कार"),
            ("Mongolian", "dgzjlglgg", "баярлалаа"),
            ("Nepali", "gd:t]", "नमस्ते"),
            ("Odia", "vcmdkej", "ନମସ୍କାର"),
            ("Pashto", "sghl", "سلام"),
            ("Persian", "sghl", "سلام"),
            ("Punjabi", "Oxvbeo", "ਧੰਨਵਾਦ"),
            ("Russian", "ghbdtn", "привет"),
            ("Serbian", "ydravo", "здраво"),
            ("Sinhala", "ia;q;shs", "ස්තුතියි"),
            ("Tajik", "cfkjv", "салом"),
            ("Tamil", "bCidicd", "வணக்கம்"),
            ("Tatar", "cokfv", "сәлам"),
            ("Telugu", "vcmdls", "నమస్తే"),
            ("Thai", "l;ylfu", "สวัสดี"),
            ("Ukrainian", "lzre.", "дякую"),
            ("Urdu", "bkdlh", "شکریہ"),
            ("Uyghur", "sfLm", "سالام"),
        ];
        for (language, typed, meant) in words {
            let fixed = fix(typed, &format!("English {language}"));
            assert_eq!(fixed.as_deref(), Some(meant), "{language}");
        }
        assert_eq!(words.len(), crate::lang::get().keyboards.len());
    }

    #[test]
    fn knows_many_keyboards() {
        for (language, typed, meant) in [
            ("Ukrainian", "ghbdsn", "привіт"),
            ("Persian", "sghl", "سلام"),
            ("Hindi", "vcmdls", "नमस्ते"),
            ("Thai", "l;ylfu", "สวัสดี"),
            ("Georgian", "gamarjoba", "გამარჯობა"),
            ("Korean", "dkssudgktpdy", "안녕하세요"),
        ] {
            let had = format!("English {language}");
            assert_eq!(fix(typed, &had).as_deref(), Some(meant), "{language}");
            assert_eq!(fix(meant, &had).as_deref(), Some(typed), "{language} back");
        }
        assert_eq!(fix("kl", "Bangla").unwrap(), "কত");
        assert_eq!(fix("초개ㅡㄷ", "").unwrap(), "chrome");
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
        assert!(query_variants("ыؤ").is_empty());
    }

    #[test]
    fn normalizes_arabic_spellings() {
        assert_eq!(normalize_arabic("إعدادات"), "اعدادات");
        assert_eq!(normalize_arabic("آلة حاسبة"), "اله حاسبه");
        assert_eq!(normalize_arabic("مُستكشف"), "مستكشف");
    }
}
