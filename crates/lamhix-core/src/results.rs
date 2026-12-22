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
use crate::web;

/// Everything results can come from.
pub struct Sources<'a> {
    pub apps: &'a [AppEntry],
    pub frecency: &'a Frecency,
    pub now: u64,
    /// Engine for the "Search the web" row, by name or prefix (see [`web::SITES`]).
    pub search_engine: &'a str,
    /// Clipboard history, newest first (empty when it is off).
    pub clips: &'a [crate::clipboard::Clip],
    /// Whether another computer is paired.
    pub paired: bool,
    /// Open windows, front-most first; listed only when [`crate::open_windows::is_mode`].
    pub windows: &'a [crate::open_windows::OpenWindow],
    /// Folders recently opened in code editors.
    pub projects: &'a [crate::projects::Project],
    /// Saved workspaces, by name.
    pub workspaces: &'a std::collections::BTreeMap<String, Vec<crate::workspaces::Spot>>,
    /// The windows open now, as a workspace; looked at only when
    /// [`crate::workspaces::is_mode`].
    pub arrangement: &'a [crate::workspaces::Spot],
    /// Running programs and ports; taken only when [`crate::processes::is_mode`].
    pub processes: Option<&'a crate::processes::Snapshot>,
    /// The user's aliases from settings.
    pub aliases: &'a std::collections::BTreeMap<String, String>,
    /// Short names by result id (see [`crate::shortcuts`]).
    pub names: &'a std::collections::BTreeMap<String, String>,
    /// Hotkeys by result id, shown on their rows.
    pub hotkeys: &'a std::collections::BTreeMap<String, String>,
    /// Prayer settings while the prayer extension is on.
    pub prayer: Option<&'a crate::prayer::PrayerSettings>,
    pub snippets: &'a std::collections::BTreeMap<String, String>,
    /// Exchange rates, once fetched.
    pub rates: Option<&'a crate::currency::Rates>,
    pub timers: &'a [crate::timers::Timer],
    /// The file index, once built.
    /// The home folder's index first; empty until it is ready.
    pub files: &'a [std::sync::Arc<crate::files::FileIndex>],
    pub bookmarks: &'a [crate::bookmarks::Bookmark],
    /// Script commands from the scripts folder.
    pub scripts: &'a [crate::script_commands::ScriptCommand],
    /// Installed extensions, offered by name.
    pub plugins: &'a [crate::plugins::Plugin],
}

static NO_ALIASES: std::collections::BTreeMap<String, String> = std::collections::BTreeMap::new();

static NO_WORKSPACES: std::collections::BTreeMap<String, Vec<crate::workspaces::Spot>> =
    std::collections::BTreeMap::new();

impl<'a> Sources<'a> {
    /// Apps and frecency only; every other source empty, Google for web searches.
    pub fn new(apps: &'a [AppEntry], frecency: &'a Frecency, now: u64) -> Self {
        Self {
            apps,
            frecency,
            now,
            search_engine: "google",
            clips: &[],
            paired: false,
            windows: &[],
            processes: None,
            projects: &[],
            workspaces: &NO_WORKSPACES,
            arrangement: &[],
            aliases: &NO_ALIASES,
            names: &NO_ALIASES,
            hotkeys: &NO_ALIASES,
            prayer: None,
            snippets: &NO_ALIASES,
            rates: None,
            timers: &[],
            files: &[],
            bookmarks: &[],
            scripts: &[],
            plugins: &[],
        }
    }

    /// The last text copied, for `{clipboard}` and text tools typed alone.
    pub fn latest_text(&self) -> Option<&'a str> {
        self.clips
            .iter()
            .find(|clip| !clip.text.is_empty())
            .map(|clip| clip.text.as_str())
    }
}

/// The part of `query` to highlight in titles: without a mode's prefix.
pub fn highlight_query(query: &str) -> &str {
    let start = query.trim_start();
    [
        crate::emoji::PREFIX,
        crate::clipboard::PREFIX,
        crate::open_windows::PREFIX,
        crate::workspaces::PREFIX,
        crate::snippets::PREFIX,
        crate::files::PREFIX,
        crate::files::FOLDERS_PREFIX,
        crate::bookmarks::PREFIX,
        crate::projects::PREFIX,
        crate::processes::KILL_PREFIX,
        crate::processes::PORT_PREFIX,
    ]
    .iter()
    .find_map(|prefix| start.strip_prefix(prefix))
    .unwrap_or(query)
}

pub fn build(searcher: &mut Searcher, query: &str, sources: &Sources) -> Vec<Item> {
    let mut items = build_rows(searcher, query, sources);
    // What the user named themselves goes first, once.
    let named = crate::shortcuts::named(query, sources.names, sources);
    if !named.is_empty() {
        items.retain(|item| !named.iter().any(|n| n.id == item.id));
        items.splice(0..0, named);
    }
    for item in &mut items {
        item.pinned |= sources.frecency.is_pinned(&item.id);
        item.hotkey = sources.hotkeys.get(&item.id).cloned();
    }
    items
}

