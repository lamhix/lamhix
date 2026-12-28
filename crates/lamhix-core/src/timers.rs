//! Timers: `timer 25m`, `timer 1h30m tea`, `مؤقت 10 دقائق`. `timer` alone lists the
//! running ones; Enter on one cancels it. The app runs them and notifies when done.

use crate::items::{Action, Glyph, Item};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timer {
    pub id: u64,
    pub label: String,
    /// Seconds since the Unix epoch.
    pub ends_at: u64,
    pub seconds: u64,
}

/// The word that starts a timer, in English (other languages: `lang.rs`).
const WORDS: &[&str] = &["timer", "timers"];

/// "25m", "1h30m", "90s", "25 min", "1.5h", "10 دقائق" → seconds, plus whatever text
/// follows (the label). A number without a unit is minutes.
pub(crate) fn parse_duration(text: &str) -> Option<(u64, String)> {
    let text = crate::calc::normalize(text);
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut seconds = 0.0;
    let mut i = 0;
    while let Some(parts) = words.get(i).and_then(|word| number_parts(word)) {
        let mut consumed = 1;
        for (number, unit) in parts? {
            let unit = match unit {
                Some(unit) => unit_seconds(&unit)?,
                // "25 min": the unit is the next word; "10": minutes.
                None => match words.get(i + 1).and_then(|w| unit_seconds(w)) {
                    Some(unit) => {
                        consumed = 2;
                        unit
                    }
                    None => 60.,
                },
            };
            seconds += number * unit;
        }
        i += consumed;
    }
    if i == 0 || seconds < 1. {
        return None;
    }
    Some((seconds.round() as u64, words[i..].join(" ")))
}

/// A number and its unit, if one was written right after it.
type Part = (f64, Option<String>);

/// "1h30m" → [(1, h), (30, m)]; "25" → [(25, none)]. `None` if the word doesn't start
/// with a number (it is the label); `Some(None)` if it starts with one but is malformed.
fn number_parts(word: &str) -> Option<Option<Vec<Part>>> {
    if !word.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut parts = Vec::new();
    let mut rest = word;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let Ok(number) = rest[..digits].parse::<f64>() else {
            return Some(None);
        };
        rest = &rest[digits..];
        let letters = rest
            .find(|c: char| c.is_ascii_digit())
            .unwrap_or(rest.len());
        let unit = (letters > 0).then(|| rest[..letters].to_string());
        rest = &rest[letters..];
        parts.push((number, unit));
    }
    Some(Some(parts))
}

pub(crate) fn unit_seconds(unit: &str) -> Option<f64> {
    use crate::lang::is_word;
    let words = &crate::lang::get().words;
    if is_word(
        unit,
        &["s", "sec", "secs", "second", "seconds"],
        &words.seconds,
    ) {
        Some(1.)
    } else if is_word(
        unit,
        &["m", "min", "mins", "minute", "minutes"],
        &words.minutes,
    ) {
        Some(60.)
    } else if is_word(unit, &["h", "hr", "hrs", "hour", "hours"], &words.hours) {
        Some(3600.)
    } else {
        None
    }
}

pub fn format_seconds(total: u64) -> String {
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Timer rows for `query`: start one, or list and cancel running ones.
pub fn answers(query: &str, running: &[Timer], now: u64) -> Vec<Item> {
    let query = query.trim();
    let Some((word, rest)) = query
        .split_once(char::is_whitespace)
        .map_or(Some((query, "")), Some)
    else {
        return Vec::new();
    };
    if !crate::lang::is_word(word, WORDS, &crate::lang::get().words.timer) {
        return Vec::new();
    }
    let clock = Glyph::Text("⏱".into());
    if let Some((seconds, label)) = parse_duration(rest) {
        let name = if label.is_empty() {
            "Timer".to_string()
        } else {
            label.clone()
        };
        return vec![
            Item::new(
                "timer:start",
                format!("Start a {} timer", format_seconds(seconds)),
                Action::StartTimer(seconds, label),
            )
            .subtitle(format!("{name} · you'll get a notification"))
            .kind("Timer")
            .glyph(clock),
        ];
    }
    if !rest.trim().is_empty() {
        return Vec::new();
    }
    let mut items: Vec<Item> = running
        .iter()
        .map(|timer| {
            let left = timer.ends_at.saturating_sub(now);
            Item::new(
                format!("timer:{}", timer.id),
                format!("{} left", format_seconds(left)),
                Action::CancelTimer(timer.id),
            )
            .subtitle(format!(
                "{} · {} timer · Enter cancels",
                if timer.label.is_empty() {
                    "Timer"
                } else {
                    &timer.label
                },
                format_seconds(timer.seconds)
            ))
            .kind("Timer")
            .glyph(clock.clone())
        })
        .collect();
    if items.is_empty() {
        items.push(
            Item::new(
                "timer:hint",
                "Type a duration: timer 25m, timer 1h30m tea",
                Action::SetQuery("timer 25m".into()),
            )
            .kind("Timer")
            .glyph(clock),
        );
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_durations() {
        assert_eq!(parse_duration("25m"), Some((1500, String::new())));
        assert_eq!(parse_duration("1h30m tea"), Some((5400, "tea".into())));
        assert_eq!(parse_duration("90s"), Some((90, String::new())));
        assert_eq!(parse_duration("25 min pasta"), Some((1500, "pasta".into())));
        assert_eq!(parse_duration("10"), Some((600, String::new())));
        assert_eq!(parse_duration("1.5h"), Some((5400, String::new())));
        assert_eq!(parse_duration("١٠ دقائق"), Some((600, String::new())));
        // A word for "to" in the label stays as written.
        assert_eq!(
            parse_duration("٥ دقيقة في المطبخ"),
            Some((300, "في المطبخ".into()))
        );
        assert_eq!(parse_duration("tea"), None);
        assert_eq!(parse_duration("5x"), None);
    }

    #[test]
    fn start_and_list() {
        let start = answers("timer 25m tea", &[], 0);
        assert_eq!(start[0].action, Action::StartTimer(1500, "tea".into()));
        assert_eq!(start[0].title, "Start a 25:00 timer");
        let running = [Timer {
            id: 7,
            label: "tea".into(),
            ends_at: 1000,
            seconds: 1500,
        }];
        let list = answers("timer", &running, 100);
        assert_eq!(list[0].title, "15:00 left");
        assert_eq!(list[0].action, Action::CancelTimer(7));
        assert_eq!(answers("مؤقت ١٠ دقائق", &[], 0).len(), 1);
        assert!(answers("steam", &running, 0).is_empty());
        assert!(answers("timer tea", &running, 0).is_empty());
    }
}
