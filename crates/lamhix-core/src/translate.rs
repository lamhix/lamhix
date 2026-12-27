//! `tr good morning`: Google Translate, into your language. Which one that is comes from
//! the settings, or from the languages the system and its keyboards are in. "to spanish"
//! at either end of the text asks for another.

use std::sync::RwLock;

use crate::items::{Action, Glyph, Item};
use crate::lang::fold;

/// Code, English name and own name.
pub const LANGUAGES: &[(&str, &str, &str)] = &[
    ("ar", "Arabic", "العربية"),
    ("hy", "Armenian", "Հայերեն"),
    ("az", "Azerbaijani", "Azərbaycanca"),
    ("be", "Belarusian", "Беларуская"),
    ("bn", "Bengali", "বাংলা"),
    ("bs", "Bosnian", "Bosanski"),
    ("bg", "Bulgarian", "Български"),
    ("ca", "Catalan", "Català"),
    ("zh", "Chinese", "中文"),
    ("hr", "Croatian", "Hrvatski"),
    ("cs", "Czech", "Čeština"),
    ("da", "Danish", "Dansk"),
    ("nl", "Dutch", "Nederlands"),
    ("en", "English", "English"),
    ("et", "Estonian", "Eesti"),
    ("tl", "Filipino", "Filipino"),
    ("fi", "Finnish", "Suomi"),
    ("fr", "French", "Français"),
    ("ka", "Georgian", "ქართული"),
    ("de", "German", "Deutsch"),
    ("el", "Greek", "Ελληνικά"),
    ("gu", "Gujarati", "ગુજરાતી"),
    ("hi", "Hindi", "हिन्दी"),
    ("hu", "Hungarian", "Magyar"),
    ("is", "Icelandic", "Íslenska"),
    ("id", "Indonesian", "Bahasa Indonesia"),
    ("it", "Italian", "Italiano"),
    ("ja", "Japanese", "日本語"),
    ("kn", "Kannada", "ಕನ್ನಡ"),
    ("kk", "Kazakh", "Қазақша"),
    ("km", "Khmer", "ខ្មែរ"),
    ("ko", "Korean", "한국어"),
    ("ckb", "Kurdish", "کوردی"),
    ("ky", "Kyrgyz", "Кыргызча"),
    ("lo", "Lao", "ລາວ"),
    ("lv", "Latvian", "Latviešu"),
    ("lt", "Lithuanian", "Lietuvių"),
    ("mk", "Macedonian", "Македонски"),
    ("ms", "Malay", "Bahasa Melayu"),
    ("ml", "Malayalam", "മലയാളം"),
    ("mr", "Marathi", "मराठी"),
    ("mn", "Mongolian", "Монгол"),
    ("ne", "Nepali", "नेपाली"),
    ("no", "Norwegian", "Norsk"),
    ("or", "Odia", "ଓଡ଼ିଆ"),
    ("ps", "Pashto", "پښتو"),
    ("fa", "Persian", "فارسی"),
    ("pl", "Polish", "Polski"),
    ("pt", "Portuguese", "Português"),
    ("pa", "Punjabi", "ਪੰਜਾਬੀ"),
    ("ro", "Romanian", "Română"),
    ("ru", "Russian", "Русский"),
    ("sr", "Serbian", "Српски"),
    ("si", "Sinhala", "සිංහල"),
    ("sk", "Slovak", "Slovenčina"),
    ("sl", "Slovenian", "Slovenščina"),
    ("es", "Spanish", "Español"),
    ("sw", "Swahili", "Kiswahili"),
    ("sv", "Swedish", "Svenska"),
    ("tg", "Tajik", "Тоҷикӣ"),
    ("ta", "Tamil", "தமிழ்"),
    ("tt", "Tatar", "Татарча"),
    ("te", "Telugu", "తెలుగు"),
    ("th", "Thai", "ไทย"),
    ("tr", "Turkish", "Türkçe"),
    ("uk", "Ukrainian", "Українська"),
    ("ur", "Urdu", "اردو"),
    ("ug", "Uyghur", "ئۇيغۇرچە"),
    ("uz", "Uzbek", "Oʻzbekcha"),
    ("vi", "Vietnamese", "Tiếng Việt"),
];

type Language = &'static (&'static str, &'static str, &'static str);

/// The languages you use besides English, the main one first.
static YOURS: RwLock<Vec<Language>> = RwLock::new(Vec::new());

/// Work out the languages you use: `system` has the codes of those the system is shown in
/// ("ar-JO", "fr_FR.UTF-8"), `keyboards` the English names of those of your keyboards,
/// both among whatever else.
pub fn set_yours(system: &str, keyboards: &str) {
    *YOURS.write().unwrap_or_else(|err| err.into_inner()) = yours(system, keyboards);
}

