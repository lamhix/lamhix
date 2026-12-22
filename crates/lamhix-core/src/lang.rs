//! Words in other languages: the files in `languages/` (built in) and any in the
//! `languages` folder beside settings.toml. All of them are on at once, next to the
//! English words in the code: nobody types another language's words by accident, so
//! there is nothing to choose. How to add one: docs/languages.md.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;

/// The languages Lamhix comes with, by file name.
const BUILT_IN: &[(&str, &str)] = &[
    ("ar.toml", include_str!("../languages/ar.toml")),
    ("el.toml", include_str!("../languages/el.toml")),
    ("ru.toml", include_str!("../languages/ru.toml")),
];

/// One language file, as written.
#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct File {
    name: String,
    keyboard: HashMap<String, String>,
    apps: HashMap<String, Vec<String>>,
    commands: HashMap<String, Vec<String>>,
    settings: HashMap<String, Vec<String>>,
    emoji: HashMap<String, Vec<String>>,
    extensions: HashMap<String, Vec<String>>,
    currencies: HashMap<String, Vec<String>>,
    cities: HashMap<String, Vec<String>>,
    words: Words,
}

/// Words of the query grammar, besides the English ones in the code. Folded (see [`fold`]).
#[derive(Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Words {
    /// "5 km to mi", "100 usd to eur".
    pub to: Vec<String>,
    /// Glued to the currency to convert into: "50 دينار بالدولار".
    pub to_prefix: Vec<String>,
    /// The current time and date: "now".
    pub now: Vec<String>,
    /// Before a city: "time in tokyo".
    pub time_in: Vec<String>,
    /// "timer 25m".
    pub timer: Vec<String>,
    pub seconds: Vec<String>,
    pub minutes: Vec<String>,
    pub hours: Vec<String>,
    /// Then a space: clipboard history ("clip ").
    pub clipboard: Vec<String>,
    /// After it: only images, or only files ("clip images").
    pub image: Vec<String>,
    pub file: Vec<String>,
    /// Then a space: folders only ("fo ").
    pub folder: Vec<String>,
    /// Then a space: workspaces ("ws ").
    pub workspace: Vec<String>,
    /// "tr hello".
    pub translate: Vec<String>,
    /// "password 24".
    pub password: Vec<String>,
}

impl Words {
    fn fields(&mut self) -> [&mut Vec<String>; 15] {
        [
            &mut self.to,
            &mut self.to_prefix,
            &mut self.now,
            &mut self.time_in,
            &mut self.timer,
            &mut self.seconds,
            &mut self.minutes,
            &mut self.hours,
            &mut self.clipboard,
            &mut self.image,
            &mut self.file,
            &mut self.folder,
            &mut self.workspace,
            &mut self.translate,
            &mut self.password,
        ]
    }

    fn add(&mut self, mut other: Words) {
        for (mine, theirs) in self.fields().into_iter().zip(other.fields()) {
            for word in theirs.drain(..) {
                let word = fold(&word);
                if !word.is_empty() && !mine.contains(&word) {
                    mine.push(word);
                }
            }
        }
    }
}

/// What each key of a keyboard layout types, as the US QWERTY key in the same place.
pub struct Keyboard {
    pub language: String,
    /// What it types (lowercase) and the US key: a capital or "?" where Shift is held.
    /// Longest first: on the Arabic keyboard one key types "لا".
    pub keys: Vec<(String, char)>,
}

/// Every language file, merged.
#[derive(Default)]
pub struct Languages {
    /// The languages read, by name.
    pub names: Vec<String>,
    pub keyboards: Vec<Keyboard>,
    /// (word, the English word app names contain), shortest word first.
    pub apps: Vec<(String, String)>,
    commands: HashMap<String, Vec<String>>,
    settings: HashMap<String, Vec<String>>,
    /// Word to the English words of emoji names.
    emoji: HashMap<String, String>,
    extensions: HashMap<String, Vec<String>>,
    /// Word to ISO code.
    currencies: HashMap<String, String>,
    /// Word to time zone.
    cities: HashMap<String, String>,
    pub words: Words,
    /// Files that couldn't be used, with why.
    pub problems: Vec<String>,
}

/// Text as queries are compared: trimmed, lowercase, Arabic spellings unified.
pub fn fold(text: &str) -> String {
    crate::layouts::normalize_arabic(text.trim().to_lowercase().as_str())
}

/// The languages: the built-in files, then the user's folder. Read once.
pub fn get() -> &'static Languages {
    static LANGUAGES: OnceLock<Languages> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut files: Vec<(String, String)> = BUILT_IN
            .iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect();
        // Tests see only the built-in files, whatever is on the machine.
        if !cfg!(test) {
            files.extend(folder().map(read_folder).unwrap_or_default());
        }
        let languages = Languages::parse(&files);
        for problem in &languages.problems {
            log::warn!("language file {problem}");
        }
        languages
    })
}

/// `languages` beside settings.toml, for words of your own or a language in the works.
pub fn folder() -> Option<PathBuf> {
    let settings = crate::settings::Settings::default_path()?;
    Some(settings.parent()?.join("languages"))
}

