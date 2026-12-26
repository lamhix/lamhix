//! Themes: the colours of Lamhix as files to change and share.
//!
//! A theme is a small `.toml` file in the `themes` folder beside settings.toml, with three
//! colours for dark, for light, or for both; the rest is made from them (see [`EXAMPLE`]).
//! The themes of the Zed editor (`.json`) work there as they are. Some well-known ones are
//! built in.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::SystemTime;

use serde::{Deserialize, Deserializer};

use crate::commands::Command;
use crate::items::{Action, Glyph, Item};
use crate::lang::fold;
use crate::preferences::THEMES;

/// Type this to choose one.
pub const PREFIX: &str = "theme ";

const BUILT_IN: &[(&str, &str)] = &[
    ("catppuccin", include_str!("../themes/catppuccin.toml")),
    ("dracula", include_str!("../themes/dracula.toml")),
    ("everforest", include_str!("../themes/everforest.toml")),
    ("gruvbox", include_str!("../themes/gruvbox.toml")),
    ("nord", include_str!("../themes/nord.toml")),
    ("rose-pine", include_str!("../themes/rose-pine.toml")),
    ("solarized", include_str!("../themes/solarized.toml")),
    ("tokyo-night", include_str!("../themes/tokyo-night.toml")),
];

/// Put in a new `themes` folder, to start from.
const EXAMPLE: &str = r##"# A theme for Lamhix. Change the colours, save, and open Lamhix: it is under "My Theme" when
# you type "theme" and a space. To share it, send this file.
name = "My Theme"

# With both [dark] and [light] it follows the system; leave one out and it is always the other.
[dark]
background = "#14171f"
text = "#e6e9f0"
accent = "#7fd1b9"      # the selected row, the cursor and the logo
# The rest is made from those three. Take away the # in front to choose it yourself:
# muted = "#9aa1b1"     # second lines and hints
# faint = "#6b7280"     # the quietest text
# raised = "#232733"    # behind icons
# warning = "#e0a96a"
# opacity = 0.92        # 1 lets nothing of the desktop through

[light]
background = "#f7f8fa"
text = "#1d2129"
accent = "#1f7a63"
"##;

/// The colours of one side of a theme, as 0xRRGGBB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    pub background: u32,
    pub text: u32,
    pub accent: u32,
    pub muted: u32,
    pub faint: u32,
    /// Behind icons.
    pub raised: u32,
    pub warning: Option<u32>,
    /// How much of the desktop the window hides, 255 for all of it.
    pub opacity: Option<u8>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Theme {
    /// What settings.toml says: the file's name without its ending.
    pub id: String,
    pub name: String,
    pub dark: Option<Colours>,
    pub light: Option<Colours>,
    /// From the themes folder.
    pub own: bool,
}

impl Theme {
    /// The colours to draw with, and whether they are the dark ones: those the system asks
    /// for where the theme has both.
    pub fn colours(&self, dark: bool) -> (Colours, bool) {
        let (wanted, other) = if dark {
            (self.dark, self.light)
        } else {
            (self.light, self.dark)
        };
        match (wanted, other) {
            (Some(colours), _) => (colours, dark),
            (None, Some(colours)) => (colours, !dark),
            (None, None) => unreachable!("a theme without colours isn't read"),
        }
    }
}

// ---- files -----------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    name: Option<String>,
    dark: Option<Side>,
    light: Option<Side>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Side {
    background: Colour,
    text: Colour,
    accent: Colour,
    muted: Option<Colour>,
    faint: Option<Colour>,
    raised: Option<Colour>,
    warning: Option<Colour>,
    opacity: Option<f32>,
}

/// "#88c0d0", or with an alpha behind it that is left out.
#[derive(Clone, Copy)]
struct Colour(u32);

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from)?;
        let colour = match text.len() {
            9 => text.get(..7).and_then(crate::tools::parse_color),
            _ => crate::tools::parse_color(&text),
        };
        colour.map(Colour).ok_or_else(|| {
            serde::de::Error::custom(format!("{text:?} is no colour: write it like \"#88c0d0\""))
        })
    }
}

