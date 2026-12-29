//! Turn a query into the rows of the launcher, from every source.
//!
//! Order: answers (calculator…) first, then apps and commands merged by match quality and
//! frecency.

use crate::apps::AppEntry;
use crate::calc;
use crate::commands;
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
    /// Language to translate into, by code, or "auto" (see [`crate::translate`]).
    pub translate_to: &'a str,
    /// Clipboard history, newest first (empty when it is off).
    pub clips: &'a [crate::clipboard::Clip],
    /// Whether another computer is paired.
    pub paired: bool,
    /// Open windows, front-most first; listed only when [`crate::open_windows::is_mode`].
    pub windows: &'a [crate::open_windows::OpenWindow],
    /// Folders recently opened in code editors.
    pub projects: &'a [crate::projects::Project],
    /// The user's own places for windows, by name.
    pub places: &'a std::collections::BTreeMap<String, String>,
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
    pub snippets: &'a std::collections::BTreeMap<String, String>,
    /// Exchange rates, once fetched.
    pub rates: Option<&'a crate::currency::Rates>,
    pub timers: &'a [crate::timers::Timer],
    /// What Lamhix does by itself at a time.
    pub tasks: &'a [crate::tasks::Task],
    /// What was typed for the AI to make a task of, and how far it is.
    pub plan: Option<&'a (String, crate::tasks::Plan)>,
    /// What was typed for the AI to change in the settings, and how far it is.
    pub adjusting: Option<&'a (String, crate::adjust::Plan)>,
    /// What can be taken back, newest first.
    pub changes: &'a [crate::undo::Change],
    /// The file index, once built.
    /// The home folder's index first; empty until it is ready.
    pub files: &'a [std::sync::Arc<crate::files::FileIndex>],
    pub bookmarks: &'a [crate::bookmarks::Bookmark],
    /// Script commands from the scripts folder.
    pub scripts: &'a [crate::script_commands::ScriptCommand],
    /// Installed extensions, offered by name.
    pub plugins: &'a [crate::plugins::Plugin],
    /// Whose AI answers, once the user chose one.
    pub ai: Option<crate::ai::Provider>,
    /// The user's own AI commands.
    pub ai_commands: &'a std::collections::BTreeMap<String, String>,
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
            translate_to: "auto",
            clips: &[],
            paired: false,
            windows: &[],
            processes: None,
            projects: &[],
            places: &NO_ALIASES,
            workspaces: &NO_WORKSPACES,
            arrangement: &[],
            aliases: &NO_ALIASES,
            names: &NO_ALIASES,
            hotkeys: &NO_ALIASES,
            snippets: &NO_ALIASES,
            rates: None,
            timers: &[],
            tasks: &[],
            plan: None,
            adjusting: None,
            changes: &[],
            files: &[],
            bookmarks: &[],
            scripts: &[],
            plugins: &[],
            ai: None,
            ai_commands: &NO_ALIASES,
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
        crate::undo::PREFIX,
        crate::tasks::PREFIX,
        crate::adjust::PREFIX,
        crate::store::PREFIX,
        crate::ai::PREFIX,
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
        // A row is one line; what Enter does with the text keeps its lines.
        if item.title.contains('\n') {
            item.title = item.title.replace('\n', " ");
        }
        item.pinned |= sources.frecency.is_pinned(&item.id);
        item.hotkey = sources.hotkeys.get(&item.id).cloned();
    }
    items
}