fn build_rows(searcher: &mut Searcher, query: &str, sources: &Sources) -> Vec<Item> {
    // Modes: a prefix that shows one kind of result only.
    if let Some(items) = crate::emoji::search(searcher, query, sources.frecency, sources.now) {
        return items;
    }
    if let Some(items) = crate::clipboard::search(searcher, query, sources.clips, sources.now) {
        return items;
    }
    if let Some(items) = crate::open_windows::search(searcher, query, sources.windows) {
        return items;
    }
    if crate::workspaces::is_mode(query)
        && let Some(items) = crate::workspaces::search(
            searcher,
            query,
            sources.workspaces,
            sources.arrangement,
            sources.frecency,
            sources.now,
        )
    {
        return items;
    }
    if let Some(items) = crate::processes::search(searcher, query, sources.processes) {
        return items;
    }
    if let Some(items) = crate::projects::search(
        searcher,
        query,
        sources.projects,
        sources.frecency,
        sources.now,
    ) {
        return items;
    }
    if let Some(items) = crate::files::search(searcher, query, sources.files) {
        return items;
    }
    if let Some(items) = crate::bookmarks::search(
        searcher,
        query,
        sources.bookmarks,
        sources.frecency,
        sources.now,
    ) {
        return items;
    }
    let latest_clip = sources.latest_text();
    if let Some(items) = crate::snippets::browse(searcher, query, sources.snippets, latest_clip) {
        return items;
    }

    // An explicit site prefix ("yt lofi") is what the user asked for: first.
    let mut items: Vec<Item> = web::prefixed(query)
        .into_iter()
        .chain(web::translate(query))
        .chain(crate::settings::alias_items(query, sources.aliases))
        .chain(crate::plugins::entries(query, sources.plugins))
        .chain(crate::snippets::named(query, sources.snippets, latest_clip))
        .chain(crate::script_commands::with_argument(
            query,
            sources.scripts,
        ))
        .collect();
    items.extend(answers(query));
    items.extend(crate::text_tools::answers(query, latest_clip));
    match sources.prayer {
        Some(prayer) => items.extend(crate::prayer::answers(query, prayer)),
        None => items.extend(crate::extensions::hint(query, |id| {
            id != crate::extensions::PRAYER
        })),
    }
    items.extend(crate::currency::answer(query, sources.rates));
    items.extend(crate::timers::answers(query, sources.timers, sources.now));

    // Apps and commands, merged by score. Apps come first on equal scores (stable sort),
    // and commands only show once something is typed.
    let mut ranked: Vec<(Item, f32)> = searcher
        .rank_scored(query, sources.apps, sources.frecency, sources.now)
        .into_iter()
        .map(|(i, score)| (Item::app(&sources.apps[i]), score))
        .collect();
    // Commands and the rest only show once something is typed, unless pinned.
    let browsing = query.trim().is_empty();
    let specs: Vec<_> = COMMANDS
        .iter()
        .filter(|spec| commands::available(spec))
        .filter(|spec| sources.paired || !commands::needs_device(spec))
        .filter(|spec| !browsing || sources.frecency.is_pinned(spec.id))
        .collect();
    if browsing {
        ranked.extend(commands::matching(
            searcher,
            query,
            sources.frecency,
            sources.now,
            &specs,
        ));
        ranked.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    } else {
        ranked.extend(commands::matching(
            searcher,
            query,
            sources.frecency,
            sources.now,
            &specs,
        ));
        ranked.extend(crate::projects::matching(
            searcher,
            query,
            sources.projects,
            sources.frecency,
            sources.now,
        ));
        ranked.extend(crate::bookmarks::matching(
            searcher,
            query,
            sources.bookmarks,
            sources.frecency,
            sources.now,
        ));
        ranked.extend(crate::workspaces::matching(
            searcher,
            query,
            sources.workspaces,
            sources.frecency,
            sources.now,
        ));
        ranked.extend(crate::script_commands::matching(
            searcher,
            query,
            sources.scripts,
            sources.frecency,
            sources.now,
        ));
        ranked.extend(crate::system_settings::matching(
            searcher,
            query,
            sources.frecency,
            sources.now,
        ));
        ranked.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    items.extend(ranked.into_iter().map(|(item, _)| item));
    if items.is_empty() || !items.iter().any(|item| item.id.starts_with("web:")) {
        items.extend(web::fallback(query, web::engine(sources.search_engine)));
    }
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
    items.extend(crate::tools::answers(query));
    items.extend(web::address(query));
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
            program: None,
        }
    }

    pub fn titles(query: &str, apps: &[AppEntry]) -> Vec<String> {
        let frecency = Frecency::default();
        let sources = Sources::new(apps, &frecency, 0);
        build(&mut Searcher::default(), query, &sources)
            .into_iter()
            .map(|item| item.title)
            .collect()
    }

    #[test]
    fn web_rows_go_first_when_asked_for_and_last_otherwise() {
        let apps = [app("YouTube Music")];
        assert_eq!(titles("yt lofi", &apps)[0], "Search YouTube for “lofi”");
        assert_eq!(titles("github.com", &apps)[0], "Open github.com");
        assert_eq!(
            titles("youtube", &apps),
            vec!["YouTube Music", "Search Google for “youtube”"]
        );
    }

    #[test]
    fn pinned_items_lead_the_list_when_browsing() {
        let apps = [app("Alpha"), app("Zulu")];
        let mut frecency = Frecency::default();
        frecency.toggle_pin("zulu");
        frecency.toggle_pin("cmd:lock");
        let sources = Sources::new(&apps, &frecency, 0);
        let items = build(&mut Searcher::default(), "", &sources);
        let titles: Vec<&str> = items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(titles[..2], ["Zulu", "Lock Screen"]);
        assert!(items[0].pinned);
        assert_eq!(titles[2], "Alpha");
    }

    #[test]
    fn answers_come_before_apps() {
        let apps = [app("Calculator"), app("Steam")];
        assert_eq!(titles("2+2", &apps), vec!["4", "Search Google for “2+2”"]);
        assert_eq!(
            titles("calc", &apps),
            vec!["Calculator", "Search Google for “calc”"]
        );
        assert_eq!(titles("", &apps), vec!["Calculator", "Steam"]);
    }
}
