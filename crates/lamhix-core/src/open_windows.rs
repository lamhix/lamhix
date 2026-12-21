//! Switching between open windows: `w ` then part of a title or app name.
//! The app lists the windows (it owns the platform code); this module searches them.

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first lists open windows.
pub const PREFIX: &str = "w ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenWindow {
    /// Platform handle, passed back to focus it.
    pub id: u64,
    pub title: String,
    /// The program that owns it ("Code", "firefox").
    pub app: String,
}

/// Whether `query` is asking for windows (so the app should list them).
pub fn is_mode(query: &str) -> bool {
    query.trim_start().starts_with(PREFIX)
}

/// The front-most window of the app called `name`, if one is open: by its program's name
/// ("firefox" for Firefox) or a title that ends with the app's ("Inbox - Google Chrome").
pub fn of_app<'a>(name: &str, windows: &'a [OpenWindow]) -> Option<&'a OpenWindow> {
    let plain = |text: &str| text.to_lowercase().replace(' ', "");
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    windows.iter().find(|window| {
        plain(&window.app) == plain(name)
            || window
                .title
                .trim()
                .strip_suffix(name)
                .is_some_and(|rest| rest.is_empty() || rest.trim_end().ends_with(['-', '–', '—']))
    })
}

/// Window rows for a query that starts with [`PREFIX`]; `None` for other queries.
/// `windows` come front-most first, which is kept when nothing is typed.
pub fn search(searcher: &mut Searcher, query: &str, windows: &[OpenWindow]) -> Option<Vec<Item>> {
    let rest = query.trim_start().strip_prefix(PREFIX)?.trim();
    let frecency = crate::frecency::Frecency::default();
    let mut scored: Vec<(&OpenWindow, f32)> = windows
        .iter()
        .filter_map(|window| {
            let texts = [window.title.as_str(), window.app.as_str()];
            Some((window, searcher.score(rest, texts, "", &frecency, 0)?))
        })
        .collect();
    if !rest.is_empty() {
        scored.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    Some(
        scored
            .into_iter()
            .map(|(window, _)| {
                let initial = window
                    .app
                    .chars()
                    .next()
                    .map(|c| c.to_uppercase().to_string())
                    .unwrap_or_default();
                Item::new(
                    format!("window:{}", window.id),
                    &window.title,
                    Action::Focus(window.id),
                )
                .subtitle(&window.app)
                .kind("Window")
                .glyph(Glyph::Text(initial))
                .highlighted()
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(id: u64, title: &str, app: &str) -> OpenWindow {
        OpenWindow {
            id,
            title: title.into(),
            app: app.into(),
        }
    }

    #[test]
    fn finds_windows_by_title_or_app() {
        let windows = [
            window(1, "lamhix – launcher.rs", "Code"),
            window(2, "Inbox – Mozilla Firefox", "firefox"),
        ];
        let titles = |q: &str| -> Vec<String> {
            search(&mut Searcher::default(), q, &windows)
                .unwrap()
                .into_iter()
                .map(|i| i.title)
                .collect()
        };
        assert_eq!(titles("w ").len(), 2);
        assert_eq!(titles("w inbox"), vec!["Inbox – Mozilla Firefox"]);
        assert_eq!(titles("w code"), vec!["lamhix – launcher.rs"]);
        assert!(search(&mut Searcher::default(), "code", &windows).is_none());
    }

    #[test]
    fn finds_an_apps_own_window() {
        let windows = [
            window(1, "Steam reviews - Google Chrome", "chrome"),
            window(2, "Inbox — Mozilla Firefox", "firefox"),
            window(3, "Settings", "App"),
            window(4, "main.rs - Visual Studio Code", "Code"),
        ];
        let id = |name: &str| of_app(name, &windows).map(|window| window.id);
        assert_eq!(id("Google Chrome"), Some(1));
        assert_eq!(id("Firefox"), Some(2));
        assert_eq!(id("Settings"), Some(3));
        assert_eq!(id("Visual Studio Code"), Some(4));
        assert_eq!(id("Steam"), None);
        assert_eq!(id("Studio Code"), None);
    }
}