fn build_rows(searcher: &mut Searcher, typed: &str, sources: &Sources) -> Vec<Item> {
    // Pasted text keeps its lines for what works on it as a text (a translation, a
    // quicklink, a script, the text tools). For everything else it is one line.
    let query = &typed.replace('\n', " ");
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
    if let Some(items) = crate::undo::search(searcher, query, sources.changes, sources.now) {
        return items;
    }
    if let Some((_, plan)) = sources.plan.filter(|(of, _)| of == typed) {
        let asked = crate::tasks::asked(typed).unwrap_or(typed);
        return crate::tasks::planned(plan, asked, sources.now, |what| {
            let sources = Sources {
                plan: None,
                ..*sources
            };
            build_rows(searcher, what, &sources)
        });
    }
    let has_ai = sources.ai.is_some();
    if let Some(items) = crate::tasks::search(searcher, query, sources.tasks, has_ai, sources.now) {
        return items;
    }
    if let Some((_, plan)) = sources.adjusting.filter(|(of, _)| of == typed) {
        return crate::adjust::planned(plan, crate::adjust::asked(typed).unwrap_or(typed));
    }
    if let Some(mut items) = crate::adjust::page(query, has_ai) {
        // "settings wifi" is a page of the system's settings, too.
        if let Some(rest) = crate::adjust::asked(query).filter(|rest| !rest.is_empty()) {
            let mut pages =
                crate::system_settings::matching(searcher, rest, sources.frecency, sources.now);
            pages.sort_by(|(_, a), (_, b)| b.total_cmp(a));
            items.extend(pages.into_iter().map(|(item, _)| item).take(4));
        }
        return items;
    }
    if let Some(items) = crate::store::search(query, sources.plugins) {
        return items;
    }
    if let Some(items) = crate::ai::asked(typed, sources.ai) {
        return items;
    }
    let latest_clip = sources.latest_text();
    if let Some(items) = crate::snippets::browse(searcher, query, sources.snippets, latest_clip) {
        return items;
    }

    let convert = crate::convert::asked(query);
    let (extensions, more_extensions) = crate::plugins::entries(query, sources.plugins);
    // An explicit site prefix ("yt rust") is what the user asked for: first.
    let mut items: Vec<Item> = web::prefixed(query)
        .into_iter()
        .chain(crate::translate::rows(typed, sources.translate_to))
        .chain(crate::settings::alias_items(typed, sources.aliases))
        .chain(extensions)
        .chain(crate::snippets::named(query, sources.snippets, latest_clip))
        .chain(crate::script_commands::with_argument(
            typed,
            sources.scripts,
        ))
        .collect();
    items.extend(answers(query));
    items.extend(crate::tools::answers(typed));
    items.extend(web::address(query));
    items.extend(crate::text_tools::answers(typed, latest_clip));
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
    let specs: Vec<_> = commands::all()
        .filter(|spec| sources.paired || !commands::needs_device(spec))
        .filter(|spec| {
            let has_tasks = spec.id == crate::tasks::LIST && !sources.tasks.is_empty();
            sources.ai.is_some() || has_tasks || !commands::needs_ai(spec)
        })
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
        ranked.extend(crate::placement::matching(
            searcher,
            query,
            sources.places,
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
        if sources.ai.is_some() {
            ranked.extend(crate::ai::commands::matching(
                searcher,
                query,
                sources.ai_commands,
                sources.frecency,
                sources.now,
            ));
        }
        ranked.sort_by(|(_, a), (_, b)| b.total_cmp(a));
    }
    items.extend(ranked.into_iter().map(|(item, _)| item));
    if let Some(undo) = items.iter_mut().find(|item| item.id == commands::UNDO) {
        undo.subtitle = Some(crate::undo::last(sources.changes));
    }
    // In sight, but not before what the letters find among your apps.
    let below = items.len().min(3);
    let hint = crate::store::hint(query, sources.plugins);
    items.splice(below..below, more_extensions.into_iter().chain(hint));
    if items.is_empty() || !items.iter().any(|item| item.id.starts_with("web:")) {
        items.extend(web::fallback(query, web::engine(sources.search_engine)));
    }
    // Its whole name: it comes before what only begins with it.
    if sources.ai.is_some() && query.trim().eq_ignore_ascii_case("ai") {
        items.retain(|item| item.id != crate::ai::commands::CHATS);
        items.insert(0, crate::ai::commands::chats());
    }
    // Nothing else is written like this: "to mp3".
    items.splice(0..0, convert);
    if let Some(ask) = crate::ai::offer(typed, sources.ai) {
        // A question is asked; anything else is more likely looked for.
        let at = if crate::ai::is_question(query) {
            0
        } else {
            items.len()
        };
        items.insert(at, ask);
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
            window_class: None,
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
    fn the_store_stays_behind_your_apps() {
        let found = titles("note", &[app("Notepad"), app("OneNote")]);
        assert!(found[0].contains("Note") && !found[0].starts_with("Get"));
        assert!(found[..4].contains(&"Get Notes".to_string()), "{found:?}");
        assert_eq!(titles("weather amman", &[])[0], "Get Weather");
        assert_eq!(titles("store", &[])[0], "Extension Store");
        assert_eq!(
            titles("extensions folder", &[])[0],
            "Open Extensions Folder"
        );
        assert_eq!(titles("متجر", &[])[0], "Extension Store");
    }

    /// What the website shows of every language.
    #[test]
    fn every_language_does_the_basics() {
        let wanted = [
            ("bloquear", "Lock Screen"),
            ("temporizador 10 minutos", "Start a 10:00 timer"),
            ("teclado", "Keyboard"),
            (":corazón", "Red heart"),
            ("锁屏", "Lock Screen"),
            ("计时器 10 分钟", "Start a 10:00 timer"),
            ("键盘", "Keyboard"),
            (":心", "Red heart"),
            ("verrouiller", "Lock Screen"),
            ("minuteur 10 min", "Start a 10:00 timer"),
            ("clavier", "Keyboard"),
            (":cœur", "Red heart"),
            ("sperren", "Lock Screen"),
            ("kurzzeitwecker 10 minuten", "Start a 10:00 timer"),
            ("tastatur", "Keyboard"),
            (":herz", "Red heart"),
            ("قفل", "Lock Screen"),
            ("مؤقت 10 دقيقة", "Start a 10:00 timer"),
            ("لوحة المفاتيح", "Keyboard"),
            (":قلب", "Red heart"),
            ("bloquear", "Lock Screen"),
            ("temporizador 10 minutos", "Start a 10:00 timer"),
            ("teclado", "Keyboard"),
            (":coração", "Red heart"),
            ("ロック", "Lock Screen"),
            ("タイマー 10 分", "Start a 10:00 timer"),
            ("キーボード", "Keyboard"),
            (":ハート", "Red heart"),
            ("잠금", "Lock Screen"),
            ("타이머 10 분", "Start a 10:00 timer"),
            ("키보드", "Keyboard"),
            (":하트", "Red heart"),
            ("заблокировать", "Lock Screen"),
            ("таймер 10 мин", "Start a 10:00 timer"),
            ("клавиатура", "Keyboard"),
            (":сердце", "Red heart"),
            ("लॉक", "Lock Screen"),
            ("टाइमर 10 मिनट", "Start a 10:00 timer"),
            ("कीबोर्ड", "Keyboard"),
            (":दिल", "Red heart"),
            ("blocca", "Lock Screen"),
            ("conto 10 minuti", "Start a 10:00 timer"),
            ("tastiera", "Keyboard"),
            (":cuore", "Red heart"),
            ("kilitle", "Lock Screen"),
            ("zamanlayıcı 10 dk", "Start a 10:00 timer"),
            ("klavye", "Keyboard"),
            (":kalp", "Red heart"),
            ("kunci", "Lock Screen"),
            ("pewaktu 10 menit", "Start a 10:00 timer"),
            ("papan ketik", "Keyboard"),
            (":hati", "Red heart"),
            ("vergrendelen", "Lock Screen"),
            ("kookwekker 10 minuten", "Start a 10:00 timer"),
            ("toetsenbord", "Keyboard"),
            (":hart", "Red heart"),
            ("zablokuj", "Lock Screen"),
            ("minutnik 10 minuty", "Start a 10:00 timer"),
            ("klawiatura", "Keyboard"),
            (":serce", "Red heart"),
            ("заблокувати", "Lock Screen"),
            ("таймер 10 хвилин", "Start a 10:00 timer"),
            ("клавіатура", "Keyboard"),
            (":серце", "Red heart"),
            ("κλείδωμα", "Lock Screen"),
            ("χρονόμετρο 10 λεπτά", "Start a 10:00 timer"),
            ("πληκτρολόγιο", "Keyboard"),
            (":καρδιά", "Red heart"),
            ("قفل", "Lock Screen"),
            ("تایمر 10 دقیقه", "Start a 10:00 timer"),
            ("صفحه کلید", "Keyboard"),
            (":قلب", "Red heart"),
        ];
        let wrong = wanted.iter().filter_map(|(query, title)| {
            let first = titles(query, &[]).into_iter().next();
            (first.as_deref() != Some(title)).then(|| format!("{query}: {first:?}"))
        });
        assert_eq!(wrong.collect::<Vec<_>>(), [""; 0]);
    }

    /// Every word for a command, in every language, finds it among the first.
    #[test]
    fn every_command_is_found_by_its_words() {
        use crate::commands::needs_device;
        let mut wrong = Vec::new();
        let frecency = Frecency::default();
        let mut sources = Sources::new(&[], &frecency, 0);
        // Some are only there with one.
        sources.ai = Some(crate::ai::Provider::Ollama);
        let mut searcher = Searcher::default();
        for spec in crate::commands::all().filter(|s| !needs_device(s)) {
            for word in crate::lang::get().command(spec.id) {
                let found = build(&mut searcher, word, &sources);
                let found: Vec<String> = found.into_iter().map(|item| item.title).collect();
                if !found.iter().take(4).any(|title| title == spec.title) {
                    wrong.push(format!("{word}: {found:?}"));
                }
            }
        }
        assert_eq!(wrong, [""; 0]);
    }

    #[test]
    fn an_app_comes_before_the_commands_about_it() {
        let apps = [
            app("Visual Studio Code"),
            app("Zed"),
            app("TextEdit"),
            app("Activity Monitor"),
        ];
        for (query, title) in [
            ("vsc", "Visual Studio Code"),
            ("code", "Visual Studio Code"),
            ("zed", "Zed"),
            ("блокнот", "TextEdit"),
            ("notepad", "TextEdit"),
            ("projects", "Recent Projects"),
        ] {
            assert_eq!(titles(query, &apps)[0], title, "{query}");
        }
        // Without an app called Settings, Lamhix's own.
        for query in ["settings", "إعدادات", "einstellungen", "ajustes"] {
            assert_eq!(titles(query, &apps)[0], "Lamhix Settings", "{query}");
        }
        // Lamhix ends programs too, and the system's own app for it comes right after.
        assert_eq!(titles("task manager", &apps)[1], "Activity Monitor");
    }

    #[test]
    fn answers_in_many_languages() {
        let apps = [app("Steam"), app("Vercel"), app("Links")];
        for (query, title) in [
            ("bloquear", "Lock Screen"),
            ("verrouiller", "Lock Screen"),
            ("sperren", "Lock Screen"),
            ("锁屏", "Lock Screen"),
            ("画面ロック", "Lock Screen"),
            ("화면 잠금", "Lock Screen"),
            ("заблокировать", "Lock Screen"),
            ("redemarrer", "Restart"),
            ("neu starten", "Restart"),
            ("再起動", "Restart"),
            ("yeniden baslat", "Restart"),
            ("riavvia", "Restart"),
            ("moitié gauche", "Left Half"),
            ("linke halfte", "Left Half"),
            ("notificaciones", "Notifications"),
            ("蓝牙", "Bluetooth"),
            ("temporizador 10 minutos", "Start a 10:00 timer"),
            ("计时器 10分钟", "Start a 10:00 timer"),
            ("タイマー 25分", "Start a 25:00 timer"),
            ("minuteur 5 min", "Start a 5:00 timer"),
            (":corazón", "Red heart"),
            (":feuer", "Fire"),
            (":猫", "Cat"),
            // English stays as it was.
            ("links", "Links"),
            ("ver", "Vercel"),
        ] {
            assert_eq!(titles(query, &apps)[0], title, "{query}");
        }
        // Three letters are not a word of another language yet.
        assert!(!titles("ver", &apps).contains(&"Lock Screen".to_string()));
        let time = |query: &str| titles(query, &[])[0].contains(':');
        for query in [
            "hora en tokio",
            "heure à Londres",
            "东京时间",
            "東京の時間",
            "서울 시간",
        ] {
            assert!(time(query), "{query}");
        }
    }

    #[test]
    fn web_rows_go_first_when_asked_for_and_last_otherwise() {
        let apps = [app("YouTube Music")];
        assert_eq!(titles("yt rust", &apps)[0], "Search YouTube for “rust”");
        assert_eq!(titles("github.com", &apps)[0], "Open github.com");
        assert_eq!(
            titles("youtube", &apps),
            vec!["YouTube Music", "Search Google for “youtube”"]
        );
    }

    #[test]
    fn pasted_text_keeps_its_lines_where_it_is_used_and_shows_as_one() {
        let frecency = Frecency::default();
        let aliases = [("ask", "https://a.example/?q={query}")];
        let aliases = aliases.map(|(k, v)| (k.to_string(), v.to_string())).into();
        let sources = Sources {
            aliases: &aliases,
            ..Sources::new(&[], &frecency, 0)
        };
        let first = |query: &str| build(&mut Searcher::default(), query, &sources).remove(0);
        let item = first("tr Dear Sam,\n\nHello.");
        assert_eq!(item.title, "Translate “Dear Sam,  Hello.”");
        assert!(
            matches!(&item.action, Action::Open(url) if url.ends_with("text=Dear%20Sam%2C%0A%0AHello."))
        );
        let item = first("ask one\ntwo");
        assert!(!item.title.contains('\n'));
        assert!(matches!(&item.action, Action::Open(url) if url.ends_with("q=one%0Atwo")));
        assert_eq!(
            first("count one\ntwo").title,
            "7 characters, 2 words, 2 lines"
        );
        // Elsewhere it is one line.
        assert_eq!(first("yt one\ntwo").title, "Search YouTube for “one two”");
        assert_eq!(first("2 +\n2").title, "4");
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