impl From<Side> for Colours {
    fn from(side: Side) -> Self {
        let (background, text) = (side.background.0, side.text.0);
        let or = |colour: Option<Colour>, made: u32| colour.map_or(made, |colour| colour.0);
        Self {
            background,
            text,
            accent: side.accent.0,
            muted: or(side.muted, quieter(text, background, 0.32, 4.2)),
            faint: or(side.faint, quieter(text, background, 0.5, 3.)),
            raised: or(side.raised, mix(text, background, 0.9)),
            warning: side.warning.map(|colour| colour.0),
            opacity: side
                .opacity
                .map(|opacity| (opacity.clamp(0.3, 1.) * 255.).round() as u8),
        }
    }
}

/// `a` with `amount` (0 to 1) of `b` in it.
pub fn mix(a: u32, b: u32, amount: f32) -> u32 {
    [16, 8, 0].into_iter().fold(0, |mixed, shift| {
        let (a, b) = ((a >> shift & 0xff) as f32, (b >> shift & 0xff) as f32);
        mixed | ((a + (b - a) * amount).round() as u32) << shift
    })
}

/// How far apart two colours are to the eye, 1 to 21 (WCAG).
fn contrast(a: u32, b: u32) -> f32 {
    let light = |colour: u32| {
        let part = |shift: u32| {
            let c = (colour >> shift & 0xff) as f32 / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0) + 0.05
    };
    let (a, b) = (light(a), light(b));
    a.max(b) / a.min(b)
}

/// `text` with up to `amount` of the background in it, less where it could no longer be
/// read: at `least` that far apart.
fn quieter(text: u32, background: u32, amount: f32, least: f32) -> u32 {
    let steps = (0..=20).map(|step| amount * (1. - step as f32 / 20.));
    steps
        .map(|amount| mix(text, background, amount))
        .find(|colour| contrast(*colour, background) >= least)
        .unwrap_or(text)
}

fn read(id: &str, text: &str, own: bool) -> Result<Theme, String> {
    let file: File = toml::from_str(text).map_err(|err| {
        let line = err.span().map_or(1, |span| {
            text[..span.start.min(text.len())].matches('\n').count() + 1
        });
        format!("line {line}: {}", err.message())
    })?;
    if file.dark.is_none() && file.light.is_none() {
        return Err("it needs a [dark] or a [light] part".into());
    }
    Ok(Theme {
        id: id.into(),
        name: file.name.unwrap_or_else(|| id.into()),
        dark: file.dark.map(Into::into),
        light: file.light.map(Into::into),
        own,
    })
}

#[derive(Deserialize)]
struct ZedFile {
    themes: Vec<ZedTheme>,
}

#[derive(Deserialize)]
struct ZedTheme {
    name: String,
    appearance: String,
    style: ZedStyle,
}

#[derive(Deserialize)]
struct ZedStyle {
    #[serde(rename = "elevated_surface.background")]
    elevated: Option<Colour>,
    background: Option<Colour>,
    text: Option<Colour>,
    #[serde(rename = "text.accent")]
    accent: Option<Colour>,
    #[serde(rename = "text.muted")]
    muted: Option<Colour>,
    #[serde(rename = "text.placeholder")]
    faint: Option<Colour>,
    warning: Option<Colour>,
}

/// The themes in a theme file of the Zed editor.
fn read_zed(text: &str) -> Result<Vec<Theme>, String> {
    let file: ZedFile = serde_json::from_str(text).map_err(|err| err.to_string())?;
    let themes = file.themes.into_iter().map(|theme| {
        let style = theme.style;
        let needed = |colour: Option<Colour>, what| {
            colour.ok_or_else(|| format!("{} has no {what}", theme.name))
        };
        let colours = Colours::from(Side {
            // What Zed draws its own command palette on.
            background: needed(style.elevated.or(style.background), "background")?,
            text: needed(style.text, "text")?,
            accent: needed(style.accent, "text.accent")?,
            muted: style.muted,
            faint: style.faint,
            raised: None,
            warning: style.warning,
            opacity: None,
        });
        let dark = theme.appearance == "dark";
        Ok(Theme {
            id: fold(&theme.name)
                .split_whitespace()
                .collect::<Vec<_>>()
                .join("-"),
            name: theme.name,
            dark: dark.then_some(colours),
            light: (!dark).then_some(colours),
            own: true,
        })
    });
    themes.collect()
}

