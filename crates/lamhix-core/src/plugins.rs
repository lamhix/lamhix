//! Extensions you install: a folder with an `extension.toml` and either JavaScript that
//! Lamhix runs itself or a program in any language, which it runs while you use it and
//! talks to in JSON lines. (The built-in ones you only switch on, like prayer times, are in
//! [`crate::extensions`].) `docs/extensions.md` is the guide for people writing one.
//!
//! ```toml
//! name = "Hello"                     # shown in Lamhix
//! description = "Greets you"         # optional
//! keyword = "hi"                     # typing "hi " opens it
//! also = ["مرحبا"]                   # optional: other words that open it
//! icon = "👋"                         # optional emoji; an `icon.svg` beside it goes first
//!
//! main = "main.js"                   # JavaScript, kept away from the computer
//! sites = ["api.example.com"]        # optional: where it may fetch from
//! delay_ms = 250                     # optional: ask only when typing pauses
//!
//! run = ["python3", "main.py"]       # or a program, started in the extension's folder
//! run_windows = ["powershell", "-NoProfile", "-File", "main.ps1"]   # optional, per system
//! ```
//!
//! Lamhix writes one request per line to the program's stdin and reads one reply per line
//! from its stdout:
//!
//! ```text
//! → {"type":"search","id":1,"query":"wor"}
//! ← {"type":"items","id":1,"items":[{"title":"World","subtitle":"…","action":{"type":"copy","text":"Hello, World"}}]}
//! → {"type":"action","id":2,"action":"more","query":"wor"}      (Enter on a "run" item)
//! ← {"type":"items","id":2,"items":[…]}  or  {"type":"close","id":2}  or  {"type":"error","id":2,"message":"…"}
//! ```
//!
//! The program starts when its keyword is typed and is stopped when the search leaves it
//! or the launcher hides, so an extension costs no memory while it isn't being used.

use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

/// The picture of an extension, in its folder.
pub const ICON: &str = "icon.svg";
/// No icon needs more, and a huge one would only slow the list down.
const MOST_ICON: u64 = 64 * 1024;

/// An installed extension, from its folder's `extension.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// The folder's name.
    pub id: String,
    pub dir: PathBuf,
    pub name: String,
    pub description: Option<String>,
    pub keyword: String,
    /// Other words that open it, such as the keyword in another language.
    pub also: Vec<String>,
    /// An emoji.
    pub icon: Option<String>,
    /// The text of its [`ICON`], shown instead of the emoji.
    pub picture: Option<Arc<str>>,
    /// Who made it.
    pub author: Option<String>,
    /// Counted up with each change to one in the store; 0 when it doesn't say.
    pub version: u32,
    /// Lamhix installed it ([`crate::store`]).
    pub from_store: bool,
    pub run: Program,
}

/// A word or name as it is compared: without case, and Arabic in one spelling.
pub(crate) fn word(text: &str) -> String {
    crate::layouts::normalize_arabic(&text.trim().to_lowercase())
}

impl Plugin {
    /// Whether typing this word (see [`word`]) and a space opens it.
    pub(crate) fn answers_to(&self, typed: &str) -> bool {
        self.keyword == typed || self.also.iter().any(|also| word(also) == typed)
    }

    pub fn glyph(&self) -> Glyph {
        match (&self.picture, &self.icon) {
            (Some(picture), _) => Glyph::Svg(picture.clone()),
            (None, Some(emoji)) => Glyph::Text(emoji.clone()),
            (None, None) => Glyph::Text("◆".into()),
        }
    }
}

/// How an extension runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Program {
    /// A program and its arguments for this system. It can do whatever the user can.
    Command(Vec<String>),
    /// JavaScript, which Lamhix runs itself and keeps away from the computer (`lamhix-js`).
    Script(Script),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// The file, in the extension's folder.
    pub main: String,
    /// The sites it may fetch from, such as `api.example.com`; no others.
    pub sites: Vec<String>,
    /// How long typing must pause before it is asked, so that a service isn't asked for
    /// every letter.
    pub delay: Duration,
}

