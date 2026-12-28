//! `settings.toml`: the hotkey, the web search engine, clipboard history and aliases.
//!
//! Every field is optional; a missing or broken file means defaults (and a broken one is
//! reported, never fatal). The app reloads it when it changes.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

/// Shows and hides the launcher until another one is chosen.
pub const HOTKEY: &str = if cfg!(target_os = "macos") {
    "Cmd+Space"
} else {
    "Alt+Space"
};

/// Whether `hotkey` is only what Lamhix starts with on another system.
pub fn is_default_elsewhere(hotkey: &str) -> bool {
    hotkey != HOTKEY && ["Alt+Space", "Cmd+Space"].contains(&hotkey)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Shows and hides the launcher, e.g. "Alt+Space", "Ctrl+Shift+K", "Super+Space".
    pub hotkey: String,
    /// Engine for the "Search the web" row: google, ddg, bing, brave, kagi.
    pub search_engine: String,
    /// Language `tr` translates into, by code ("es"), or auto.
    pub translate_to: String,
    /// system (follow light or dark mode), dark or light.
    pub theme: String,
    /// The accent colour: olive, blue, purple, rose, teal, amber.
    pub accent: String,
    /// Keep clipboard history. Unset: on.
    pub clipboard_history: Option<bool>,
    /// Send what is copied to the paired computers. Unset: on where private copies can be
    /// detected (Windows and macOS).
    pub share_copies: Option<bool>,
    /// What is kept the same as on the paired computers (see `sync::PARTS`).
    pub keep_alike: Vec<String>,
    /// Apps whose copies are never sent, separated by commas.
    pub share_not_from: String,
    /// Your own shortcuts: type the name, Enter opens the URL, file or folder.
    pub aliases: BTreeMap<String, String>,
    /// Hotkeys for results, by id: `"cmd:lock" = "Ctrl+Alt+L"` (see `shortcuts`).
    pub hotkeys: BTreeMap<String, String>,
    /// Short names that put a result first, by id: `"cmd:lock" = "l"`.
    pub short_names: BTreeMap<String, String>,
    /// Saved text to paste: name to text, with {date}, {time}, {clipboard}… placeholders.
    pub snippets: BTreeMap<String, String>,
    /// Typing `;name` in any app turns it into that snippet. Unset: on where supported.
    pub snippet_expansion: Option<bool>,
    /// Room around the windows that Lamhix places, in pixels.
    pub window_gap: u32,
    /// The hotkey of a half, pressed again, goes on to two thirds and a third. Unset: on.
    pub cycle_sizes: Option<bool>,
    /// The keys that, held, let the mouse place windows (see `gesture::KEYS`). Unset: off.
    pub mouse_keys: String,
    /// Your own places for windows: name to "x y width height" in percent of the screen.
    pub places: BTreeMap<String, String>,
    /// Windows kept together under a name (see `workspaces`).
    pub workspaces: BTreeMap<String, Vec<crate::workspaces::Spot>>,
    /// Whose AI answers (see `ai::Provider::id`). Unset: none, and nothing is asked.
    pub ai: Option<String>,
    /// The model picked for each provider, by its id.
    pub ai_models: BTreeMap<String, String>,
    /// How hard each provider's model thinks, by the provider's id. Unset: the model's own way.
    pub ai_efforts: BTreeMap<String, String>,
    /// Your own AI commands: name to what is done with the selected text.
    pub ai_commands: BTreeMap<String, String>,
    /// Who answers an AI command, by its name, where that isn't the usual one (see
    /// `ai::Choice`).
    pub ai_command_models: BTreeMap<String, String>,
    /// Let the AI look things up on the web. Unset: off.
    pub ai_web: Option<bool>,
    /// Keep conversations with the AI until they are deleted. Unset: on.
    pub keep_chats: Option<bool>,
    /// How high Lamhix opens, in percent: 0 is the bottom of the screen, 100 the top. Unset:
    /// its usual place, from the middle down.
    pub open_at: Option<u32>,
    /// Look for new releases and install them while Lamhix is hidden. Unset: on.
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
            ai_commands: BTreeMap::new(),
            ai_command_models: BTreeMap::new(),
            ai_web: None,
            keep_chats: None,
            open_at: None,
            auto_update: None,
        }
    }
}

/// Written the first time settings are opened, so every option is visible.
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

# How high Lamhix opens, in percent: 0 is the bottom of the screen, 100 the top. Unset means
# its usual place, from the middle down.
# open_at = 80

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
    /// The room to leave around windows.
    pub fn gaps(&self) -> crate::placement::Gaps {
        // More than this is a mistake, and leaves no room for the windows.
        let gap = self.window_gap.min(200) as i32;
        crate::placement::Gaps {
            windows: gap,
            screen: gap,
        }
    }

    /// Whose AI answers, once the user chose one.
    pub fn ai_provider(&self) -> Option<crate::ai::Provider> {
        crate::ai::Provider::by_id(self.ai.as_deref()?)
    }

    /// `<config dir>/lamhix/settings.toml`, e.g. `%APPDATA%\lamhix\settings.toml`.
    /// `LAMHIX_SETTINGS` if set (tests use their own file), else
    /// `<config dir>/lamhix/settings.toml`.
    pub fn default_path() -> Option<PathBuf> {
        if let Some(path) = std::env::var_os("LAMHIX_SETTINGS") {
            return Some(PathBuf::from(path));
        }
        dirs::config_dir().map(|d| d.join("lamhix").join("settings.toml"))
    }

    /// Parse settings text. On an error, the defaults and a message for the user.
    pub fn parse(text: &str) -> (Self, Option<String>) {
        match toml::from_str(text) {
            Ok(settings) => (settings, None),
            Err(err) => (Self::default(), Some(err.to_string())),
        }
    }

    /// Load `path`; a missing file is defaults without an error. With an error it is
    /// defaults too, except that copies are neither kept nor shared: the file may say so.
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

    /// Create `path` from [`template`] if it doesn't exist yet.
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

/// When `path` was last changed, to notice edits.
pub fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// Alias rows for `query`: an exact name first, then names starting with it.
///
/// An alias whose target holds `{query}` is a quicklink: "jira 123" opens it with 123
/// in place (percent-encoded in web addresses), and picking it without text puts its name
/// in the search box, ready for the text.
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

/// The alias with exactly this name.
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
        .kind("Alias")
    };
    item.subtitle(target).glyph(Glyph::Text("↗".into()))
}

const PLACEHOLDERS: [&str; 2] = ["{query}", "{q}"];

fn takes_query(target: &str) -> bool {
    PLACEHOLDERS.iter().any(|p| target.contains(p))
}

/// `target` with its placeholders replaced by `text`, encoded when it is a web address.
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

/// `~/x` to the home folder.
pub(crate) fn expand_home(target: &str) -> String {
    match (target.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest).to_string_lossy().into_owned(),
        _ => target.to_string(),
    }
}

/// A path in the home folder as `~/…`, the same on every computer; others as they are.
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

        // Text after a plain alias is a normal search, not a quicklink.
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
