//! Browser bookmarks: Chrome, Brave, Edge, Vivaldi and Chromium (every profile). The best
//! few show with other results; `b ` searches bookmarks only.
//! Firefox keeps bookmarks in SQLite and is not read yet.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

pub const PREFIX: &str = "b ";
/// How many bookmarks may join the normal results.
const IN_RESULTS: usize = 5;
/// Bookmarks rank a little below apps and commands that match as well.
const PENALTY: f32 = 20.;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bookmark {
    pub title: String,
    pub url: String,
    pub browser: &'static str,
}

/// (name, folder under the platform's base folder) for Chromium-family browsers.
fn browsers() -> (Option<PathBuf>, &'static [(&'static str, &'static str)]) {
    if cfg!(target_os = "windows") {
        (
            dirs::data_local_dir(),
            &[
                ("Chrome", "Google/Chrome/User Data"),
                ("Brave", "BraveSoftware/Brave-Browser/User Data"),
                ("Edge", "Microsoft/Edge/User Data"),
                ("Vivaldi", "Vivaldi/User Data"),
                ("Chromium", "Chromium/User Data"),
            ],
        )
    } else if cfg!(target_os = "macos") {
        (
            dirs::data_dir(),
            &[
                ("Chrome", "Google/Chrome"),
                ("Brave", "BraveSoftware/Brave-Browser"),
                ("Edge", "Microsoft Edge"),
                ("Vivaldi", "Vivaldi"),
                ("Chromium", "Chromium"),
            ],
        )
    } else {
        (
            dirs::config_dir(),
            &[
                ("Chrome", "google-chrome"),
                ("Brave", "BraveSoftware/Brave-Browser"),
                ("Edge", "microsoft-edge"),
                ("Vivaldi", "vivaldi"),
                ("Chromium", "chromium"),
            ],
        )
    }
}

/// Every bookmark of every installed Chromium-family browser and profile.
pub fn load_all() -> Vec<Bookmark> {
    let (Some(base), list) = browsers() else {
        return Vec::new();
    };
    let mut all = Vec::new();
    for (browser, folder) in list {
        let Ok(profiles) = std::fs::read_dir(base.join(folder)) else {
            continue;
        };
        for profile in profiles.flatten() {
            let file = profile.path().join("Bookmarks");
            if file.is_file() {
                all.extend(read_file(&file, browser));
            }
        }
    }
    // The same page bookmarked in two browsers shows once.
    let mut seen = std::collections::HashSet::new();
    all.retain(|b| seen.insert(b.url.clone()));
    all
}

fn read_file(path: &Path, browser: &'static str) -> Vec<Bookmark> {
    let Some(json) = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    if let Some(roots) = json.get("roots").and_then(Value::as_object) {
        for root in roots.values() {
            walk(root, browser, &mut out);
        }
    }
    out
}

fn walk(node: &Value, browser: &'static str, out: &mut Vec<Bookmark>) {
    match node.get("type").and_then(Value::as_str) {
        Some("url") => {
            let url = node.get("url").and_then(Value::as_str).unwrap_or_default();
            if url.starts_with("http") {
                let title = node.get("name").and_then(Value::as_str).unwrap_or(url);
                out.push(Bookmark {
                    title: title.to_string(),
                    url: url.to_string(),
                    browser,
                });
            }
        }
        _ => {
            for child in node
                .get("children")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                walk(child, browser, out);
            }
        }
    }
}

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    rest.split(['/', '?', '#']).next().unwrap_or(rest)
}

pub fn item(bookmark: &Bookmark) -> Item {
    Item::new(
        format!("bookmark:{}", bookmark.url),
        &bookmark.title,
        Action::Open(bookmark.url.clone()),
    )
    .subtitle(format!("{} · {}", host(&bookmark.url), bookmark.browser))
    .kind("Bookmark")
    .glyph(Glyph::Text("🔖".into()))
    .highlighted()
}