// ---- what there is ---------------------------------------------------------------------

/// Every theme, by name, and what is wrong with the files that are none.
#[derive(Default)]
pub struct Themes {
    pub list: Vec<Theme>,
    /// The file's name, and the mistake.
    pub problems: Vec<(String, String)>,
}

impl Themes {
    /// The built-in ones and those in `dir`, which go before one of the same name.
    fn load(dir: Option<&Path>) -> Self {
        let mut themes = Self::default();
        for (path, _) in dir
            .map(crate::script_commands::signature)
            .unwrap_or_default()
        {
            let name = |part: Option<&std::ffi::OsStr>| {
                part.unwrap_or_default().to_string_lossy().into_owned()
            };
            let zed = match name(path.extension()).to_lowercase().as_str() {
                "toml" => false,
                "json" => true,
                _ => continue,
            };
            let found = std::fs::read_to_string(&path)
                .map_err(|err| err.to_string())
                .and_then(|text| match zed {
                    true => read_zed(&text),
                    false => read(&name(path.file_stem()), &text, true).map(|theme| vec![theme]),
                });
            match found {
                Ok(found) => themes.list.extend(found),
                Err(problem) => themes.problems.push((name(path.file_name()), problem)),
            }
        }
        for (id, text) in BUILT_IN {
            if themes.find(id).is_none() {
                let theme = read(id, text, false).expect("a test reads the built-in themes");
                themes.list.push(theme);
            }
        }
        themes.list.sort_by_key(|theme| fold(&theme.name));
        themes
    }

    pub fn find(&self, id: &str) -> Option<&Theme> {
        self.list
            .iter()
            .find(|theme| theme.id.eq_ignore_ascii_case(id))
    }
}

/// `themes` beside settings.toml.
pub fn folder() -> Option<PathBuf> {
    let settings = crate::settings::Settings::default_path()?;
    Some(settings.parent()?.join("themes"))
}

/// Make the folder, with an example in it the first time.
pub fn ensure_folder() -> anyhow::Result<PathBuf> {
    let dir = folder().ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    if !dir.exists() {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("my-theme.toml"), EXAMPLE)?;
    }
    Ok(dir)
}

type Signature = Vec<(PathBuf, Option<SystemTime>)>;

static LOADED: RwLock<Option<(Signature, Arc<Themes>)>> = RwLock::new(None);

/// Every theme, as the folder was when last looked at.
pub fn get() -> Arc<Themes> {
    if let Some((_, themes)) = &*LOADED.read().unwrap_or_else(|err| err.into_inner()) {
        return themes.clone();
    }
    reload_if_changed();
    LOADED
        .read()
        .unwrap_or_else(|err| err.into_inner())
        .as_ref()
        .map(|(_, themes)| themes.clone())
        .unwrap_or_default()
}

/// Read the folder again if a file in it changed; true if it did.
pub fn reload_if_changed() -> bool {
    let dir = folder();
    let signature = dir
        .as_deref()
        .map(crate::script_commands::signature)
        .unwrap_or_default();
    let mut loaded = LOADED.write().unwrap_or_else(|err| err.into_inner());
    if loaded
        .as_ref()
        .is_some_and(|(before, _)| *before == signature)
    {
        return false;
    }
    let themes = Themes::load(dir.as_deref());
    for (file, problem) in &themes.problems {
        log::warn!("theme {file}: {problem}");
    }
    *loaded = Some((signature, Arc::new(themes)));
    true
}

// ---- rows ------------------------------------------------------------------------------

