use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::ai::{self, Choice, Provider};
use crate::items::{Action, Glyph, Item};

pub const HOTKEY: &str = if cfg!(target_os = "macos") {
    "Cmd+Space"
} else {
    "Alt+Space"
};

pub fn is_default_elsewhere(hotkey: &str) -> bool {
    hotkey != HOTKEY && ["Alt+Space", "Cmd+Space"].contains(&hotkey)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: String,
    pub search_engine: String,
    pub translate_to: String,
    pub theme: String,
    pub accent: String,
    pub clipboard_history: Option<bool>,
    pub share_copies: Option<bool>,
    pub keep_alike: Vec<String>,
    pub share_not_from: String,
    pub aliases: BTreeMap<String, String>,
    pub hotkeys: BTreeMap<String, String>,
    pub short_names: BTreeMap<String, String>,
    pub snippets: BTreeMap<String, String>,
    pub snippet_expansion: Option<bool>,
    pub window_gap: u32,
    pub cycle_sizes: Option<bool>,
    pub mouse_keys: String,
    pub places: BTreeMap<String, String>,
    pub workspaces: BTreeMap<String, Vec<crate::workspaces::Spot>>,
    pub ai: Option<String>,
    pub ai_added: Vec<String>,
    pub ai_do: Option<String>,
    pub do_without_word: Option<bool>,
    pub ai_models: BTreeMap<String, String>,
    pub ai_efforts: BTreeMap<String, String>,
    pub ai_commands: BTreeMap<String, String>,
    pub ai_command_models: BTreeMap<String, String>,
    pub ai_web: Option<bool>,
    pub keep_chats: Option<bool>,
    pub open_at: Option<f32>,
    pub open_across: Option<f32>,
    pub auto_update: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            hotkey: HOTKEY.into(),
            search_engine: "google".into(),
            translate_to: "auto".into(),
            theme: "system".into(),
            accent: "olive".into(),
            clipboard_history: None,
            share_copies: None,
            keep_alike: Vec::new(),
            share_not_from: String::new(),
            aliases: BTreeMap::new(),
            hotkeys: BTreeMap::new(),
            short_names: BTreeMap::new(),
            snippets: BTreeMap::new(),
            snippet_expansion: None,
            window_gap: 0,
            cycle_sizes: None,
            mouse_keys: String::new(),
            places: BTreeMap::new(),
            workspaces: BTreeMap::new(),
            ai: None,
            ai_models: BTreeMap::new(),
            ai_efforts: BTreeMap::new(),
            ai_added: Vec::new(),
            ai_do: None,
            do_without_word: None,
            ai_commands: BTreeMap::new(),
            ai_command_models: BTreeMap::new(),
            ai_web: None,
            keep_chats: None,
            open_at: None,
            open_across: None,
            auto_update: None,
        }
    }
}

pub fn template() -> String {
    TEMPLATE.replace("{hotkey}", HOTKEY)
}

const TEMPLATE: &str = r#"# Lamhix settings. Saved changes apply the next time the launcher opens.

# Shows and hides the launcher. Examples: "Alt+Space", "Ctrl+Shift+K", "Super+Space".
# On a Mac, Alt is the Option key and Super (or Cmd) the Command key: "Cmd+Space".
# (On Wayland bind `lamhix toggle` in your compositor instead.)
hotkey = "{hotkey}"

# Engine for the "Search … for" row: google, ddg, bing, brave, kagi.
search_engine = "google"

# What "tr hello" translates into, by code: "es", "fr", "ja"… "auto" is the language your
# system or your keyboard is in.
translate_to = "auto"

# Colours: "system" follows the system's light or dark mode; or "dark", "light".
theme = "system"
# The accent colour: olive, blue, purple, rose, teal, amber.
accent = "olive"

# Where Lamhix opens, in percent. Up: 0 is the bottom of the screen, 100 the top; across: 0 is
# the left side, 100 the right. Unset means its usual place, in the middle.
# open_at = 80
# open_across = 50

# Keep a history of the text, images and files you copy (type "clip " to search it).
# Copies that password managers mark as secret are skipped.
# clipboard_history = false