impl Script {
    fn new(main: String, sites: Vec<String>, delay_ms: u64) -> anyhow::Result<Self> {
        let inside = !main.is_empty()
            && Path::new(&main)
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
        if !inside {
            anyhow::bail!("`main` must be a file in the extension's folder");
        }
        for site in &sites {
            let name = site.contains('.')
                && site
                    .chars()
                    .all(|c| matches!(c, 'a'..='z' | '0'..='9' | '.' | '-'));
            if !name {
                anyhow::bail!("`sites` takes names like \"api.example.com\", not \"{site}\"");
            }
        }
        Ok(Self {
            main,
            sites,
            delay: Duration::from_millis(delay_ms.min(2000)),
        })
    }
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    description: Option<String>,
    keyword: String,
    #[serde(default)]
    also: Vec<String>,
    icon: Option<String>,
    author: Option<String>,
    #[serde(default)]
    version: u32,
    /// The oldest Lamhix it works with.
    lamhix: Option<String>,
    run: Option<Vec<String>>,
    run_windows: Option<Vec<String>>,
    run_macos: Option<Vec<String>>,
    run_linux: Option<Vec<String>>,
    main: Option<String>,
    #[serde(default)]
    sites: Vec<String>,
    #[serde(default)]
    delay_ms: u64,
}

/// The extensions folder for a settings file: `extensions` beside it.
pub fn dir_for(settings: &Path) -> Option<PathBuf> {
    settings.parent().map(|dir| dir.join("extensions"))
}

/// The example in a new extensions folder.
const EXAMPLE: [(&str, &str); 3] = [
    (
        "extension.toml",
        include_str!("plugins/hello/extension.toml"),
    ),
    ("main.js", include_str!("plugins/hello/main.js")),
    ("lamhix.d.ts", include_str!("plugins/hello/lamhix.d.ts")),
];

/// Make the folder, with the example extension in it while there is none of the user's own.
pub fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    let own = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .any(|path| path.join("extension.toml").is_file() && !crate::store::brought(&path));
    if own {
        return Ok(());
    }
    let hello = dir.join("hello");
    std::fs::create_dir_all(&hello)?;
    for (name, text) in EXAMPLE {
        std::fs::write(hello.join(name), text)?;
    }
    Ok(())
}

/// Read one extension's folder.
pub fn read(dir: &Path) -> anyhow::Result<Plugin> {
    let text = std::fs::read_to_string(dir.join("extension.toml"))?;
    let mut plugin = parse(dir, &text)?;
    let icon = dir.join(ICON);
    if std::fs::metadata(&icon).is_ok_and(|file| file.is_file() && file.len() <= MOST_ICON) {
        plugin.picture = std::fs::read_to_string(&icon).ok().map(Arc::from);
    }
    Ok(plugin)
}

/// The extension in `dir` whose `extension.toml` is `text`, still without its picture.
pub(crate) fn parse(dir: &Path, text: &str) -> anyhow::Result<Plugin> {
    let manifest: Manifest = toml::from_str(text)?;
    if let Some(needed) = &manifest.lamhix {
        let running = env!("CARGO_PKG_VERSION");
        anyhow::ensure!(
            crate::update::parse_version(needed).is_some(),
            "lamhix = \"{needed}\" is not a version like {running}"
        );
        anyhow::ensure!(
            !crate::update::is_newer(needed, running),
            "it needs Lamhix {needed} or newer"
        );
    }
    let specific = if cfg!(windows) {
        manifest.run_windows
    } else if cfg!(target_os = "macos") {
        manifest.run_macos
    } else {
        manifest.run_linux
    };
    let command = specific.or(manifest.run).filter(|run| !run.is_empty());
    let run = match (manifest.main, command) {
        (Some(main), None) => {
            Program::Script(Script::new(main, manifest.sites, manifest.delay_ms)?)
        }
        (None, Some(command)) => Program::Command(command),
        (None, None) => anyhow::bail!("no `main`, and no `run` for this system"),
        (Some(_), Some(_)) => anyhow::bail!("it has both `main` and `run`: keep one"),
    };
    let keyword = manifest.keyword.trim().to_lowercase();
    if keyword.is_empty() || keyword.contains(char::is_whitespace) {
        anyhow::bail!("`keyword` must be one word");
    }
    Ok(Plugin {
        id: dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        dir: dir.to_path_buf(),
        name: manifest.name,
        description: manifest.description,
        keyword,
        also: manifest.also,
        icon: manifest.icon,
        picture: None,
        author: manifest.author,
        version: manifest.version,
        from_store: crate::store::brought(dir),
        run,
    })
}

