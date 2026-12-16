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
}