# With another computer paired (Settings > My Computers): send it what you copy, except
# from these apps. Unset means on for Windows and macOS.
# share_copies = true
# share_not_from = "KeePassXC, Signal"
# What is kept the same on the paired computers that have it here too. Any of: "snippets",
# "aliases", "hotkeys", "short_names", "places", "pinned", "scripts", "extensions", "colours", "search".
# keep_alike = ["snippets", "scripts"]

# Look for new versions of Lamhix and of extensions from the store, and install them while
# it is hidden (on unless set to false). "Check for Updates" in Lamhix and `lamhix update` work either way.
# auto_update = true

# Typing ; and a snippet's name in any app (;sig) turns it into the snippet.
# Unset means on for Windows and macOS (Accessibility allowed), where it works so far.
# snippet_expansion = true

# Type the name on the left, press Enter, and the right side opens:
# a web address, a file or a folder. Put {query} in it for a quicklink:
# "jira 123" opens the address with 123 in place of {query}.
[aliases]
# gh = "https://github.com/notifications"
# jira = "https://example.atlassian.net/browse/{query}"
# dl = "~/Downloads"
# mail = "https://mail.google.com"

# Hotkeys that work in any app, and short names that put a result first when typed. Set
# them from Lamhix: press Ctrl+K (Cmd+K) on any result.
# [hotkeys]
# "mode:clipboard" = "Ctrl+Alt+V"
# "mode:files" = "Alt+O then F"        # two steps: Alt+O, let go, F
# [short_names]
# "cmd:lock" = "l"

# Text you paste often. Type the name (or ; to list them all), Enter pastes it where you
# were typing. Placeholders: {date} {time} {datetime} {clipboard} {uuid}.
# In any other app, typing ; and the name (;sig) turns it into the text.
[snippets]
# sig = "Best regards,\nYour Name"
# addr = "Your address"
# stamp = "Checked on {datetime}"

# Whose AI answers questions and does the AI commands: "chatgpt", "openai", "claude",
# "claude-code", "gemini" or "ollama". Settings > AI signs in or takes a key; keys are kept
# in the system's own store, never in this file. Unset means none.
# ai = "ollama"
# All that you use, when there are more: their models can be chosen for a question, for a
# command and for what you type after "do".
# ai_added = ["claude-code", "claude", "ollama"]
# ai_do = "claude-code haiku"

# Offer to do what you type without "do" in front: "open firefox on the left". Nothing goes to
# the AI until you press Enter. Unset means off.
# do_without_word = true

# Let it look things up on the web when a question needs it, and show where from. Unset
# means off. With a key, a search may cost a little more.
# ai_web = true

# Keep your last 50 conversations on this computer. false: they are gone when Lamhix closes.
# keep_chats = true

# Your own AI commands for the text you select in any app: the name you type, and what to do
# with the text. The answer replaces it, or is only shown with "show:" in front.
# [ai_commands]
# "To bullet points" = "Turn it into short bullet points."
# "Suggest a reply" = "show: Suggest a short reply to this message."

# Another AI, model or effort for a command: ours are fix, shorter, friendlier, formal,
# translate, summarize, explain and write.
# [ai_command_models]
# fix = "claude-code haiku low"
# "Suggest a reply" = "ollama qwen3:8b"

# Windows that Lamhix places ("Left Half" and the others): the room between two of them and
# at the edges of the screen, in pixels.
# window_gap = 8
# The hotkey of a half, pressed again, goes on to two thirds and a third (on unless false).
# cycle_sizes = true
# Keys to hold while the mouse goes to a side of the screen, a corner or the top: the window it
# was over goes there. Any of Ctrl, Alt, Shift and Super, one or more. Unset means off.
# mouse_keys = "Ctrl+Super"

# Your own places for windows: x, y, width and height in percent of the screen.
# [places]
# Reading = "20 0 60 100"

