//! Clipboard history: what you copied, newest first, searchable. Text only.
//!
//! The app watches the clipboard and calls [`History::push`]; this module stores and
//! searches. Saved to `<data dir>/lamhix/clipboard.json`.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Typing this first shows clipboard history.
pub const PREFIX: &str = "clip ";
/// The same in Arabic, as typed with either spelling of the last letter.
const PREFIXES_AR: [&str; 2] = ["حافظة ", "حافظه "];
pub const MAX_CLIPS: usize = 200;
/// Longer copies (a whole file, a log) are skipped.
const MAX_CHARS: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub text: String,
    /// Seconds since the Unix epoch.
    pub at: u64,
}

#[derive(Debug, Default)]
pub struct History {
    clips: Vec<Clip>,
    path: Option<PathBuf>,
}

impl History {
    pub fn default_path() -> Option<PathBuf> {
        dirs::data_dir().map(|d| d.join("lamhix").join("clipboard.json"))
    }

    /// Load from `path`; a missing or unreadable file starts empty.
    pub fn load(path: Option<PathBuf>) -> Self {
        let clips = path
            .as_deref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { clips, path }
    }

    pub fn clips(&self) -> &[Clip] {
        &self.clips
    }

    /// Record a copy. Returns whether the history changed. A repeat moves to the top.
    pub fn push(&mut self, text: &str, now: u64) -> bool {
        if text.trim().is_empty() || text.chars().count() > MAX_CHARS {
            return false;
        }
        if self.clips.first().is_some_and(|clip| clip.text == text) {
            return false;
        }
        self.clips.retain(|clip| clip.text != text);
        self.clips.insert(
            0,
            Clip {
                text: text.to_string(),
                at: now,
            },
        );
        self.clips.truncate(MAX_CLIPS);
        true
    }

    pub fn clear(&mut self) {
        self.clips.clear();
    }

    /// Remove one clip; returns whether it was there.
    pub fn remove(&mut self, text: &str) -> bool {
        let before = self.clips.len();
        self.clips.retain(|clip| clip.text != text);
        self.clips.len() != before
    }

    /// What [`save_to`] writes, so the write can happen off the UI thread.
    pub fn snapshot(&self) -> (Option<PathBuf>, Vec<Clip>) {
        (self.path.clone(), self.clips.clone())
    }
}

pub fn save_to(path: &Path, clips: &[Clip]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(clips)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

/// Clipboard rows for a query that starts with [`PREFIX`]; `None` for other queries.
pub fn search(searcher: &mut Searcher, query: &str, clips: &[Clip], now: u64) -> Option<Vec<Item>> {
    let start = query.trim_start();
    let rest = std::iter::once(PREFIX)
        .chain(PREFIXES_AR)
        .find_map(|prefix| start.strip_prefix(prefix))?
        .trim();
    let frecency = crate::frecency::Frecency::default();
    let mut scored: Vec<(&Clip, f32)> = clips
        .iter()
        .filter_map(|clip| {
            let head: String = clip.text.chars().take(500).collect();
            let score = searcher.score(rest, [head.as_str()], "", &frecency, now)?;
            Some((clip, score))
        })
        .collect();
    if !rest.is_empty() {
        scored.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    Some(
        scored
            .into_iter()
            .map(|(clip, _)| item(clip, now))
            .collect(),
    )
}

fn item(clip: &Clip, now: u64) -> Item {
    let first_line = clip.text.trim().lines().next().unwrap_or_default().trim();
    let mut title: String = first_line.chars().take(120).collect();
    if title.len() < clip.text.trim().len() {
        title.push('…');
    }
    let chars = clip.text.chars().count();
    let lines = clip.text.lines().count();
    let size = if lines > 1 {
        format!("{lines} lines")
    } else {
        format!("{chars} characters")
    };
    Item::new("clip", title, Action::Paste(clip.text.clone()))
        .subtitle(format!("{} · {size}", ago(now.saturating_sub(clip.at))))
        .kind("Clipboard")
        .glyph(Glyph::Text("📋".into()))
        .highlighted()
}

fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => "just now".into(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str, history: &History) -> Option<Vec<String>> {
        search(&mut Searcher::default(), query, history.clips(), 1000)
            .map(|items| items.into_iter().map(|item| item.title).collect())
    }

    #[test]
    fn newest_first_without_duplicates() {
        let mut history = History::default();
        assert!(history.push("one", 1));
        assert!(history.push("two", 2));
        assert!(!history.push("two", 3), "same as the latest");
        assert!(history.push("one", 4), "moves to the top");
        assert!(!history.push("   ", 5));
        assert_eq!(titles("clip ", &history).unwrap(), vec!["one", "two"]);
    }

    #[test]
    fn keeps_at_most_max_clips() {
        let mut history = History::default();
        for i in 0..MAX_CLIPS + 10 {
            history.push(&i.to_string(), i as u64);
        }
        assert_eq!(history.clips().len(), MAX_CLIPS);
        assert_eq!(history.clips()[0].text, (MAX_CLIPS + 9).to_string());
    }

    #[test]
    fn searches_and_shortens_long_clips() {
        let mut history = History::default();
        history.push("cargo build --release", 1);
        history.push("first line\nsecond line", 2);
        assert_eq!(
            titles("clip cargo", &history).unwrap(),
            vec!["cargo build --release"]
        );
        assert_eq!(titles("clip ", &history).unwrap()[0], "first line…");
        assert_eq!(titles("حافظة cargo", &history).unwrap().len(), 1);
        assert!(titles("cargo", &history).is_none());
    }

    #[test]
    fn saves_and_loads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("clipboard.json");
        let mut history = History::load(Some(path.clone()));
        history.push("hello", 1);
        let (path_out, clips) = history.snapshot();
        save_to(&path_out.unwrap(), &clips).unwrap();
        assert_eq!(History::load(Some(path)).clips(), clips.as_slice());
    }
}
