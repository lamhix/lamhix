//! Fuzzy matching (nucleo) blended with frecency.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::apps::AppEntry;
use crate::frecency::Frecency;

/// How many match points one unit of frecency is worth. Big enough that an app you use
/// daily wins a close race, small enough that a clearly better match still wins.
const FRECENCY_WEIGHT: f32 = 12.0;
const FRECENCY_CAP: f32 = 240.0;

pub struct Searcher {
    matcher: Matcher,
    buf: Vec<char>,
}

impl Default for Searcher {
    fn default() -> Self {
        Self {
            matcher: Matcher::new(Config::DEFAULT),
            buf: Vec::new(),
        }
    }
}

impl Searcher {
    /// Indices into `apps`, best first. An empty query lists everything by frecency, then name.
    pub fn rank(
        &mut self,
        query: &str,
        apps: &[AppEntry],
        frecency: &Frecency,
        now: u64,
    ) -> Vec<usize> {
        let bonus =
            |app: &AppEntry| (frecency.score(&app.id, now) * FRECENCY_WEIGHT).min(FRECENCY_CAP);
        let query = query.trim();

        let mut scored: Vec<(usize, f32)> = if query.is_empty() {
            apps.iter()
                .enumerate()
                .map(|(i, app)| (i, bonus(app)))
                .collect()
        } else {
            let pattern = Pattern::parse(query, CaseMatching::Ignore, Normalization::Smart);
            apps.iter()
                .enumerate()
                .filter_map(|(i, app)| {
                    let haystack = Utf32Str::new(&app.name, &mut self.buf);
                    pattern
                        .score(haystack, &mut self.matcher)
                        .map(|s| (i, s as f32 + bonus(app)))
                })
                .collect()
        };

        scored.sort_by(|(ia, sa), (ib, sb)| {
            sb.total_cmp(sa)
                .then_with(|| apps[*ia].name.len().cmp(&apps[*ib].name.len()))
        });
        scored.into_iter().map(|(i, _)| i).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Launch;
    use std::path::PathBuf;

    fn apps(names: &[&str]) -> Vec<AppEntry> {
        names
            .iter()
            .map(|n| AppEntry {
                id: n.to_string(),
                name: n.to_string(),
                launch: Launch::Open(PathBuf::from(n)),
                icon: None,
                packaged: false,
            })
            .collect()
    }

    fn names(list: &[AppEntry], idx: &[usize]) -> Vec<String> {
        idx.iter().map(|&i| list[i].name.clone()).collect()
    }

    #[test]
    fn fuzzy_matches_and_drops_misses() {
        let list = apps(&["Visual Studio Code", "Firefox", "Zed"]);
        let mut s = Searcher::default();
        let got = names(&list, &s.rank("vsc", &list, &Frecency::default(), 0));
        assert_eq!(got, vec!["Visual Studio Code"]);
    }

    #[test]
    fn prefix_beats_scattered_match() {
        let list = apps(&["Terminal", "Steam Mail Client"]);
        let mut s = Searcher::default();
        let got = names(&list, &s.rank("term", &list, &Frecency::default(), 0));
        assert_eq!(got.first().map(String::as_str), Some("Terminal"));
    }

    #[test]
    fn frecency_breaks_ties_and_orders_empty_query() {
        let list = apps(&["Zed Preview", "Zed Nightly"]);
        let mut f = Frecency::default();
        for _ in 0..5 {
            f.record("Zed Nightly", 1000);
        }
        let mut s = Searcher::default();
        assert_eq!(
            names(&list, &s.rank("zed", &list, &f, 1000))[0],
            "Zed Nightly"
        );
        assert_eq!(names(&list, &s.rank("", &list, &f, 1000))[0], "Zed Nightly");
    }

    #[test]
    fn matching_is_case_insensitive() {
        let list = apps(&["Firefox"]);
        let mut s = Searcher::default();
        assert_eq!(s.rank("FIRE", &list, &Frecency::default(), 0).len(), 1);
    }
}