# Windows that open together, each in its place. Type "ws " and a name in Lamhix to save the
# windows open now; "at" is x, y, width and height in percent of the display.
# [workspaces]
# work = [
#   { app = "Visual Studio Code", folder = "~/code/site", display = 1, at = [0, 0, 60, 100] },
#   { app = "Firefox", display = 1, at = [60, 0, 40, 100] },
# ]
"#;

impl Settings {
    pub fn gaps(&self) -> crate::placement::Gaps {
        let gap = self.window_gap.min(200) as i32;
        crate::placement::Gaps {
            windows: gap,
            screen: gap,
        }
    }

    pub fn ai_provider(&self) -> Option<crate::ai::Provider> {
        crate::ai::Provider::by_id(self.ai.as_deref()?)
    }

    pub fn ais(&self) -> Vec<Provider> {
        let listed = self.ai_added.iter().map(String::as_str);
        ai::added(
            listed,
            self.ai_provider(),
            self.ai_command_models.values().map(String::as_str),
        )
    }

    pub fn ai_for_steps(&self) -> Option<Choice> {
        let choice = Choice::parse(self.ai_do.as_deref()?)?;
        self.ais().contains(&choice.provider).then_some(choice)
    }

    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("LAMHIX_SETTINGS") {
            return Some(PathBuf::from(path));
        }
        dirs::config_dir().map(|d| d.join("lamhix").join("settings.toml"))
    }

    pub fn parse(text: &str) -> (Self, Option<String>) {
        match toml::from_str(text) {
            Ok(settings) => (settings, None),
            Err(err) => (Self::default(), Some(err.to_string())),
        }
    }

    pub fn load(path: &Path) -> (Self, Option<String>) {
        let (settings, error) = match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => (Self::default(), None),
            Err(err) => (Self::default(), Some(err.to_string())),
        };
        if error.is_none() {
            return (settings, None);
        }
        let careful = Self {
            clipboard_history: Some(false),
            share_copies: Some(false),
            ..Self::default()
        };
        (careful, error)
    }

    pub fn ensure_file(path: &Path) -> anyhow::Result<()> {
        if !path.exists() {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(path, template())?;
        }
        Ok(())
    }
}

pub fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn alias_items(query: &str, aliases: &BTreeMap<String, String>) -> Vec<Item> {
    let typed = query.trim_start();
    if let Some((name, text)) = typed.split_once(' ')
        && let text = text.trim()
        && !text.is_empty()
        && let Some((name, target)) = aliases.iter().find(|(alias, target)| {
            alias.to_lowercase() == name.to_lowercase() && takes_query(target)
        })
    {
        let filled = fill(target, text);
        return vec![
            Item::new(
                format!("alias:{name}"),
                format!("{name}: {text}"),
                Action::Open(expand_home(&filled)),
            )
            .subtitle(filled)
            .kind("Quicklink")
            .glyph(Glyph::Text("↗".into())),
        ];
    }
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<(&String, &String)> = aliases
        .iter()
        .filter(|(name, _)| name.to_lowercase().starts_with(&query))
        .collect();
    matches.sort_by_key(|(name, _)| (name.to_lowercase() != query, name.len()));
    matches
        .into_iter()
        .map(|(name, target)| alias_row(name, target))
        .collect()
}

pub fn alias(name: &str, aliases: &BTreeMap<String, String>) -> Option<Item> {
    let (name, target) = aliases.get_key_value(name)?;
    Some(alias_row(name, target))
}

fn alias_row(name: &str, target: &str) -> Item {
    let item = if takes_query(target) {
        Item::new(
            format!("alias:{name}"),
            name,
            Action::SetQuery(format!("{name} ")),
        )
        .kind("Quicklink")
    } else {
        Item::new(
            format!("alias:{name}"),
            name,
            Action::Open(expand_home(target)),
        )
        .kind("Quicklink")
    };
    item.subtitle(target).glyph(Glyph::Text("↗".into()))
}

const PLACEHOLDERS: [&str; 2] = ["{query}", "{q}"];

fn takes_query(target: &str) -> bool {
    PLACEHOLDERS.iter().any(|p| target.contains(p))
}