/// Every extension in `dir` (one folder each), and a message for each folder that couldn't
/// be read. A keyword already taken (by an earlier folder or a built-in search) is
/// reported and that extension left out.
pub fn discover(dir: &Path) -> (Vec<Plugin>, Vec<String>) {
    let mut folders: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .map(|entry| entry.path())
        .filter(|path| path.join("extension.toml").is_file())
        .collect();
    folders.sort();
    let reserved = reserved();
    let (mut plugins, mut problems) = (Vec::<Plugin>::new(), Vec::new());
    for folder in folders {
        match read(&folder) {
            Ok(plugin) => {
                let taken = plugins.iter().any(|p| p.keyword == plugin.keyword)
                    || reserved.iter().any(|r| r.trim() == plugin.keyword);
                if taken {
                    problems.push(format!(
                        "{}: the keyword \"{}\" is already used",
                        plugin.id, plugin.keyword
                    ));
                } else {
                    plugins.push(plugin);
                }
            }
            Err(err) => problems.push(format!("{}: {err:#}", folder.display())),
        }
    }
    (plugins, problems)
}

/// The extension whose keyword the query starts with ("hi wor"), and the rest ("wor").
pub fn mode<'a>(query: &'a str, plugins: &'a [Plugin]) -> Option<(&'a Plugin, &'a str)> {
    let query = query.trim_start();
    let (word, rest) = query.split_once(' ')?;
    let plugin = {
        let typed = self::word(word);
        // Its own keyword before what another also answers to.
        let own = plugins.iter().find(|p| p.keyword == typed);
        own.or_else(|| plugins.iter().find(|p| p.answers_to(&typed)))?
    };
    Some((plugin, rest.trim_start()))
}

/// Rows that open extensions, for a normal search: those whose name or keyword is what was
/// typed, and those where it only starts with it.
pub fn entries(query: &str, plugins: &[Plugin]) -> (Vec<Item>, Vec<Item>) {
    let q = word(query);
    if q.is_empty() {
        return Default::default();
    }
    let fits = |text: &String| word(text).starts_with(&q);
    let rows = plugins
        .iter()
        .filter(|p| fits(&p.keyword) || fits(&p.name) || p.also.iter().any(fits))
        .map(|p| {
            let subtitle = match &p.description {
                Some(description) => format!("{description}. Or type {} and a space", p.keyword),
                None => format!("Type {} and a space", p.keyword),
            };
            let item = Item::new(
                format!("plugin:{}", p.id),
                &p.name,
                Action::SetQuery(format!("{} ", p.keyword)),
            )
            .subtitle(subtitle)
            .kind("Extension")
            .glyph(p.glyph());
            (p.answers_to(&q) || word(&p.name) == q, item)
        });
    let (exact, others): (Vec<_>, Vec<_>) = rows.partition(|(exact, _)| *exact);
    let items = |rows: Vec<(bool, Item)>| rows.into_iter().map(|(_, item)| item).collect();
    (items(exact), items(others))
}