/// The themes to choose from, for a query that starts with [`PREFIX`]; `current` is what
/// settings.toml says.
pub fn search(query: &str, themes: &Themes, current: &str) -> Option<Vec<Item>> {
    let start = query.trim_start();
    let prefix = start.get(..PREFIX.len())?;
    if !prefix.eq_ignore_ascii_case(PREFIX) {
        return None;
    }
    let typed = fold(&start[PREFIX.len()..]);
    let fits = |texts: &[&str]| {
        let texts = fold(&texts.join(" "));
        typed.split_whitespace().all(|word| texts.contains(word))
    };
    let current = if current.is_empty() {
        "system"
    } else {
        current
    };
    let row = |id: &str, name: &str, about: &str, glyph: Glyph| {
        let used = id.eq_ignore_ascii_case(current);
        let about = if used {
            format!("In use · {about}")
        } else {
            about.into()
        };
        Item::new(format!("theme:{id}"), name, Action::SetTheme(id.into()))
            .subtitle(about)
            .kind("Theme")
            .glyph(glyph)
    };
    let standard = THEMES
        .iter()
        .filter(|(id, name)| fits(&[id, name]))
        .map(|(id, name)| {
            let (about, glyph) = match *id {
                "dark" => ("With the accent colour from the settings", "●"),
                "light" => ("With the accent colour from the settings", "○"),
                _ => ("Light or dark, as your system is", "◐"),
            };
            row(id, name, about, Glyph::Text(glyph.into()))
        });
    let named = themes
        .list
        .iter()
        .filter(|theme| fits(&[&theme.id, &theme.name]))
        .map(|theme| {
            let about = match (theme.dark, theme.light) {
                (Some(_), Some(_)) => "Light or dark, as your system is",
                (Some(_), None) => "Dark",
                _ => "Light",
            };
            let about = if theme.own {
                format!("{about} · yours")
            } else {
                about.into()
            };
            row(
                &theme.id,
                &theme.name,
                &about,
                Glyph::Svg(picture(theme).into()),
            )
        });
    let mut rows: Vec<Item> = standard.chain(named).collect();
    for (file, problem) in &themes.problems {
        let title = format!("{file} has a mistake");
        let item = Item::new(format!("theme-problem:{file}"), title, OPEN_FOLDER);
        rows.push(
            item.subtitle(problem.clone())
                .glyph(Glyph::Text("!".into())),
        );
    }
    rows.push(
        Item::new("theme-folder", "Open Themes Folder", OPEN_FOLDER)
            .subtitle("Make your own, or put one there that you were sent")
            .glyph(Glyph::Text("◑".into())),
    );
    Some(rows)
}

const OPEN_FOLDER: Action = Action::Run(Command::OpenThemesFolder);

