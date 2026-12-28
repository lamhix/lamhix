//! What Lamhix shows the first time it opens: a short tour on a new install, and after an
//! update only what changed in that version. Remembered in `<data dir>/welcome.json`.
//!
//! No UI or network here: the app shows the tour and fetches the release notes.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Every feature with what it does and a short film of it.
pub const DOCS: &str = "https://lamhix.com/docs/";

/// What the user has been shown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    /// Finished or skipped the tour, or left it to use Lamhix.
    #[serde(default)]
    pub tour: bool,
    /// The version whose news the user has seen (or that was installed with the tour).
    #[serde(default)]
    pub version: Option<String>,
    /// Got the hotkeys Lamhix comes with. Only once: who takes one away stays without it.
    #[serde(default)]
    pub ready_keys: bool,
}

/// What to show at startup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intro {
    /// A new install: the tour.
    Tour,
    /// A new version: what changed in it.
    WhatsNew,
    Nothing,
}

/// `<data dir>/welcome.json`.
pub fn path() -> Option<PathBuf> {
    crate::data_dir().map(|dir| dir.join("welcome.json"))
}

/// The saved record; `None` when there is none (or it can't be read).
pub fn load(path: &Path) -> Option<Seen> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn save(path: &Path, seen: &Seen) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::to_string_pretty(seen)?)
}

/// What to show when Lamhix `version` starts, and the record to keep from now on.
///
/// - `seen`: the saved record, if any.
/// - `data_existed`: Lamhix's data folder was there before this start. Without a record,
///   that means someone who used Lamhix before the tour existed: they don't need it.
/// - `updated`: started again by an update (`--updated`), which never brings the tour.
pub fn decide(
    seen: Option<&Seen>,
    data_existed: bool,
    version: &str,
    updated: bool,
) -> (Intro, Seen) {
    match seen {
        Some(seen) if !seen.tour && !updated => (Intro::Tour, seen.clone()),
        Some(seen) => {
            let newer = match seen.version.as_deref() {
                Some(old) => crate::update::is_newer(version, old),
                None => true,
            };
            let intro = if newer {
                Intro::WhatsNew
            } else {
                Intro::Nothing
            };
            // A tour left half way is not brought back by an update.
            (
                intro,
                Seen {
                    tour: true,
                    ..seen.clone()
                },
            )
        }
        None if updated => (
            Intro::WhatsNew,
            Seen {
                tour: true,
                version: None,
                ready_keys: false,
            },
        ),
        None if data_existed => (
            Intro::Nothing,
            Seen {
                tour: true,
                version: Some(version.to_string()),
                ready_keys: false,
            },
        ),
        None => (
            Intro::Tour,
            Seen {
                tour: false,
                version: Some(version.to_string()),
                ready_keys: false,
            },
        ),
    }
}

/// One line of "What's new": an optional bold lead ("macOS: snippet keywords in any
/// app.") and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub lead: Option<String>,
    pub text: String,
}

/// The "What's new" part of release notes (Markdown, as on GitHub): the lines between a
/// `## What's new` heading and the next heading or the "Full Changelog" line. Empty when
/// the release has none, as for a release that only fixes things: then nothing is shown.
pub fn notes(body: &str) -> Vec<Note> {
    let mut notes = Vec::new();
    let mut inside = false;
    for line in body.lines() {
        let line = line.trim();
        if let Some(heading) = line.strip_prefix('#') {
            inside = heading
                .trim_start_matches('#')
                .trim()
                .eq_ignore_ascii_case("what's new");
            continue;
        }
        if !inside || line.is_empty() {
            continue;
        }
        if line.starts_with("**Full Changelog**") {
            break;
        }
        let line = line
            .strip_prefix("- ")
            .or_else(|| line.strip_prefix("* "))
            .unwrap_or(line);
        notes.push(note(line));
    }
    notes
}

fn note(line: &str) -> Note {
    let plain = |text: &str| text.replace('`', "").trim().to_string();
    if let Some(rest) = line.strip_prefix("**")
        && let Some((lead, text)) = rest.split_once("**")
    {
        return Note {
            lead: Some(plain(lead)),
            text: plain(text),
        };
    }
    Note {
        lead: None,
        text: plain(&line.replace("**", "")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(tour: bool, version: Option<&str>) -> Seen {
        Seen {
            tour,
            version: version.map(Into::into),
            ready_keys: false,
        }
    }

    #[test]
    fn a_new_install_gets_the_tour_once() {
        let (intro, record) = decide(None, false, "0.2.0", false);
        assert_eq!(intro, Intro::Tour);
        assert_eq!(record, seen(false, Some("0.2.0")));
        // Quit half way: the tour comes back.
        assert_eq!(decide(Some(&record), true, "0.2.0", false).0, Intro::Tour);
        // Finished: nothing more.
        let done = seen(true, Some("0.2.0"));
        assert_eq!(
            decide(Some(&done), true, "0.2.0", false),
            (Intro::Nothing, done)
        );
    }

    #[test]
    fn someone_who_used_lamhix_before_skips_the_tour() {
        let (intro, record) = decide(None, true, "0.2.0", false);
        assert_eq!(intro, Intro::Nothing);
        assert_eq!(record, seen(true, Some("0.2.0")));
        // Updated into the version that brought the tour: only what is new.
        let (intro, record) = decide(None, true, "0.2.0", true);
        assert_eq!(intro, Intro::WhatsNew);
        assert_eq!(record, seen(true, None));
    }

    #[test]
    fn an_update_shows_whats_new_never_the_tour() {
        let before = seen(true, Some("0.2.0"));
        assert_eq!(
            decide(Some(&before), true, "0.2.1", true),
            (Intro::WhatsNew, before.clone())
        );
        // Not yet seen (the launcher wasn't opened): still to show at the next start.
        assert_eq!(
            decide(Some(&before), true, "0.2.1", false).0,
            Intro::WhatsNew
        );
        // A tour left half way is not brought back by an update.
        let (intro, record) = decide(Some(&seen(false, Some("0.2.0"))), true, "0.2.1", true);
        assert_eq!(intro, Intro::WhatsNew);
        assert!(record.tour);
        // Going back to an older version shows nothing.
        assert_eq!(
            decide(Some(&before), true, "0.1.9", false).0,
            Intro::Nothing
        );
    }

    #[test]
    fn keeps_the_record_in_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("lamhix").join("welcome.json");
        assert_eq!(load(&file), None);
        save(&file, &seen(true, Some("0.2.0"))).unwrap();
        assert_eq!(load(&file), Some(seen(true, Some("0.2.0"))));
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(load(&file), None);
    }

    #[test]
    fn reads_whats_new_from_release_notes() {
        let body = "## What's new\r\n\r\n- **macOS: snippet keywords in any app.** Type `;sig` anywhere.\r\n- Faster file search.\r\n\r\nThe Mac build is not notarized yet.\r\n\r\n**Full Changelog**: https://example.com\r\n";
        assert_eq!(
            notes(body),
            vec![
                Note {
                    lead: Some("macOS: snippet keywords in any app.".into()),
                    text: "Type ;sig anywhere.".into(),
                },
                Note {
                    lead: None,
                    text: "Faster file search.".into(),
                },
                Note {
                    lead: None,
                    text: "The Mac build is not notarized yet.".into(),
                },
            ]
        );
        // Only fixes, no "What's new": nothing to show.
        assert!(notes("## Fixes\n- A crash.\n\n**Full Changelog**: x").is_empty());
        assert!(notes("**Full Changelog**: https://example.com").is_empty());
    }
}