/// A request to an extension.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Request {
    Search {
        id: u64,
        query: String,
    },
    Action {
        id: u64,
        action: String,
        query: String,
    },
}

/// A reply from an extension.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Reply {
    Items { id: u64, items: Vec<PluginItem> },
    Error { id: u64, message: String },
    Close { id: u64 },
}

impl Reply {
    pub fn id(&self) -> u64 {
        match self {
            Self::Items { id, .. } | Self::Error { id, .. } | Self::Close { id } => *id,
        }
    }
}

/// A row as an extension describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct PluginItem {
    pub title: String,
    #[serde(default)]
    pub subtitle: Option<String>,
    /// An emoji.
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub action: Option<PluginAction>,
}

/// What Enter on an extension's row does.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum PluginAction {
    /// A web address, file or folder.
    Open {
        target: String,
    },
    Copy {
        text: String,
    },
    /// Paste into the app that was in front.
    Paste {
        text: String,
    },
    /// Ask the extension: it gets `{"type":"action","action":id}` and answers with new rows
    /// or `close`.
    Run {
        id: String,
    },
}

/// A request as the line to write to an extension.
pub fn encode(request: &Request) -> String {
    let mut line = serde_json::to_string(request).expect("requests always serialize");
    line.push('\n');
    line
}

/// Parse one line from an extension; `None` for anything that isn't a reply.
pub fn parse_reply(line: &str) -> Option<Reply> {
    serde_json::from_str(line.trim()).ok()
}

/// The launcher row for one of an extension's rows.
pub fn to_item(plugin: &Plugin, index: usize, item: PluginItem) -> Item {
    let action = match item.action {
        // A script has no way to the computer, and Enter on its row must not be one:
        // opening a file or another app's link could start anything.
        Some(PluginAction::Open { target })
            if matches!(plugin.run, Program::Script(_)) && !is_web(&target) =>
        {
            return problem(
                plugin,
                &format!("It can open only web addresses, not {target}"),
            );
        }
        Some(PluginAction::Open { target }) => Action::Open(target),
        Some(PluginAction::Copy { text }) => Action::Copy(text),
        Some(PluginAction::Paste { text }) => Action::Paste(text),
        Some(PluginAction::Run { id }) => Action::Plugin {
            plugin: plugin.id.clone(),
            action: id,
        },
        None => Action::Copy(item.title.clone()),
    };
    let mut row = Item::new(format!("plugin:{}:{index}", plugin.id), &item.title, action)
        .kind("Extension")
        .glyph(item.icon.map_or_else(|| plugin.glyph(), Glyph::Text));
    if let Some(subtitle) = item.subtitle {
        row = row.subtitle(subtitle);
    }
    row
}

fn is_web(target: &str) -> bool {
    let target = target.to_ascii_lowercase();
    target.starts_with("https://") || target.starts_with("http://")
}

/// A row saying something went wrong in an extension (Enter copies the message).
pub fn problem(plugin: &Plugin, message: &str) -> Item {
    Item::new(
        format!("plugin:{}:error", plugin.id),
        message,
        Action::Copy(message.to_string()),
    )
    .subtitle(format!("{} stopped with an error", plugin.name))
    .kind("Error")
    .glyph(Glyph::Text("!".into()))
}