fn yours(system: &str, keyboards: &str) -> Vec<Language> {
    let mut found: Vec<Language> = system
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(|word| {
            by_code(if matches!(word, "nb" | "nn") {
                "no"
            } else {
                word
            })
        })
        .collect();
    let mut typed: Vec<(usize, Language)> = LANGUAGES
        .iter()
        .filter_map(|language| Some((keyboards.find(language.1)?, language)))
        .collect();
    typed.sort_by_key(|(at, _)| *at);
    found.extend(typed.into_iter().map(|(_, language)| language));
    let mut all: Vec<Language> = Vec::new();
    for language in found {
        if language.0 != "en" && !all.contains(&language) {
            all.push(language);
        }
    }
    all
}

fn by_code(code: &str) -> Option<Language> {
    LANGUAGES.iter().find(|(c, ..)| *c == code)
}

/// The language called `name`, in English, in itself or in another language's words.
fn by_name(name: &str) -> Option<Language> {
    let name = fold(name);
    LANGUAGES
        .iter()
        .find(|(_, english, own)| fold(english) == name || fold(own) == name)
        .or_else(|| by_code(crate::lang::get().language(&name)?))
}

/// Kinds of letters, told apart as far as translating needs.
fn script(c: char) -> u32 {
    match c as u32 {
        0x0370..=0x03FF => 1,
        0x0400..=0x052F => 2,
        0x0530..=0x058F => 3,
        0x0600..=0x06FF | 0x0750..=0x077F => 4,
        0x10A0..=0x10FF => 5,
        0x1780..=0x17FF => 6,
        0x1100..=0x11FF | 0x3130..=0x318F | 0xAC00..=0xD7A3 => 7,
        0x3040..=0x30FF => 8,
        0x4E00..=0x9FFF => 9,
        // India's, and Thai and Lao: a block of 128 each.
        code @ 0x0900..=0x0EFF => code >> 7,
        _ => 0,
    }
}

/// The letters `text` is written in; 0 for those of English, which many languages share.
fn written_in(text: &str) -> u32 {
    let scripts = || text.chars().map(script);
    if scripts().any(|s| s == 8) {
        return 8;
    }
    scripts().find(|s| *s != 0).unwrap_or(0)
}

fn letters_of(language: Language) -> u32 {
    if language.0 == "ja" {
        8
    } else {
        written_in(language.2)
    }
}

/// "good morning to spanish", "to spanish good morning": the text, and the language asked for.
fn asked(text: &str) -> Option<(&str, Language)> {
    let to = |word: &str| {
        crate::lang::is_word(word, &["to", "into", "in"], &crate::lang::get().words.to)
    };
    let text = text.trim();
    if let Some((before, last)) = text.rsplit_once(char::is_whitespace) {
        if let Some((rest, word)) = before.trim_end().rsplit_once(char::is_whitespace)
            && to(word)
            && let Some(language) = by_name(last)
        {
            return Some((rest.trim_end(), language));
        }
        // Arabic glues it on: "بالإسباني", "للإسبانية".
        let folded = fold(last);
        let glued = ["بال", "لل"].iter().find_map(|p| folded.strip_prefix(p));
        if let Some(language) = glued.and_then(by_name) {
            return Some((before.trim_end(), language));
        }
    }
    let (first, rest) = text.split_once(char::is_whitespace)?;
    let (name, rest) = rest.trim_start().split_once(char::is_whitespace)?;
    let language = by_name(name).filter(|_| to(first))?;
    Some((rest.trim_start(), language))
}

/// The English name of the language you translate into: the one chosen in the settings, or
/// the main one you use besides English.
pub fn yours_or(setting: &str) -> &'static str {
    let yours = YOURS.read().unwrap_or_else(|err| err.into_inner());
    let language = by_code(setting).or(yours.first().copied());
    language.map_or("English", |language| language.1)
}

/// Rows for `tr` and a text (or a language's word: "ترجم مرحبا"). `setting` is the code
/// of the language chosen in the settings, or "auto".
pub fn rows(query: &str, setting: &str) -> Vec<Item> {
    let yours = YOURS.read().unwrap_or_else(|err| err.into_inner());
    rows_for(query, setting, &yours)
}

fn rows_for(query: &str, setting: &str, yours: &[Language]) -> Vec<Item> {
    let words = &crate::lang::get().words.translate;
    let Some(text) = crate::lang::after_word(query, &["tr"], words) else {
        return Vec::new();
    };
    let text = text.trim();
    if text.is_empty() {
        return Vec::new();
    }
    let mut rows = Vec::new();
    if let Some((text, language)) = asked(text) {
        rows.push(row(text, Some(language)));
    }
    let letters = written_in(text);
    let mut into: Vec<Language> = by_code(setting).into_iter().collect();
    into.extend(yours.iter().filter(|l| l.0 != setting));
    into.truncate(2);
    // Into English too, where the text may well be in your own language.
    if letters != 0 || into.first().is_some_and(|l| letters_of(l) == 0) {
        into.extend(by_code("en").filter(|_| setting != "en"));
    }
    // Not into the language it is in.
    into.retain(|language| letters == 0 || letters_of(language) != letters);
    if into.is_empty() {
        rows.push(row(text, None));
    }
    rows.extend(into.into_iter().map(|language| row(text, Some(language))));
    rows
}