fn read_folder(dir: PathBuf) -> Vec<(String, String)> {
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<(String, String)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "toml"))
        .filter_map(|path| {
            let text = std::fs::read_to_string(&path).ok()?;
            Some((path.display().to_string(), text))
        })
        .collect();
    files.sort();
    files
}

/// Add a folded word under `key`, once.
fn push(map: &mut HashMap<String, Vec<String>>, key: String, word: String) {
    let words = map.entry(key).or_default();
    if !word.is_empty() && !words.contains(&word) {
        words.push(word);
    }
}

impl Languages {
    /// Merge language files, given as (name, text). A file with a mistake is left out
    /// whole, and the mistake kept in [`Self::problems`].
    pub fn parse(files: &[(String, String)]) -> Self {
        let mut languages = Self::default();
        for (name, text) in files {
            if let Err(problem) = languages.add(text) {
                languages.problems.push(format!("{name}: {problem}"));
            }
        }
        languages.apps.sort_by_key(|(word, _)| word.chars().count());
        languages
    }

    fn add(&mut self, text: &str) -> Result<(), String> {
        let file: File = toml::from_str(text).map_err(|e| e.message().to_string())?;
        if file.name.trim().is_empty() {
            return Err("name = \"…\" is missing".into());
        }
        // Check the keyboard before taking anything from the file.
        let mut keys = Vec::new();
        for (typed, key) in &file.keyboard {
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii() && !typed.is_empty() => {
                    keys.push((typed.to_lowercase(), c));
                }
                _ => {
                    return Err(format!(
                        "keyboard: \"{typed}\" = \"{key}\" should be one US key"
                    ));
                }
            }
        }

        self.names.push(file.name.trim().to_string());
        if !keys.is_empty() {
            keys.sort_by(|(a, _), (b, _)| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
            self.keyboards.push(Keyboard {
                language: file.name.trim().to_string(),
                keys,
            });
        }
        for (english, words) in file.apps {
            let english = english.trim().to_lowercase();
            for word in words {
                let word = fold(&word);
                if !word.is_empty() && !self.apps.contains(&(word.clone(), english.clone())) {
                    self.apps.push((word, english.clone()));
                }
            }
        }
        for (map, from) in [
            (&mut self.commands, file.commands),
            (&mut self.settings, file.settings),
            (&mut self.extensions, file.extensions),
        ] {
            for (key, words) in from {
                for word in words {
                    push(map, key.clone(), fold(&word));
                }
            }
        }
        for (map, from, upper) in [
            (&mut self.emoji, file.emoji, false),
            (&mut self.currencies, file.currencies, true),
            (&mut self.cities, file.cities, false),
        ] {
            for (target, words) in from {
                let target = if upper {
                    target.trim().to_uppercase()
                } else {
                    target.trim().to_string()
                };
                for word in words {
                    map.entry(fold(&word)).or_insert_with(|| target.clone());
                }
            }
        }
        self.words.add(file.words);
        Ok(())
    }

    /// More words for one of Lamhix's commands, by its id ("cmd:lock").
    pub fn command(&self, id: &str) -> &[String] {
        self.commands.get(id).map_or(&[], Vec::as_slice)
    }

    /// More words for a page of the system's settings, by its title ("Wi-Fi").
    pub fn settings_page(&self, title: &str) -> &[String] {
        self.settings.get(title).map_or(&[], Vec::as_slice)
    }

    /// Words that offer to turn on a built-in extension, by its id ("prayer").
    pub fn extension(&self, id: &str) -> &[String] {
        self.extensions.get(id).map_or(&[], Vec::as_slice)
    }

    /// The English words of emoji names that `word` means ("قلب" → "heart").
    pub fn emoji(&self, word: &str) -> Option<&str> {
        self.emoji.get(&fold(word)).map(String::as_str)
    }

    /// The ISO code of a currency name ("دينار" → "JOD").
    pub fn currency(&self, word: &str) -> Option<&str> {
        self.currencies.get(&fold(word)).map(String::as_str)
    }

    /// The time zone of a city name ("دبي" → "Asia/Dubai").
    pub fn city(&self, word: &str) -> Option<&str> {
        self.cities.get(&fold(word)).map(String::as_str)
    }
}

/// Whether `word` is one of `words` (folded), or of `english`.
pub fn is_word(word: &str, english: &[&str], words: &[String]) -> bool {
    let word = fold(word);
    english.contains(&word.as_str()) || words.contains(&word)
}