/// Score bookmarks by title or address.
fn scored(
    searcher: &mut Searcher,
    query: &str,
    bookmarks: &[Bookmark],
    frecency: &Frecency,
    now: u64,
) -> Vec<(usize, f32)> {
    let mut best: HashMap<usize, u32> = HashMap::new();
    let titles = bookmarks
        .iter()
        .enumerate()
        .map(|(i, b)| (i, b.title.as_str()));
    let hosts = bookmarks.iter().enumerate().map(|(i, b)| (i, host(&b.url)));
    for (i, score) in searcher
        .score_batch(query, titles)
        .into_iter()
        .chain(searcher.score_batch(query, hosts))
    {
        let entry = best.entry(i).or_default();
        *entry = (*entry).max(score);
    }
    let mut scored: Vec<(usize, f32)> = best
        .into_iter()
        .map(|(i, score)| {
            let id = format!("bookmark:{}", bookmarks[i].url);
            (i, score as f32 + frecency.score(&id, now) * 12.)
        })
        .collect();
    scored.sort_by(|(ia, a), (ib, b)| {
        b.total_cmp(a)
            .then(bookmarks[*ia].title.len().cmp(&bookmarks[*ib].title.len()))
    });
    scored
}

/// All matching bookmarks for a `b ` query; `None` for other queries.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    bookmarks: &[Bookmark],
    frecency: &Frecency,
    now: u64,
) -> Option<Vec<Item>> {
    let rest = query.trim_start().strip_prefix(PREFIX)?.trim();
    Some(
        scored(searcher, rest, bookmarks, frecency, now)
            .into_iter()
            .take(80)
            .map(|(i, _)| item(&bookmarks[i]))
            .collect(),
    )
}

/// The few best bookmarks for the normal results, with scores to merge by.
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    bookmarks: &[Bookmark],
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    if query.trim().chars().count() < 2 {
        return Vec::new();
    }
    // Fuzzy matches in long titles are noise among other results: every word must appear.
    let words: Vec<String> = query
        .split_whitespace()
        .map(|w| crate::layouts::normalize_arabic(&w.to_lowercase()))
        .collect();
    let has_words = |bookmark: &Bookmark| {
        let text = crate::layouts::normalize_arabic(&format!(
            "{} {}",
            bookmark.title.to_lowercase(),
            host(&bookmark.url)
        ));
        words.iter().all(|word| text.contains(word.as_str()))
    };
    scored(searcher, query, bookmarks, frecency, now)
        .into_iter()
        .filter(|(i, _)| has_words(&bookmarks[*i]))
        .take(IN_RESULTS)
        .map(|(i, score)| (item(&bookmarks[i]), score - PENALTY))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_chromium_bookmark_files() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Bookmarks");
        std::fs::write(
            &file,
            r#"{"roots":{"bookmark_bar":{"type":"folder","children":[
                {"type":"url","name":"Zed","url":"https://zed.dev/"},
                {"type":"folder","name":"Rust","children":[
                    {"type":"url","name":"docs.rs","url":"https://docs.rs/"},
                    {"type":"url","name":"script","url":"javascript:alert(1)"}
                ]}
            ]},"other":{"type":"folder","children":[]}}}"#,
        )
        .unwrap();
        let found = read_file(&file, "Brave");
        let titles: Vec<&str> = found.iter().map(|b| b.title.as_str()).collect();
        assert_eq!(titles, vec!["Zed", "docs.rs"]);
    }

    #[test]
    fn matches_title_or_host() {
        let bookmarks = vec![
            Bookmark {
                title: "Pull requests".into(),
                url: "https://github.com/pulls".into(),
                browser: "Chrome",
            },
            Bookmark {
                title: "Zed".into(),
                url: "https://zed.dev/".into(),
                browser: "Brave",
            },
        ];
        let frecency = Frecency::default();
        let titles = |q: &str| -> Vec<String> {
            search(&mut Searcher::default(), q, &bookmarks, &frecency, 0)
                .unwrap()
                .into_iter()
                .map(|i| i.title)
                .collect()
        };
        assert_eq!(titles("b github"), vec!["Pull requests"]);
        assert_eq!(titles("b zed"), vec!["Zed"]);
        assert_eq!(host("https://www.github.com/pulls?x"), "github.com");
        assert!(matching(&mut Searcher::default(), "z", &bookmarks, &frecency, 0).is_empty());
        let normal = |q: &str| matching(&mut Searcher::default(), q, &bookmarks, &frecency, 0);
        assert_eq!(normal("pull req").len(), 1);
        assert!(
            normal("prq").is_empty(),
            "scattered letters only match in b mode"
        );
        assert_eq!(titles("b prq"), vec!["Pull requests"]);
    }
}
