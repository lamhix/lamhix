use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;

const ELSEWHERE: &[(&str, &str)] = &[
    ("notepad", "textedit"),
    ("notepad", "text editor"),
    ("task manager", "activity monitor"),
    ("task manager", "system monitor"),
];

const BUILT_IN: &[(&str, &str)] = &[
    ("ar.toml", include_str!("../languages/ar.toml")),
    ("de.toml", include_str!("../languages/de.toml")),
    ("el.toml", include_str!("../languages/el.toml")),
    ("es.toml", include_str!("../languages/es.toml")),
    ("fa.toml", include_str!("../languages/fa.toml")),
    ("fr.toml", include_str!("../languages/fr.toml")),
    ("hi.toml", include_str!("../languages/hi.toml")),
    ("id.toml", include_str!("../languages/id.toml")),
    ("it.toml", include_str!("../languages/it.toml")),
    ("ja.toml", include_str!("../languages/ja.toml")),
    ("ko.toml", include_str!("../languages/ko.toml")),
    ("nl.toml", include_str!("../languages/nl.toml")),
    ("pl.toml", include_str!("../languages/pl.toml")),
    ("pt.toml", include_str!("../languages/pt.toml")),
    ("ru.toml", include_str!("../languages/ru.toml")),
    ("tr.toml", include_str!("../languages/tr.toml")),
    ("uk.toml", include_str!("../languages/uk.toml")),
    ("zh.toml", include_str!("../languages/zh.toml")),
];
const KEYBOARDS: &str = include_str!("../languages/keyboards.toml");

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct File {
    name: String,
    keyboard: HashMap<String, String>,
    apps: HashMap<String, Vec<String>>,
    commands: HashMap<String, Vec<String>>,
    settings: HashMap<String, Vec<String>>,
    emoji: HashMap<String, Vec<String>>,
    currencies: HashMap<String, Vec<String>>,
    cities: HashMap<String, Vec<String>>,
    languages: HashMap<String, Vec<String>>,
    words: Words,
}

#[derive(Deserialize, Default, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Words {
    pub to: Vec<String>,
    pub to_prefix: Vec<String>,
    pub now: Vec<String>,
    pub time_in: Vec<String>,
    pub timer: Vec<String>,
    pub seconds: Vec<String>,
    pub minutes: Vec<String>,
    pub hours: Vec<String>,
    pub clipboard: Vec<String>,
    pub image: Vec<String>,
    pub file: Vec<String>,
    pub folder: Vec<String>,
    pub workspace: Vec<String>,
    pub translate: Vec<String>,
    pub password: Vec<String>,
    pub requests: Vec<String>,
}