/// What follows a first word that is one of `english` or `words`, and the space after it:
/// "clip cargo" → "cargo". `None` if the first word is another, or nothing follows it.
pub fn after_word<'a>(text: &'a str, english: &[&str], words: &[String]) -> Option<&'a str> {
    let (first, rest) = text.trim_start().split_once(char::is_whitespace)?;
    is_word(first, english, words).then_some(rest.trim_start())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(files: &[(&str, &str)]) -> Languages {
        let files: Vec<(String, String)> = files
            .iter()
            .map(|(n, t)| (n.to_string(), t.to_string()))
            .collect();
        Languages::parse(&files)
    }

    #[test]
    fn built_in_files_all_load() {
        let languages = get();
        assert!(languages.problems.is_empty(), "{:?}", languages.problems);
        for name in ["Arabic", "Greek", "Russian"] {
            assert!(languages.names.iter().any(|n| n == name), "{name}");
            assert!(
                languages.keyboards.iter().any(|k| k.language == name),
                "{name} keyboard"
            );
        }
    }

    #[test]
    fn words_are_folded_so_any_spelling_matches() {
        let languages = get();
        // Written "إعادة تشغيل" in the file; typed with or without hamza and taa marbuta.
        assert!(
            languages
                .command("cmd:restart")
                .contains(&fold("اعاده تشغيل"))
        );
        assert_eq!(languages.currency("دينار"), Some("JOD"));
        assert_eq!(languages.city("إسطنبول"), Some("Europe/Istanbul"));
        assert_eq!(languages.city("اسطنبول"), Some("Europe/Istanbul"));
        assert_eq!(languages.emoji("قهوة"), Some("coffee"));
        assert!(languages.words.minutes.contains(&fold("دقيقة")));
    }

    #[test]
    fn a_new_language_is_one_file() {
        let languages = parse(&[(
            "es.toml",
            r#"
                name = "Spanish"
                [apps]
                calculator = ["calculadora"]
                [commands]
                "cmd:lock" = ["bloquear"]
                [currencies]
                eur = ["euros"]
                [words]
                to = ["a", "en"]
                timer = ["temporizador"]
            "#,
        )]);
        assert!(languages.problems.is_empty(), "{:?}", languages.problems);
        assert_eq!(languages.command("cmd:lock"), ["bloquear"]);
        assert_eq!(languages.currency("Euros"), Some("EUR"));
        assert_eq!(
            languages.apps,
            [("calculadora".into(), "calculator".into())]
        );
        assert!(is_word("Temporizador", &["timer"], &languages.words.timer));
    }

    #[test]
    fn a_file_with_a_mistake_is_left_out_whole() {
        let languages = parse(&[
            (
                "ok.toml",
                "name = \"Ok\"\n[commands]\n\"cmd:lock\" = [\"lås\"]",
            ),
            (
                "typo.toml",
                "name = \"Typo\"\n[comands]\n\"cmd:lock\" = [\"x\"]",
            ),
            (
                "keys.toml",
                "name = \"Keys\"\n[commands]\n\"cmd:lock\" = [\"y\"]\n[keyboard]\n\"ж\" = \"long\"",
            ),
            ("nameless.toml", "[commands]\n\"cmd:lock\" = [\"z\"]"),
        ]);
        assert_eq!(languages.names, ["Ok"]);
        assert_eq!(languages.command("cmd:lock"), ["lås"]);
        assert_eq!(languages.problems.len(), 3, "{:?}", languages.problems);
        assert!(languages.problems[0].starts_with("typo.toml"));
    }

    /// A typo in a language file would quietly do nothing: every key must name something.
    #[test]
    fn every_word_points_at_something_real() {
        let languages = get();
        for id in languages.commands.keys() {
            assert!(
                crate::commands::COMMANDS.iter().any(|c| c.id == id),
                "[commands] {id}"
            );
        }
        for title in languages.settings.keys() {
            assert!(
                crate::system_settings::PAGES
                    .iter()
                    .any(|p| p.title == title),
                "[settings] {title}"
            );
        }
        for id in languages.extensions.keys() {
            assert!(crate::extensions::get(id).is_some(), "[extensions] {id}");
        }
        for zone in languages.cities.values() {
            assert!(jiff::tz::TimeZone::get(zone).is_ok(), "[cities] {zone}");
        }
        for code in languages.currencies.values() {
            assert!(
                code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()),
                "[currencies] {code}"
            );
        }
        // Search looks at names and shortcodes ("coffee" is ☕'s shortcode), one word at a
        // time ("flag palestinian" is "flag: Palestinian Territories").
        for english in languages.emoji.values() {
            assert!(
                emojis::iter().any(|e| {
                    let texts = format!(
                        "{} {}",
                        e.name(),
                        e.shortcodes().collect::<Vec<_>>().join(" ")
                    )
                    .to_lowercase()
                    .replace('_', " ");
                    english.split(' ').all(|word| texts.contains(word))
                        || texts.replace(' ', "").contains(&english.replace(' ', ""))
                }),
                "[emoji] {english}"
            );
        }
    }

    #[test]
    fn after_word_takes_the_first_word_only() {
        let words = vec![fold("حافظة")];
        assert_eq!(after_word("حافظه cargo", &["clip"], &words), Some("cargo"));
        assert_eq!(after_word("clip  a b", &["clip"], &words), Some("a b"));
        assert_eq!(after_word("clipboard x", &["clip"], &words), None);
        assert_eq!(after_word("clip", &["clip"], &words), None);
    }
}
