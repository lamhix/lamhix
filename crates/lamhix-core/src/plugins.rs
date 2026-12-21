//! Extensions you install: a folder with an `extension.toml` and a program in any language,
//! which Lamhix runs while you use it and talks to in JSON lines. (The built-in ones you
//! only switch on, like prayer times, are in [`crate::extensions`].) `docs/extensions.md`
//! is the guide for people writing one.
//!
//! ```toml
//! name = "Hello"                     # shown in Lamhix
//! description = "Greets you"         # optional
//! keyword = "hi"                     # typing "hi " opens it
//! icon = "👋"                         # optional emoji
//! run = ["python3", "main.py"]       # started in the extension's folder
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

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

/// An installed extension, from its folder's `extension.toml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plugin {
    /// The folder's name.
    pub id: String,
    pub dir: PathBuf,
    pub name: String,
    pub description: Option<String>,
    pub keyword: String,
    pub icon: Option<String>,
    /// Program and arguments for this system.
    pub run: Vec<String>,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    description: Option<String>,
    keyword: String,
    icon: Option<String>,
    run: Option<Vec<String>>,
    run_windows: Option<Vec<String>>,
    run_macos: Option<Vec<String>>,
    run_linux: Option<Vec<String>>,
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
    ("main.py", include_str!("plugins/hello/main.py")),
    ("main.ps1", include_str!("plugins/hello/main.ps1")),
];

/// Make the folder, with the example extension in it the first time.
pub fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    let hello = dir.join("hello");
    std::fs::create_dir_all(&hello)?;
    for (name, text) in EXAMPLE {
        // A byte-order mark lets Windows PowerShell read the emoji.
        let bytes = if name.ends_with(".ps1") {
            [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat()
        } else {
            text.as_bytes().to_vec()
        };
        std::fs::write(hello.join(name), bytes)?;
    }
    Ok(())
}

/// Read one extension's folder.
pub fn read(dir: &Path) -> anyhow::Result<Plugin> {
    let text = std::fs::read_to_string(dir.join("extension.toml"))?;
    let manifest: Manifest = toml::from_str(&text)?;
    let specific = if cfg!(windows) {
        manifest.run_windows
    } else if cfg!(target_os = "macos") {
        manifest.run_macos
    } else {
        manifest.run_linux
    };
    let run = specific
        .or(manifest.run)
        .filter(|run| !run.is_empty())
        .ok_or_else(|| anyhow::anyhow!("no `run` for this system"))?;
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
        icon: manifest.icon,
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
    let plugin = plugins.iter().find(|p| p.keyword == word.to_lowercase())?;
    Some((plugin, rest.trim_start()))
}

/// Rows that open extensions, for a normal search: those whose name or keyword starts
/// with what was typed.
pub fn entries(query: &str, plugins: &[Plugin]) -> Vec<Item> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    plugins
        .iter()
        .filter(|p| p.keyword.starts_with(&q) || p.name.to_lowercase().starts_with(&q))
        .map(|p| {
            let subtitle = match &p.description {
                Some(description) => format!("{description}. Or type {} and a space", p.keyword),
                None => format!("Type {} and a space", p.keyword),
            };
            Item::new(
                format!("plugin:{}", p.id),
                &p.name,
                Action::SetQuery(format!("{} ", p.keyword)),
            )
            .subtitle(subtitle)
            .kind("Extension")
            .glyph(Glyph::Text(p.icon.clone().unwrap_or_else(|| "◆".into())))
        })
        .collect()
}

/// A request to an extension.
#[derive(Debug, Clone, PartialEq, Serialize)]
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
        .glyph(Glyph::Text(
            item.icon
                .or_else(|| plugin.icon.clone())
                .unwrap_or_else(|| "◆".into()),
        ));
    if let Some(subtitle) = item.subtitle {
        row = row.subtitle(subtitle);
    }
    row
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
        assert_eq!(hello.run[0], program);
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

        let rows = entries("hel", &plugins);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].action, Action::SetQuery("hi ".into()));
    }

    #[test]
    fn a_new_folder_has_the_example() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("extensions");
        ensure_dir(&folder).unwrap();
        let (plugins, problems) = discover(&folder);
        assert!(problems.is_empty(), "{problems:?}");
        assert_eq!(plugins[0].keyword, "hi");
        assert!(
            folder
                .join("hello")
                .join(plugins[0].run.last().unwrap())
                .is_file()
        );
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
            icon: None,
            run: vec!["x".into()],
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
