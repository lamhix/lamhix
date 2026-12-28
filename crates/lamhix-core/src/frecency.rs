//! Frecency: rank what you use often and recently higher. Stored as a small JSON file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Usage {
    pub count: u32,
    /// Seconds since the Unix epoch.
    pub last_used: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Frecency {
    entries: HashMap<String, Usage>,
    /// Ids the user pinned to the top, in pin order.
    #[serde(default)]
    pinned: Vec<String>,
}

impl Frecency {
    /// `<data dir>/lamhix/frecency.json`, e.g. `%APPDATA%\lamhix\frecency.json` on Windows.
    pub fn default_path() -> Option<PathBuf> {
        crate::data_dir().map(|d| d.join("frecency.json"))
    }

    /// Load from `path`. A missing or corrupt file gives an empty store rather than an error,
    /// so a bad file can never stop the launcher from opening.
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|err| {
                log::warn!(
                    "ignoring unreadable frecency file {}: {err}",
                    path.display()
                );
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating {}", parent.display()))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec(self)?)?;
        std::fs::rename(&tmp, path).with_context(|| format!("writing {}", path.display()))?;
        Ok(())
    }

    pub fn record(&mut self, id: &str, now: u64) {
        let usage = self.entries.entry(id.to_string()).or_default();
        usage.count = usage.count.saturating_add(1);
        usage.last_used = now;
    }

    pub fn is_pinned(&self, id: &str) -> bool {
        self.pinned.iter().any(|p| p == id)
    }

    pub fn pinned(&self) -> &[String] {
        &self.pinned
    }

    /// Pin or unpin; returns whether it is now pinned.
    pub fn toggle_pin(&mut self, id: &str) -> bool {
        if self.is_pinned(id) {
            self.pinned.retain(|p| p != id);
            false
        } else {
            self.pinned.push(id.to_string());
            true
        }
    }

    /// Have exactly these pinned, in this order.
    pub fn set_pinned(&mut self, ids: Vec<String>) {
        self.pinned = ids;
    }

    /// Forget how often `id` was used (its pin stays).
    pub fn forget(&mut self, id: &str) {
        self.entries.remove(id);
    }

    /// Take back [`forget`](Self::forget), unless it was used again since.
    pub fn remember(&mut self, id: &str, usage: Usage) {
        self.entries.entry(id.to_string()).or_insert(usage);
    }

    pub fn usage(&self, id: &str) -> Option<Usage> {
        self.entries.get(id).copied()
    }

    /// A score that grows with use and fades with time since last use.
    pub fn score(&self, id: &str, now: u64) -> f32 {
        let Some(usage) = self.entries.get(id) else {
            return 0.0;
        };
        let age = now.saturating_sub(usage.last_used);
        let recency = match age {
            a if a < 4 * DAY => 1.0,
            a if a < 14 * DAY => 0.7,
            a if a < 31 * DAY => 0.5,
            _ => 0.3,
        };
        usage.count as f32 * recency
    }
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_use_outranks_old_use() {
        let mut f = Frecency::default();
        let now = 100 * DAY;
        for _ in 0..3 {
            f.record("old", now - 60 * DAY);
        }
        for _ in 0..2 {
            f.record("new", now);
        }
        assert!(f.score("new", now) > f.score("old", now));
        assert_eq!(f.score("never", now), 0.0);
    }

    #[test]
    fn round_trips_through_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("frecency.json");
        let mut f = Frecency::default();
        f.record("zed", 42);
        f.save(&path).unwrap();
        let loaded = Frecency::load(&path);
        assert_eq!(
            loaded.usage("zed"),
            Some(Usage {
                count: 1,
                last_used: 42
            })
        );
    }

    #[test]
    fn pins_toggle_and_survive_old_files() {
        let mut f = Frecency::default();
        assert!(f.toggle_pin("zed"));
        assert!(f.is_pinned("zed"));
        assert!(!f.toggle_pin("zed"));
        // Files written before pins existed still load.
        let old: Frecency = serde_json::from_str(r#"{"entries":{}}"#).unwrap();
        assert!(!old.is_pinned("zed"));
    }

    #[test]
    fn corrupt_file_loads_empty() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("frecency.json");
        std::fs::write(&path, "not json").unwrap();
        assert!(Frecency::load(&path).usage("x").is_none());
    }
}