impl Words {
    fn fields(&mut self) -> [&mut Vec<String>; 16] {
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
            &mut self.requests,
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

pub struct Keyboard {
    pub language: String,
    pub keys: Vec<(String, char)>,
    also: Vec<String>,
    xkb: Vec<String>,
    pub rare: bool,
}

impl Keyboard {
    pub fn place_in(&self, installed: &str) -> Option<usize> {
        let installed = installed.to_lowercase();
        let place = |name: &String| {
            let starts = |at: &usize| !installed[..*at].ends_with(char::is_alphabetic);
            let name = name.to_lowercase();
            let mut found = installed.match_indices(&name).map(|(at, _)| at);
            found.find(starts)
        };
        let names = std::iter::once(&self.language).chain(&self.also);
        names.filter_map(place).min()
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rare {
    #[serde(default)]
    also: Vec<String>,
    xkb: Vec<String>,
    keys: String,
}

fn sorted(mut keys: Vec<(String, char)>) -> Vec<(String, char)> {
    keys.sort_by(|(a, _), (b, _)| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
    keys
}

#[derive(Default)]
pub struct Languages {
    pub names: Vec<String>,
    pub keyboards: Vec<Keyboard>,
    pub apps: Vec<(String, String)>,
    commands: HashMap<String, Vec<String>>,
    settings: HashMap<String, Vec<String>>,
    phrases: HashSet<String>,
    emoji: HashMap<String, String>,
    currencies: HashMap<String, String>,
    cities: HashMap<String, String>,
    languages: HashMap<String, String>,
    pub words: Words,
    pub problems: Vec<String>,
}

pub fn fold(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    crate::layouts::normalize_arabic(&lower.chars().filter_map(plain).collect::<String>())
}

fn plain(c: char) -> Option<char> {
    Some(match c {
        'à'..='å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' => 'd',
        'è'..='ë' | 'ē' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì'..='ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò'..='ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ť' | 'ț' => 't',
        'ù'..='ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        'ё' => 'е',
        'ά' => 'α',
        'έ' => 'ε',
        'ή' => 'η',
        'ί' | 'ϊ' | 'ΐ' => 'ι',
        'ό' => 'ο',
        'ύ' | 'ϋ' | 'ΰ' => 'υ',
        'ώ' => 'ω',
        'ی' => 'ي',
        'ک' => 'ك',
        '\u{200C}' | '\u{3000}' => ' ',
        '\u{0958}' => 'क',
        '\u{0959}' => 'ख',
        '\u{095A}' => 'ग',
        '\u{095B}' => 'ज',
        '\u{095C}' => 'ड',
        '\u{095D}' => 'ढ',
        '\u{095E}' => 'फ',
        '\u{0300}'..='\u{036F}' | '\u{093C}' => return None,
        _ => c,
    })
}

pub fn begins(word: &str, query: &str) -> bool {
    if !word.is_ascii() {
        return !query.is_ascii();
    }
    if word == query {
        return true;
    }
    let starts = |rest: &str| rest.starts_with(query);
    query.len() >= 4
        && (starts(word)
            || word
                .match_indices(' ')
                .any(|(at, _)| starts(&word[at + 1..])))
}

pub fn get() -> &'static Languages {
    static LANGUAGES: OnceLock<Languages> = OnceLock::new();
    LANGUAGES.get_or_init(|| {
        let mut files: Vec<(String, String)> = BUILT_IN
            .iter()
            .map(|(name, text)| (name.to_string(), text.to_string()))
            .collect();
        if !cfg!(test) {
            files.extend(folder().map(read_folder).unwrap_or_default());
        }
        let mut languages = Languages::parse(&files);
        if let Err(problem) = languages.add_keyboards(KEYBOARDS) {
            languages
                .problems
                .push(format!("keyboards.toml: {problem}"));
        }
        for problem in &languages.problems {
            log::warn!("language file {problem}");
        }
        languages
    })
}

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

fn push(map: &mut HashMap<String, Vec<String>>, key: String, word: String) {
    let words = map.entry(key).or_default();
    if !word.is_empty() && !words.contains(&word) {
        words.push(word);
    }
}

impl Languages {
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
            self.keyboards.push(Keyboard {
                language: file.name.trim().to_string(),
                keys: sorted(keys),
                also: Vec::new(),
                xkb: Vec::new(),
                rare: false,
            });
        }
        for (english, words) in file.apps {
            let english = english.trim().to_lowercase();
            let elsewhere = ELSEWHERE.iter().filter(|(app, _)| *app == english);
            let elsewhere: Vec<&str> = elsewhere.map(|(_, name)| *name).collect();
            let mut add = |word: &str, name: &str| {
                let pair = (word.to_string(), name.to_string());
                if !word.is_empty() && !self.apps.contains(&pair) {
                    self.apps.push(pair);
                }
            };
            for name in &elsewhere {
                add(&english, name);
            }
            for word in words {
                let word = fold(&word);
                add(&word, &english);
                for name in &elsewhere {
                    add(&word, name);
                }
            }
        }
        for (map, from) in [
            (&mut self.commands, file.commands),
            (&mut self.settings, file.settings),
        ] {
            for (key, words) in from {
                for word in words {
                    let word = fold(&word);
                    if word.contains(' ') {
                        self.phrases.insert(word.clone());
                    }
                    push(map, key.clone(), word);
                }
            }
        }
        for (map, from, upper) in [
            (&mut self.emoji, file.emoji, false),
            (&mut self.currencies, file.currencies, true),
            (&mut self.cities, file.cities, false),
            (&mut self.languages, file.languages, false),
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

    fn add_keyboards(&mut self, text: &str) -> Result<(), String> {
        let all: std::collections::BTreeMap<String, Rare> =
            toml::from_str(text).map_err(|e| e.message().to_string())?;
        for (language, rare) in all {
            if self.keyboards.iter().any(|k| k.language == language) {
                continue;
            }
            let key = |pair: &str| {
                let key = pair.chars().next().filter(char::is_ascii)?;
                Some((pair[1..].to_string(), key)).filter(|(typed, _)| !typed.is_empty())
            };
            let keys = rare.keys.split_whitespace().map(key);
            let keys = keys.collect::<Option<Vec<_>>>();
            self.keyboards.push(Keyboard {
                keys: sorted(keys.ok_or_else(|| format!("{language}: a key without a letter"))?),
                language,
                also: rare.also,
                xkb: rare.xkb,
                rare: true,
            });
        }
        Ok(())
    }

    pub fn names_of(&self, layouts: &str) -> String {
        let mut codes: Vec<&str> = layouts
            .split(|c: char| !c.is_ascii_alphanumeric())
            .collect();
        codes.sort_by_key(|code| *code == "in");
        let names = codes.into_iter().filter_map(|code| match code {
            "ara" | "ar" | "iq" | "sy" | "ma" | "eg" | "dz" => Some("Arabic"),
            "ru" => Some("Russian"),
            "gr" => Some("Greek"),
            "fr" => Some("French"),
            "de" | "at" => Some("German"),
            "es" | "latam" => Some("Spanish"),
            "pt" | "br" => Some("Portuguese"),
            "it" => Some("Italian"),
            "pl" => Some("Polish"),
            "tr" => Some("Turkish"),
            "nl" => Some("Dutch"),
            "se" => Some("Swedish"),
            "no" => Some("Norwegian"),
            "dk" => Some("Danish"),
            "fi" => Some("Finnish"),
            "cz" => Some("Czech"),
            "sk" => Some("Slovak"),
            "hu" => Some("Hungarian"),
            "ro" => Some("Romanian"),
            "hr" => Some("Croatian"),
            "vn" => Some("Vietnamese"),
            "jp" => Some("Japanese"),
            "cn" | "tw" => Some("Chinese"),
            _ => {
                let mut rare = self.keyboards.iter();
                let found = rare.find(|k| k.xkb.iter().any(|x| x == code))?;
                Some(found.language.as_str())
            }
        });
        names.collect::<Vec<_>>().join(" ")
    }

    pub fn command(&self, id: &str) -> &[String] {
        self.commands.get(id).map_or(&[], Vec::as_slice)
    }

    pub fn settings_page(&self, title: &str) -> &[String] {
        self.settings.get(title).map_or(&[], Vec::as_slice)
    }

    pub fn emoji(&self, word: &str) -> Option<&str> {
        self.emoji.get(&fold(word)).map(String::as_str)
    }

    pub fn currency(&self, word: &str) -> Option<&str> {
        self.currencies.get(&fold(word)).map(String::as_str)
    }

    pub fn language(&self, word: &str) -> Option<&str> {
        self.languages.get(&fold(word)).map(String::as_str)
    }

    pub fn city(&self, word: &str) -> Option<&str> {
        self.cities.get(&fold(word)).map(String::as_str)
    }
}

pub fn is_word(word: &str, english: &[&str], words: &[String]) -> bool {
    let word = fold(word);
    english.contains(&word.as_str()) || words.contains(&word)
}

pub fn after_word<'a>(text: &'a str, english: &[&str], words: &[String]) -> Option<&'a str> {
    let (first, rest) = text.trim_start().split_once(char::is_whitespace)?;
    let found = is_word(first, english, words) && !get().phrases.contains(&fold(text));
    found.then_some(rest.trim_start())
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
        assert_eq!(languages.names.len(), BUILT_IN.len());
        for name in ["Arabic", "Greek", "Russian"] {
            assert!(
                languages.keyboards.iter().any(|k| k.language == name),
                "{name} keyboard"
            );
        }
    }

    #[test]
    fn every_keyboard_has_letters_for_the_letter_keys() {
        let keyboards = &get().keyboards;
        assert!(keyboards.len() > 30);
        for keyboard in keyboards {
            let has = |letter: &char| {
                let key = |k: char| keyboard.keys.iter().any(|(_, key)| *key == k);
                key(*letter) || key(letter.to_ascii_uppercase())
            };
            let missing: String = ('a'..='z').filter(|letter| !has(letter)).collect();
            assert!(missing.len() < 3, "{}: {missing}", keyboard.language);
        }
    }

    #[test]
    fn reads_what_each_system_calls_a_keyboard() {
        let names = |layouts: &str| get().names_of(layouts);
        assert_eq!(names("[('xkb', 'us'), ('xkb', 'ua')]"), "Ukrainian");
        assert_eq!(
            names("[('xkb', 'in+tam'), ('xkb', 'ru')]"),
            "Tamil Russian Hindi"
        );
        assert_eq!(
            names("rules: evdev\nmodel: pc105\nlayout: us,ara,ir"),
            "Arabic Persian"
        );
        let mac =
            "{ InputSourceKind = \"Keyboard Layout\"; \"KeyboardLayout Name\" = Byelorussian; }";
        let find = |installed: &str| {
            let mut found = get().keyboards.iter();
            found
                .find(|k| k.place_in(installed).is_some())
                .map(|k| k.language.as_str())
        };
        assert_eq!(find(mac), Some("Belarusian"));
        assert_eq!(find("English Bangla"), Some("Bengali"));
        assert_eq!(find("English French"), None);
    }

    #[test]
    fn words_are_folded_so_any_spelling_matches() {
        let languages = get();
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
    fn a_word_finds_what_another_system_has_in_its_place() {
        let languages = parse(&[(
            "ru.toml",
            "name = \"Russian\"\n[apps]\nnotepad = [\"блокнот\"]",
        )]);
        for word in ["блокнот", "notepad"] {
            let pair = (word.to_string(), "textedit".to_string());
            assert!(languages.apps.contains(&pair), "{word}");
        }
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
        assert_eq!(languages.command("cmd:lock"), ["las"]);
        assert_eq!(languages.problems.len(), 3, "{:?}", languages.problems);
        assert!(languages.problems[0].starts_with("typo.toml"));
    }

    #[test]
    fn every_word_points_at_something_real() {
        let languages = get();
        for id in languages.commands.keys() {
            assert!(
                crate::commands::all().any(|c| c.id == id),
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
        for code in languages.languages.values() {
            let mut known = crate::translate::LANGUAGES.iter();
            assert!(known.any(|(c, ..)| c == code), "[languages] {code}");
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