fn fill(target: &str, text: &str) -> String {
    let web = target.starts_with("http://") || target.starts_with("https://");
    let text = if web {
        crate::web::encode(text)
    } else {
        text.replace('\n', " ")
    };
    PLACEHOLDERS
        .iter()
        .fold(target.to_string(), |out, p| out.replace(p, &text))
}

pub(crate) fn expand_home(target: &str) -> String {
    match (target.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => target.to_string(),
    }
}

pub(crate) fn shorten_home(path: &str) -> String {
    let home = dirs::home_dir().map(|home| home.to_string_lossy().into_owned());
    match home.and_then(|home| path.strip_prefix(home.as_str())) {
        Some(rest) if rest.starts_with(['/', '\\']) => format!("~{}", rest.replace('\\', "/")),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mistake_in_the_file_does_not_turn_on_what_it_turned_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert_eq!(Settings::load(&path).1, None);
        assert_eq!(Settings::load(&path).0.share_copies, None);
        for text in [&b"share_copies = false\ntheme = dark\n"[..], b"\xff\xfe"] {
            std::fs::write(&path, text).unwrap();
            let (settings, error) = Settings::load(&path);
            assert!(error.is_some());
            assert_eq!(settings.share_copies, Some(false));
            assert_eq!(settings.clipboard_history, Some(false));
        }
    }

    #[test]
    fn template_parses_to_the_defaults() {
        assert_eq!(Settings::parse(&template()), (Settings::default(), None));
    }

    #[test]
    fn what_it_no_longer_knows_is_left_alone() {
        let old = "theme = \"dark\"\n[extensions]\nprayer = true\n[prayer]\ncity = \"Amman\"\n";
        let (settings, error) = Settings::parse(old);
        assert_eq!((settings.theme.as_str(), error), ("dark", None));
    }

    #[test]
    fn partial_files_keep_other_defaults() {
        let (settings, error) =
            Settings::parse("search_engine = \"ddg\"\n[aliases]\ngh = \"https://github.com\"\n");
        assert!(error.is_none());
        assert_eq!(settings.search_engine, "ddg");
        assert_eq!(settings.hotkey, HOTKEY);
        assert_eq!(settings.aliases["gh"], "https://github.com");
    }

    #[test]
    fn broken_files_report_and_fall_back() {
        let (settings, error) = Settings::parse("hotkey = ");
        assert_eq!(settings, Settings::default());
        assert!(error.is_some());
    }

    #[test]
    fn aliases_match_exactly_first() {
        let aliases = BTreeMap::from([
            ("gh".to_string(), "https://github.com".to_string()),
            ("ghost".to_string(), "https://ghost.org".to_string()),
        ]);
        let names: Vec<String> = alias_items("gh", &aliases)
            .into_iter()
            .map(|i| i.title)
            .collect();
        assert_eq!(names, vec!["gh", "ghost"]);
        assert!(alias_items("x", &aliases).is_empty());
        assert!(alias_items("", &aliases).is_empty());
    }

    #[test]
    fn quicklinks_fill_the_typed_text() {
        let aliases = BTreeMap::from([
            (
                "tw".to_string(),
                "https://x.com/search?q={query}".to_string(),
            ),
            ("gh".to_string(), "https://github.com".to_string()),
        ]);
        let filled = alias_items("tw rust lang", &aliases);
        assert_eq!(filled.len(), 1);
        assert_eq!(filled[0].title, "tw: rust lang");
        assert!(
            matches!(&filled[0].action, Action::Open(url) if url == "https://x.com/search?q=rust%20lang")
        );

        let bare = alias_items("tw", &aliases);
        assert!(matches!(&bare[0].action, Action::SetQuery(q) if q == "tw "));

        assert!(alias_items("gh zed", &aliases).is_empty());
    }

    #[test]
    fn file_is_created_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lamhix").join("settings.toml");
        Settings::ensure_file(&path).unwrap();
        std::fs::write(&path, "hotkey = \"Ctrl+Space\"").unwrap();
        Settings::ensure_file(&path).unwrap();
        assert_eq!(Settings::load(&path).0.hotkey, "Ctrl+Space");
    }
}
