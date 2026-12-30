use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DOCS: &str = "https://lamhix.com/docs/";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    #[serde(default)]
    pub tour: bool,
    #[serde(default)]
    pub version: Option<String>,
    #[serde(default)]
    pub ready_keys: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intro {
    Tour,
    WhatsNew,
    Nothing,
}

pub fn path() -> Option<PathBuf> {
    crate::data_dir().map(|dir| dir.join("welcome.json"))
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub lead: Option<String>,
    pub text: String,
}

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
        assert_eq!(decide(Some(&record), true, "0.2.0", false).0, Intro::Tour);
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
        assert_eq!(
            decide(Some(&before), true, "0.2.1", false).0,
            Intro::WhatsNew
        );
        let (intro, record) = decide(Some(&seen(false, Some("0.2.0"))), true, "0.2.1", true);
        assert_eq!(intro, Intro::WhatsNew);
        assert!(record.tour);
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
        assert!(notes("## Fixes\n- A crash.\n\n**Full Changelog**: x").is_empty());
        assert!(notes("**Full Changelog**: https://example.com").is_empty());
    }
}
