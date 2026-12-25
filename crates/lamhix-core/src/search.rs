//! Fuzzy matching (nucleo) blended with frecency.

use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::apps::AppEntry;
use crate::frecency::Frecency;

/// How many match points one unit of frecency is worth. Big enough that an app you use
/// daily wins a close race, small enough that a clearly better match still wins.
const FRECENCY_WEIGHT: f32 = 12.0;
const FRECENCY_CAP: f32 = 240.0;
/// Pinned results: always on top of the list you see on opening, and a strong lift when
/// they match a search.
const PIN_BROWSING: f32 = 100_000.0;
const PIN_SEARCHING: f32 = 120.0;
/// Bonus for typing the whole name of an app, or a command's whole title or keyword.
const EXACT: u32 = 40;

/// The query in the ways that count as typing a whole name.
fn whole(query: &str) -> [String; 2] {
    [
        query.to_lowercase(),
        crate::layouts::normalize_arabic(query).to_lowercase(),
    ]
}

fn bonus(frecency: &Frecency, id: &str, now: u64, browsing: bool) -> f32 {
    let pin = match (frecency.is_pinned(id), browsing) {
        (false, _) => 0.,
        (true, true) => PIN_BROWSING,
        (true, false) => PIN_SEARCHING,
    };
    (frecency.score(id, now) * FRECENCY_WEIGHT).min(FRECENCY_CAP) + pin
}

