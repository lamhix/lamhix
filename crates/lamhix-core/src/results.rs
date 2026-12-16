//! Turn a query into the rows of the launcher, from every source.
//!
//! Order: answers (calculator…) first, then apps and commands merged by match quality and
//! frecency.

use crate::apps::AppEntry;
use crate::calc;
use crate::commands::{self, COMMANDS};
use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// Everything results can come from.
pub struct Sources<'a> {
    pub apps: &'a [AppEntry],
    pub frecency: &'a Frecency,
    pub now: u64,
}

pub fn build(searcher: &mut Searcher, query: &str, sources: &Sources) -> Vec<Item> {
    let mut items = answers(query);

    // Apps and commands, merged by score. Apps come first on equal scores (stable sort),
    // and commands only show once something is typed.
    let mut ranked: Vec<(Item, f32)> = searcher
        .rank_scored(query, sources.apps, sources.frecency, sources.now)
        .into_iter()
        .map(|(i, score)| (Item::app(&sources.apps[i]), score))
        .collect();
    if !query.trim().is_empty() {
        let specs: Vec<_> = COMMANDS.iter().collect();
        ranked.extend(commands::matching(
            searcher,
            query,
            sources.frecency,
            sources.now,
            &specs,
        ));
        ranked.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    items.extend(ranked.into_iter().map(|(item, _)| item));
    items
}

/// Rows that answer the query itself rather than find something.
fn answers(query: &str) -> Vec<Item> {
    let mut items = Vec::new();
    if let Some(answer) = calc::evaluate(query) {
        items.push(
            Item::new("calc", &answer.text, Action::Copy(answer.text.clone()))
                .kind("Calculator")
                .glyph(Glyph::Text("=".into()))
                .large(),
        );
    }
    items
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::apps::Launch;
    use std::path::PathBuf;

    pub fn app(name: &str) -> AppEntry {
        AppEntry {
            id: name.to_lowercase(),
            name: name.into(),
            launch: Launch::Open(PathBuf::from(name)),
            icon: None,
            packaged: false,
        }
    }

    pub fn titles(query: &str, apps: &[AppEntry]) -> Vec<String> {
        let frecency = Frecency::default();
        let sources = Sources {
            apps,
            frecency: &frecency,
            now: 0,
        };
        build(&mut Searcher::default(), query, &sources)
            .into_iter()
            .map(|item| item.title)
            .collect()
    }

    #[test]
    fn answers_come_before_apps() {
        let apps = [app("Calculator"), app("Steam")];
        assert_eq!(titles("2+2", &apps), vec!["4"]);
        assert_eq!(titles("calc", &apps), vec!["Calculator"]);
        assert_eq!(titles("", &apps), vec!["Calculator", "Steam"]);
    }
}
