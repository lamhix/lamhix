//! Words in other languages: the files in `languages/` (built in) and any in the
//! `languages` folder beside settings.toml. All of them are on at once, next to the
//! English words in the code: nobody types another language's words by accident, so
//! there is nothing to choose. How to add one: docs/languages.md.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use serde::Deserialize;

/// Apps of Windows, and what macOS and Linux have in their place: a word for the first finds
/// the second too.
const ELSEWHERE: &[(&str, &str)] = &[
    ("notepad", "textedit"),
    ("notepad", "text editor"),
    ("task manager", "activity monitor"),
    ("task manager", "system monitor"),
];

/// The languages Lamhix comes with, by file name.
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
    currencies: HashMap<String, Vec<String>>,
    cities: HashMap<String, Vec<String>>,
    languages: HashMap<String, Vec<String>>,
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
    /// Times of scheduled tasks: "every day at 9:00", "tomorrow at 9:00", "in 10 minutes",
    /// "remind me". `daily` is "every day" in one piece, and `monthly` "every month";
    /// `day_of_month` is what comes before the number of a day: "on the 5th".
    pub every: Vec<String>,
    pub daily: Vec<String>,
    pub at: Vec<String>,
    pub after: Vec<String>,
    pub today: Vec<String>,
    pub tomorrow: Vec<String>,
    pub day: Vec<String>,
    pub weekday: Vec<String>,
    pub month: Vec<String>,
    pub monthly: Vec<String>,
    pub day_of_month: Vec<String>,
    pub and: Vec<String>,
    pub remind: Vec<String>,
    pub monday: Vec<String>,
    pub tuesday: Vec<String>,
    pub wednesday: Vec<String>,
    pub thursday: Vec<String>,
    pub friday: Vec<String>,
    pub saturday: Vec<String>,
    pub sunday: Vec<String>,
}

impl Words {
    fn fields(&mut self) -> [&mut Vec<String>; 35] {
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
            &mut self.every,
            &mut self.daily,
            &mut self.at,
            &mut self.after,
            &mut self.today,
            &mut self.tomorrow,
            &mut self.day,
            &mut self.weekday,
            &mut self.month,
            &mut self.monthly,
            &mut self.day_of_month,
            &mut self.and,
            &mut self.remind,
            &mut self.monday,
            &mut self.tuesday,
            &mut self.wednesday,
            &mut self.thursday,
            &mut self.friday,
            &mut self.saturday,
            &mut self.sunday,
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
    /// Other names the system may call it by.
    also: Vec<String>,
    /// What Linux calls it.
    xkb: Vec<String>,
    /// One of the many in keyboards.toml: for searches only if you have it.
    pub rare: bool,
}

impl Keyboard {
    /// Where `installed` (see [`crate::layouts::fix`]) names this keyboard.
    pub fn place_in(&self, installed: &str) -> Option<usize> {
        let installed = installed.to_lowercase();
        let place = |name: &String| {
            // Whole names: "Byelorussian" isn't Russian.
            let starts = |at: &usize| !installed[..*at].ends_with(char::is_alphabetic);
            let name = name.to_lowercase();
            let mut found = installed.match_indices(&name).map(|(at, _)| at);
            found.find(starts)
        };
        let names = std::iter::once(&self.language).chain(&self.also);
        names.filter_map(place).min()
    }
}

/// A keyboard in keyboards.toml.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rare {
    #[serde(default)]
    also: Vec<String>,
    xkb: Vec<String>,
    keys: String,
}

/// Longest first, so that a key which types two characters is found before one with the first.
fn sorted(mut keys: Vec<(String, char)>) -> Vec<(String, char)> {
    keys.sort_by(|(a, _), (b, _)| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
    keys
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
    /// Those of both that are several words.
    phrases: HashSet<String>,
    /// Word to the English words of emoji names.
    emoji: HashMap<String, String>,
    /// Word to ISO code.
    currencies: HashMap<String, String>,
    /// Word to time zone.
    cities: HashMap<String, String>,
    /// Name of a language to its code.
    languages: HashMap<String, String>,
    pub words: Words,
    /// Files that couldn't be used, with why.
    pub problems: Vec<String>,
}

/// Text as queries are compared: trimmed, lowercase, without accents, Arabic spellings
/// unified. "Écran" and "ecran" are the same.
pub fn fold(text: &str) -> String {
    let lower = text.trim().to_lowercase();
    crate::layouts::normalize_arabic(&lower.chars().filter_map(plain).collect::<String>())
}

/// A lowercase letter as people type it in a hurry.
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
        // Persian letters, as Arabic writes them.
        'ی' => 'ي',
        'ک' => 'ك',
        '\u{200C}' | '\u{3000}' => ' ',
        // Hindi's letters with a dot, in one piece.
        '\u{0958}' => 'क',
        '\u{0959}' => 'ख',
        '\u{095A}' => 'ग',
        '\u{095B}' => 'ज',
        '\u{095C}' => 'ड',
        '\u{095D}' => 'ढ',
        '\u{095E}' => 'फ',
        // Accents on their own.
        '\u{0300}'..='\u{036F}' | '\u{093C}' => return None,
        _ => c,
    })
}

/// Whether `query` (folded) is on its way to `word`. One in the letters of English has to
/// be typed in full, or four letters from its start: shorter ones are parts of English
/// words and of the names of apps.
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

    /// The keyboards that no language file has.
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

    /// The languages of the keyboards that Linux lists as `layouts`: xkb's codes, among
    /// whatever else the program that was asked says.
    pub fn names_of(&self, layouts: &str) -> String {
        let mut codes: Vec<&str> = layouts
            .split(|c: char| !c.is_ascii_alphanumeric())
            .collect();
        // "in" is India, and which of its keyboards comes after it.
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

    /// More words for one of Lamhix's commands, by its id ("cmd:lock").
    pub fn command(&self, id: &str) -> &[String] {
        self.commands.get(id).map_or(&[], Vec::as_slice)
    }

    /// More words for a page of the system's settings, by its title ("Wi-Fi").
    pub fn settings_page(&self, title: &str) -> &[String] {
        self.settings.get(title).map_or(&[], Vec::as_slice)
    }

    /// The English words of emoji names that `word` means ("قلب" → "heart").
    pub fn emoji(&self, word: &str) -> Option<&str> {
        self.emoji.get(&fold(word)).map(String::as_str)
    }

    /// The ISO code of a currency name ("دينار" → "JOD").
    pub fn currency(&self, word: &str) -> Option<&str> {
        self.currencies.get(&fold(word)).map(String::as_str)
    }

    /// The code of a language's name ("إسباني" → "es").
    pub fn language(&self, word: &str) -> Option<&str> {
        self.languages.get(&fold(word)).map(String::as_str)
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
    // "Ordner suchen" is the name of a command, not a search for a folder called "suchen".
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
            // Some have a key or two without one.
            assert!(missing.len() < 3, "{}: {missing}", keyboard.language);
        }
    }

    #[test]
    fn reads_what_each_system_calls_a_keyboard() {
        // GNOME's settings, then `setxkbmap -query`.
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
        // macOS lists them with their names, Windows by their languages.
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

    /// A typo in a language file would quietly do nothing: every key must name something.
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