/// Words Lamhix's own searches start with; an extension's keyword mustn't hide them.
fn reserved() -> Vec<&'static str> {
    vec![
        crate::bookmarks::PREFIX,
        crate::clipboard::PREFIX,
        crate::files::PREFIX,
        crate::files::FOLDERS_PREFIX,
        crate::open_windows::PREFIX,
        crate::processes::KILL_PREFIX,
        crate::processes::PORT_PREFIX,
        crate::projects::PREFIX,
        crate::store::PREFIX,
        "timer",
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, manifest: &str) {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("extension.toml"), manifest).unwrap();
    }

    #[test]
    fn finds_installed_extensions() {
        let dir = tempfile::tempdir().unwrap();
        write(
            dir.path(),
            "hello",
            r#"name = "Hello"
keyword = "hi"
icon = "👋"
run = ["python3", "main.py"]
run_windows = ["powershell", "-File", "main.ps1"]"#,
        );
        write(
            dir.path(),
            "same",
            "name = \"Same\"\nkeyword = \"HI\"\nrun = [\"x\"]",
        );
        write(
            dir.path(),
            "kill",
            "name = \"K\"\nkeyword = \"kill\"\nrun = [\"x\"]",
        );
        write(dir.path(), "broken", "name = \"Broken\"");
        std::fs::create_dir(dir.path().join("not-one")).unwrap();

        let (plugins, problems) = discover(dir.path());
        assert_eq!(plugins.len(), 1);
        let hello = &plugins[0];
        assert_eq!((hello.id.as_str(), hello.keyword.as_str()), ("hello", "hi"));
        let program = if cfg!(windows) {
            "powershell"
        } else {
            "python3"
        };
        let Program::Command(run) = &hello.run else {
            panic!("a program")
        };
        assert_eq!(run[0], program);
        assert_eq!(problems.len(), 3, "{problems:?}");
        assert!(
            problems
                .iter()
                .any(|p| p.contains("\"kill\" is already used"))
        );

        assert_eq!(
            mode("hi wor", &plugins).map(|(p, q)| (p.id.as_str(), q)),
            Some(("hello", "wor"))
        );
        assert_eq!(mode("Hi ", &plugins).map(|(_, q)| q), Some(""));
        assert!(mode("hi", &plugins).is_none());
        assert!(mode("high", &plugins).is_none());

        let (exact, rows) = entries("hel", &plugins);
        assert_eq!((exact.len(), rows.len()), (0, 1));
        assert_eq!(entries("Hello", &plugins).0.len(), 1);
        assert_eq!(rows[0].action, Action::SetQuery("hi ".into()));
    }

    #[test]
    fn a_picture_goes_before_the_emoji() {
        let dir = tempfile::tempdir().unwrap();
        let manifest = "name = \"One\"\nkeyword = \"one\"\nicon = \"1\"\nrun = [\"x\"]";
        write(dir.path(), "one", manifest);
        let folder = dir.path().join("one");
        assert_eq!(read(&folder).unwrap().glyph(), Glyph::Text("1".into()));

        std::fs::write(folder.join(ICON), "<svg/>").unwrap();
        let plugin = read(&folder).unwrap();
        assert_eq!(plugin.glyph(), Glyph::Svg("<svg/>".into()));
        let row = |icon: Option<&str>| {
            let item = PluginItem {
                title: "A".into(),
                subtitle: None,
                icon: icon.map(Into::into),
                action: None,
            };
            to_item(&plugin, 0, item).glyph
        };
        assert_eq!(row(None), Glyph::Svg("<svg/>".into()));
        assert_eq!(row(Some("🔎")), Glyph::Text("🔎".into()));

        std::fs::write(folder.join(ICON), " ".repeat(MOST_ICON as usize + 1)).unwrap();
        assert_eq!(read(&folder).unwrap().glyph(), Glyph::Text("1".into()));
    }

    #[test]
    fn a_script_says_what_it_needs() {
        let dir = tempfile::tempdir().unwrap();
        let read_with = |lines: &str| {
            write(
                dir.path(),
                "x",
                &format!("name = \"X\"\nkeyword = \"x\"\n{lines}"),
            );
            read(&dir.path().join("x")).map(|plugin| plugin.run)
        };
        assert_eq!(
            read_with("main = \"dist/main.js\"\nsites = [\"api.example.com\"]\ndelay_ms = 250")
                .unwrap(),
            Program::Script(Script {
                main: "dist/main.js".into(),
                sites: vec!["api.example.com".into()],
                delay: Duration::from_millis(250),
            })
        );
        for refused in [
            "",
            "main = \"\"",
            "main = \"../main.js\"",
            "main = \"/main.js\"",
            "main = \"main.js\"\nrun = [\"x\"]",
            "main = \"main.js\"\nsites = [\"https://example.com\"]",
            "main = \"main.js\"\nsites = [\"*\"]",
            "main = \"main.js\"\nsites = [\"localhost\"]",
        ] {
            assert!(read_with(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_script_opens_only_web_addresses() {
        let mut plugin = Plugin {
            id: "x".into(),
            dir: PathBuf::new(),
            name: "X".into(),
            description: None,
            keyword: "x".into(),
            also: Vec::new(),
            icon: None,
            picture: None,
            author: None,
            version: 0,
            from_store: false,
            run: Program::Script(Script {
                main: "main.js".into(),
                sites: Vec::new(),
                delay: Duration::ZERO,
            }),
        };
        let row = |plugin: &Plugin, target: &str| {
            let item = PluginItem {
                title: "Open".into(),
                subtitle: None,
                icon: None,
                action: Some(PluginAction::Open {
                    target: target.into(),
                }),
            };
            to_item(plugin, 0, item).action
        };
        let web = "https://example.com/a";
        assert_eq!(row(&plugin, web), Action::Open(web.into()));
        let others = [
            r"C:\Windows\System32\cmd.exe",
            "/bin/sh",
            "file:///bin/sh",
            "ms-msdt:/id",
            r"\\server\share\a.exe",
            " https://example.com",
        ];
        for target in others {
            assert!(matches!(row(&plugin, target), Action::Copy(_)), "{target}");
        }
        // A program of your own can open anything already.
        plugin.run = Program::Command(vec!["x".into()]);
        assert_eq!(row(&plugin, "/bin/sh"), Action::Open("/bin/sh".into()));
    }

    #[test]
    fn a_new_folder_has_the_example() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("extensions");
        ensure_dir(&folder).unwrap();
        let (plugins, problems) = discover(&folder);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(plugins[0].keyword, "hi");
        let Program::Script(script) = &plugins[0].run else {
            panic!("a script")
        };
        assert!(folder.join("hello").join(&script.main).is_file());
    }

    #[test]
    fn speaks_json_lines() {
        let request = Request::Search {
            id: 1,
            query: "wor".into(),
        };
        assert_eq!(
            encode(&request),
            "{\"type\":\"search\",\"id\":1,\"query\":\"wor\"}\n"
        );
        let reply = parse_reply(
            r#"{"type":"items","id":1,"items":[
                {"title":"World","subtitle":"s","action":{"type":"copy","text":"Hello"}},
                {"title":"More","action":{"type":"run","id":"more"}},
                {"title":"Plain"}]}"#
                .replace('\n', "")
                .as_str(),
        )
        .unwrap();
        assert_eq!(reply.id(), 1);
        let Reply::Items { items, .. } = reply else {
            panic!("items")
        };
        let plugin = Plugin {
            id: "hello".into(),
            dir: PathBuf::new(),
            name: "Hello".into(),
            description: None,
            keyword: "hi".into(),
            also: Vec::new(),
            icon: None,
            picture: None,
            author: None,
            version: 0,
            from_store: false,
            run: Program::Command(vec!["x".into()]),
        };
        let rows: Vec<Item> = items
            .into_iter()
            .enumerate()
            .map(|(i, item)| to_item(&plugin, i, item))
            .collect();
        assert_eq!(rows[0].action, Action::Copy("Hello".into()));
        assert_eq!(
            rows[1].action,
            Action::Plugin {
                plugin: "hello".into(),
                action: "more".into()
            }
        );
        assert_eq!(rows[2].action, Action::Copy("Plain".into()));
        assert_eq!(
            parse_reply(r#"{"type":"close","id":3}"#),
            Some(Reply::Close { id: 3 })
        );
        assert_eq!(parse_reply("not json"), None);
    }
}