/// Without a language, Google takes the one used there last.
fn row(text: &str, into: Option<Language>) -> Item {
    let code = into.map_or("", |language| language.0);
    let target = match code {
        "" => String::new(),
        "zh" => "&tl=zh-CN".into(),
        code => format!("&tl={code}"),
    };
    let url = format!(
        "https://translate.google.com/?sl=auto{target}&text={}",
        crate::web::encode(text)
    );
    let subtitle = into.map_or("Google Translate".into(), |language| {
        format!("Google Translate, into {}", language.1)
    });
    Item::new(
        format!("web:translate:{code}"),
        format!("Translate “{text}”"),
        Action::Open(url),
    )
    .subtitle(subtitle)
    .kind("Web")
    .glyph(Glyph::Text("文".into()))
}

/// Choices for the settings: (code, name).
pub fn choices() -> Vec<(String, String)> {
    let named = LANGUAGES.iter().map(|(code, name, own)| {
        let label = if name == own {
            name.to_string()
        } else {
            format!("{name} · {own}")
        };
        (code.to_string(), label)
    });
    std::iter::once(("auto".to_string(), "Automatic".to_string()))
        .chain(named)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The languages offered, and the text of the first.
    fn into(query: &str, setting: &str, yours: &[Language]) -> (Vec<String>, String) {
        let rows = rows_for(query, setting, yours);
        let code = |item: &Item| item.id.trim_start_matches("web:translate:").to_string();
        let text = rows.first().map(|item| item.title.clone());
        let text = text.unwrap_or_default().replace("Translate ", "");
        (rows.iter().map(code).collect(), text)
    }

    #[test]
    fn into_the_language_you_use() {
        let codes = |query, setting, yours: &[Language]| into(query, setting, yours).0;
        let arabic = super::yours("en-US", "English Arabic");
        assert_eq!(codes("tr hello", "auto", &arabic), ["ar"]);
        assert_eq!(codes("ترجم مرحبا", "auto", &arabic), ["en"]);
        let french = super::yours("fr_FR.UTF-8", "French English");
        assert_eq!(codes("tr hello", "auto", &french), ["fr", "en"]);
        assert_eq!(codes("traduire привет", "auto", &french), ["fr", "en"]);
        let both = super::yours("(\n \"ja-JP\",\n \"en-JP\"\n)", "Korean");
        assert_eq!(codes("tr hello", "auto", &both), ["ja", "ko"]);
        assert_eq!(codes("tr こんにちは", "auto", &both), ["ko", "en"]);
        // Nothing but English: Google takes the last one used there.
        assert_eq!(codes("tr hola", "auto", &[]), [""]);
        assert_eq!(codes("tr привет", "auto", &[]), ["en"]);
        // The settings go first.
        assert_eq!(codes("tr hello", "es", &arabic), ["es", "ar", "en"]);
        assert_eq!(codes("tr hola", "en", &[]), ["en"]);
        assert!(codes("translate", "auto", &arabic).is_empty());
        assert!(codes("tr ", "auto", &arabic).is_empty());
    }

    #[test]
    fn into_the_language_you_ask_for() {
        for (query, code, text) in [
            ("tr good morning to spanish", "es", "“good morning”"),
            ("tr good morning to Español", "es", "“good morning”"),
            ("tr to german good morning", "de", "“good morning”"),
            ("traducir hola en japonés", "", "“hola en japonés”"),
            ("ترجم صباح الخير الى إسباني", "es", "“صباح الخير”"),
            ("ترجم صباح الخير بالفرنسي", "fr", "“صباح الخير”"),
            ("ترجم صباح الخير للألمانية", "de", "“صباح الخير”"),
            ("tr where is it", "", "“where is it”"),
        ] {
            let (codes, title) = into(query, "auto", &[]);
            assert_eq!((codes[0].as_str(), title.as_str()), (code, text), "{query}");
        }
    }

    #[test]
    fn asks_google_for_it() {
        let url = |query: &str| match rows_for(query, "auto", &[]).remove(0).action {
            Action::Open(url) => url,
            other => panic!("{other:?}"),
        };
        assert!(url("tr hi there to chinese").ends_with("&tl=zh-CN&text=hi%20there"));
        assert!(url("tr hi").ends_with("sl=auto&text=hi"));
    }
}