fn patterns(query: &str) -> Vec<Pattern> {
    let normalized = crate::layouts::normalize_arabic(query);
    let normalized = (normalized != query).then_some(normalized);
    std::iter::once(query.to_string())
        .chain(normalized)
        .chain(crate::layouts::query_variants(query))
        .map(|q| Pattern::parse(&q, CaseMatching::Ignore, Normalization::Smart))
        .collect()
}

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
        self.rank_scored(query, apps, frecency, now)
            .into_iter()
            .map(|(i, _)| i)
            .collect()
    }

    /// [`Self::rank`] with each app's score (match quality plus frecency bonus), so other
    /// kinds of results can be merged in by [`Self::score`].
    pub fn rank_scored(
        &mut self,
        query: &str,
        apps: &[AppEntry],
        frecency: &Frecency,
        now: u64,
    ) -> Vec<(usize, f32)> {
        let query = query.trim();
        let bonus = |app: &AppEntry| bonus(frecency, &app.id, now, query.is_empty());

        let mut scored: Vec<(usize, f32)> = if query.is_empty() {
            apps.iter()
                .enumerate()
                .map(|(i, app)| (i, bonus(app)))
                .collect()
        } else {
            // What was typed, plus what it means in another keyboard layout or in Arabic.
            let patterns = patterns(query);
            let whole = whole(query);
            apps.iter()
                .enumerate()
                .filter_map(|(i, app)| {
                    let haystack = Utf32Str::new(&app.name, &mut self.buf);
                    patterns
                        .iter()
                        .filter_map(|p| p.score(haystack, &mut self.matcher))
                        .max()
                        .map(|s| {
                            // One more: "Files" is the app, not the command that also has
                            // that keyword.
                            let named = whole.contains(&app.name.to_lowercase());
                            let s = s + (EXACT + 1) * u32::from(named);
                            (i, s as f32 + bonus(app))
                        })
                })
                .collect()
        };

        // Equal scores: when searching, the shorter name is the tighter match; when
        // browsing (empty query), alphabetical is easier to scan.
        let browsing = query.is_empty();
        scored.sort_by(|(ia, sa), (ib, sb)| {
            sb.total_cmp(sa).then_with(|| {
                let (a, b) = (&apps[*ia].name, &apps[*ib].name);
                if browsing {
                    a.to_lowercase().cmp(&b.to_lowercase())
                } else {
                    a.len().cmp(&b.len())
                }
            })
        });
        scored
    }

    /// Match one query against many texts (building its patterns once): indices and scores
    /// of the texts that match, unsorted. No frecency.
    pub fn score_batch<'a>(
        &mut self,
        query: &str,
        texts: impl IntoIterator<Item = (usize, &'a str)>,
    ) -> Vec<(usize, u32)> {
        let patterns = patterns(query.trim());
        texts
            .into_iter()
            .filter_map(|(i, text)| {
                let haystack = Utf32Str::new(text, &mut self.buf);
                patterns
                    .iter()
                    .filter_map(|p| p.score(haystack, &mut self.matcher))
                    .max()
                    .map(|score| (i, score))
            })
            .collect()
    }

    /// How well `query` matches any of `texts` (best one), plus the frecency bonus of `id`;
    /// `None` if none match. Comparable with [`Self::rank_scored`] scores.
    pub fn score<'a>(
        &mut self,
        query: &str,
        texts: impl IntoIterator<Item = &'a str>,
        id: &str,
        frecency: &Frecency,
        now: u64,
    ) -> Option<f32> {
        let query = query.trim();
        let bonus = bonus(frecency, id, now, query.is_empty());
        if query.is_empty() {
            return Some(bonus);
        }
        let patterns = patterns(query);
        let exact = whole(query);
        let mut best = None;
        for text in texts {
            let haystack = Utf32Str::new(text, &mut self.buf);
            let score = patterns
                .iter()
                .filter_map(|p| p.score(haystack, &mut self.matcher))
                .max()
                // A name or keyword typed in full beats one that only contains it.
                .map(|s| s + EXACT * u32::from(exact.contains(&text.to_lowercase())));
            best = best.max(score);
        }
        best.map(|s| s as f32 + bonus)
    }

    /// Char positions in `name` that `query` matched, sorted, for highlighting.
    /// Empty for an empty query or no match.
    pub fn match_indices(&mut self, query: &str, name: &str) -> Vec<u32> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let haystack = Utf32Str::new(name, &mut self.buf);
        let mut best: Option<(u32, Vec<u32>)> = None;
        for pattern in patterns(query) {
            let mut indices = Vec::new();
            if let Some(score) = pattern.indices(haystack, &mut self.matcher, &mut indices)
                && best.as_ref().is_none_or(|(top, _)| score > *top)
            {
                best = Some((score, indices));
            }
        }
        let mut indices = best.map(|(_, indices)| indices).unwrap_or_default();
        indices.sort_unstable();
        indices.dedup();
        indices
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::Launch;
    use std::path::PathBuf;

    #[test]
    fn an_app_typed_in_full_beats_a_command_with_that_keyword() {
        let (mut searcher, frecency) = (Searcher::default(), Frecency::default());
        let app = searcher.rank_scored("files", &apps(&["Files"]), &frecency, 0)[0].1;
        let command = searcher.score("files", ["Search Files", "files"], "it", &frecency, 0);
        assert!(app > command.unwrap());
    }

    fn apps(names: &[&str]) -> Vec<AppEntry> {
        names
            .iter()
            .map(|n| AppEntry {
                id: n.to_string(),
                name: n.to_string(),
                launch: Launch::Open(PathBuf::from(n)),
                icon: None,
                packaged: false,
                program: None,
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

    #[test]
    fn reports_matched_characters() {
        let mut searcher = Searcher::default();
        assert_eq!(
            searcher.match_indices("vsc", "Visual Studio Code"),
            vec![0, 7, 14]
        );
        assert!(searcher.match_indices("", "Firefox").is_empty());
        assert!(searcher.match_indices("zzz", "Firefox").is_empty());
    }

    #[test]
    fn browsing_without_history_is_alphabetical() {
        let list = apps(&["zed", "EA", "Brave"]);
        let order = Searcher::default().rank("", &list, &Frecency::default(), 0);
        let names: Vec<_> = order.iter().map(|&i| list[i].name.as_str()).collect();
        assert_eq!(names, ["Brave", "EA", "zed"]);
    }

    #[test]
    fn finds_apps_typed_in_the_wrong_layout_or_in_arabic() {
        let list = apps(&["Google Chrome", "Settings", "Calculator", "Steam"]);
        let mut searcher = Searcher::default();
        let first = |searcher: &mut Searcher, q: &str| {
            let order = searcher.rank(q, &list, &Frecency::default(), 0);
            list[order[0]].name.clone()
        };
        assert_eq!(first(&mut searcher, "ؤاقخةث"), "Google Chrome");
        assert_eq!(first(&mut searcher, "إعدادات"), "Settings");
        assert_eq!(first(&mut searcher, "حاسبة"), "Calculator");
        assert_eq!(first(&mut searcher, "ыеуфь"), "Steam");
        assert_eq!(
            searcher.match_indices("ؤاقخةث", "Google Chrome"),
            vec![7, 8, 9, 10, 11, 12]
        );
    }
}