/// The mark of Lamhix in the theme's colours, half dark and half light if it has both.
fn picture(theme: &Theme) -> String {
    let left = theme.dark.or(theme.light);
    let right = theme.light.or(theme.dark);
    let half = |colours: Option<Colours>, x: u32| {
        let Some(c) = colours else {
            return String::new();
        };
        format!(
            r##"<g clip-path="url(#h{x})"><rect width="32" height="32" rx="7" fill="#{:06x}"/><circle cx="8" cy="16" r="2.6" fill="#{:06x}"/><circle cx="13" cy="16" r="4" fill="#{:06x}"/><circle cx="21" cy="16" r="6" fill="#{:06x}"/></g>"##,
            c.background, c.faint, c.text, c.accent
        )
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><defs><clipPath id="h0"><rect width="16" height="32"/></clipPath><clipPath id="h16"><rect x="16" width="16" height="32"/></clipPath></defs>{}{}</svg>"##,
        half(left, 0),
        half(right, 16)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_themes_can_be_read() {
        let themes = Themes::load(None);
        assert_eq!(
            (themes.list.len(), themes.problems.len()),
            (BUILT_IN.len(), 0)
        );
        let mut weak = Vec::new();
        for theme in &themes.list {
            for (side, c) in [("dark", theme.dark), ("light", theme.light)] {
                let Some(c) = c else { continue };
                assert_eq!(side == "dark", c.background < 0x808080, "{}", theme.name);
                for (what, colour, least) in [
                    ("text", c.text, 4.5),
                    ("muted", c.muted, 4.),
                    ("accent", c.accent, 3.),
                    ("faint", c.faint, 2.8),
                    ("warning", c.warning.unwrap(), 3.),
                ] {
                    let has = contrast(colour, c.background);
                    if has < least {
                        weak.push(format!("{} {side} {what}: {has:.1}", theme.name));
                    }
                }
            }
        }
        assert!(weak.is_empty(), "{weak:#?}");
    }

    #[test]
    fn three_colours_are_enough() {
        let theme = read("sea", "[dark]\nbackground = \"#000000\"\ntext = \"#ffffff\"\naccent = \"#0af\"\nopacity = 0.5\n", true).unwrap();
        assert_eq!((theme.name.as_str(), theme.light), ("sea", None));
        let (c, dark) = theme.colours(false);
        assert!(dark, "it has only a dark side");
        assert_eq!((c.accent, c.opacity), (0x00aaff, Some(128)));
        assert!(c.muted > c.faint && c.faint > c.raised && c.raised > c.background);
        assert_eq!(mix(0x000000, 0xffffff, 0.5), 0x808080);
    }

    #[test]
    fn a_mistake_is_named() {
        let problem = |text| read("x", text, true).unwrap_err();
        assert!(problem("name = \"X\"").contains("[dark]"));
        let red = "[dark]\nbackground = \"#000000\"\ntext = \"red\"\naccent = \"#fff\"\n";
        assert!(
            problem(red).starts_with("line 3: \"red\" is no colour"),
            "{}",
            problem(red)
        );
        let typo =
            "[dark]\nbackground = \"#000\"\ntext = \"#fff\"\naccent = \"#fff\"\nmutd = \"#999\"\n";
        assert!(problem(typo).contains("mutd"));
    }

    #[test]
    fn the_folder_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let put = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
        put("my-theme.toml", EXAMPLE);
        put("nord.toml", &BUILT_IN[4].1.replace("Nord", "My Nord"));
        put("broken.toml", "name = ");
        put("notes.txt", "no theme");
        put(
            "one.json",
            r##"{"name": "One", "themes": [{"name": "One Dark", "appearance": "dark", "style":
            {"elevated_surface.background": "#2f343eff", "text": "#dce0e5ff", "text.muted": null,
             "text.accent": "#74ade8ff", "border": "#464b57ff", "players": []}}]}"##,
        );
        let themes = Themes::load(Some(dir.path()));
        assert_eq!(themes.list.len(), BUILT_IN.len() + 2);
        assert_eq!(themes.find("Nord").unwrap().name, "My Nord");
        let example = themes.find("my-theme").unwrap();
        assert!(example.dark.is_some() && example.light.is_some());
        let zed = themes.find("one-dark").unwrap();
        assert_eq!(zed.dark.unwrap().background, 0x2f343e);
        assert_eq!(themes.problems.len(), 1);
        assert_eq!(themes.problems[0].0, "broken.toml");
    }

    #[test]
    fn choosing_one() {
        let mut themes = Themes::load(None);
        let titles = |query: &str, themes: &Themes| -> Option<Vec<String>> {
            let rows = search(query, themes, "nord")?;
            Some(rows.into_iter().map(|row| row.title).collect())
        };
        assert_eq!(
            titles("theme", &themes),
            None,
            "no space yet: the normal search"
        );
        let all = titles("Theme ", &themes).unwrap();
        assert_eq!(all[..4], ["System", "Dark", "Light", "Catppuccin"]);
        assert_eq!(all.last().unwrap(), "Open Themes Folder");
        assert_eq!(titles("theme rose", &themes).unwrap()[0], "Rosé Pine");
        let nord = &search("theme nord", &themes, "nord").unwrap()[0];
        assert!(nord.subtitle.as_deref().unwrap().starts_with("In use"));
        assert_eq!(nord.action, Action::SetTheme("nord".into()));
        themes.problems.push(("a.toml".into(), "line 1: no".into()));
        assert!(titles("theme zzz", &themes).unwrap()[0].contains("a.toml"));
    }
}
