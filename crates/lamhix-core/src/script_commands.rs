//! Script commands: a script in the scripts folder (next to settings.toml) becomes a
//! command, in any language the computer can run. A few comment lines at its top say how
//! it shows up:
//!
//! ```text
//! # @lamhix.title Say Hello              required: the command's name
//! # @lamhix.description Greets someone   shown under the title
//! # @lamhix.icon 👋                       an emoji
//! # @lamhix.argument Name                 it takes text typed after its name
//! # @lamhix.output show                   silent (default), show, copy or paste
//! # @lamhix.keywords hi, greet            more names to find it by
//! ```
//!
//! Any comment style works (`#`, `//`, `--`, `::`, `REM`, `'`). Files without a title are
//! left out, so helpers can sit in the same folder.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// What happens to what the script prints.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Output {
    /// Run it and close the launcher; only a failure is reported.
    Silent,
    /// Show each printed line as a row in the launcher (Enter copies one).
    Show,
    /// Put the output on the clipboard.
    Copy,
    /// Paste the output where you were typing.
    Paste,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScriptCommand {
    pub path: PathBuf,
    pub title: String,
    pub description: Option<String>,
    pub icon: Option<String>,
    /// Placeholder for the text typed after the name, if it takes one.
    pub argument: Option<String>,
    pub output: Output,
    pub keywords: Vec<String>,
}

/// One run of a script, as the launcher's action for its row.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub path: PathBuf,
    pub title: String,
    pub argument: Option<String>,
    pub output: Output,
}

impl ScriptCommand {
    pub fn id(&self) -> String {
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        format!("script:{name}")
    }

    /// What to type before the argument: the first keyword, else the title in lowercase.
    pub fn trigger(&self) -> String {
        self.keywords
            .first()
            .cloned()
            .unwrap_or_else(|| self.title.to_lowercase())
    }

    pub fn run(&self, argument: Option<String>) -> Action {
        Action::Script(Run {
            path: self.path.clone(),
            title: self.title.clone(),
            argument,
            output: self.output,
        })
    }

    fn glyph(&self) -> Glyph {
        Glyph::Text(self.icon.clone().unwrap_or_else(|| "›_".into()))
    }

    fn subtitle(&self) -> String {
        let file = self.path.file_name().unwrap_or_default().to_string_lossy();
        match &self.description {
            Some(description) => format!("{description} · {file}"),
            None => format!("Script command · {file}"),
        }
    }
}

/// Read the commands described in one script's first lines; `None` without a title.
pub fn parse(path: &Path, text: &str) -> Option<ScriptCommand> {
    let mut command = ScriptCommand {
        path: path.to_path_buf(),
        title: String::new(),
        description: None,
        icon: None,
        argument: None,
        output: Output::Silent,
        keywords: Vec::new(),
    };
    for line in text.trim_start_matches('\u{feff}').lines().take(40) {
        let Some((key, value)) = line
            .split_once("@lamhix.")
            .and_then(|(_, rest)| rest.split_once(char::is_whitespace))
        else {
            continue;
        };
        let value = value.trim().to_string();
        if value.is_empty() {
            continue;
        }
        match key {
            "title" => command.title = value,
            "description" => command.description = Some(value),
            "icon" => command.icon = Some(value),
            "argument" => command.argument = Some(value),
            "keywords" => {
                command.keywords = value
                    .split(',')
                    .map(|k| k.trim().to_lowercase())
                    .filter(|k| !k.is_empty())
                    .collect()
            }
            "output" => {
                command.output = match value.to_lowercase().as_str() {
                    "show" | "inline" | "full" => Output::Show,
                    "copy" | "clipboard" => Output::Copy,
                    "paste" => Output::Paste,
                    _ => Output::Silent,
                }
            }
            _ => {}
        }
    }
    (!command.title.is_empty()).then_some(command)
}

/// The scripts folder for a settings file: `scripts` beside it.
pub fn dir_for(settings: &Path) -> Option<PathBuf> {
    settings.parent().map(|dir| dir.join("scripts"))
}

/// Names and change times of the folder's files: when it differs, read it again.
pub fn signature(dir: &Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_file()))
        .map(|entry| {
            let modified = entry.metadata().and_then(|m| m.modified()).ok();
            (entry.path(), modified)
        })
        .collect();
    files.sort();
    files
}

/// Every script command in `dir`, by title.
pub fn load(dir: &Path) -> Vec<ScriptCommand> {
    let mut commands: Vec<ScriptCommand> = signature(dir)
        .into_iter()
        .filter(|(path, _)| runner(path, None).is_some())
        .filter_map(|(path, _)| {
            // Only the start is needed; a big binary is skipped by the size check.
            let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if size > 1_000_000 {
                return None;
            }
            let text = String::from_utf8_lossy(&std::fs::read(&path).ok()?).into_owned();
            parse(&path, &text)
        })
        .collect();
    commands.sort_by_key(|c| c.title.to_lowercase());
    commands
}

/// Set to the user's text for a script that takes one.
pub const ARGUMENT: &str = "LAMHIX_ARGUMENT";

/// The program that runs a script, by its extension, and all its arguments: the user's text
/// comes last, and is never read as code. `None` for files this system can't run.
pub fn runner(path: &Path, argument: Option<&str>) -> Option<(String, Vec<String>)> {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let file = path.to_string_lossy().into_owned();
    let with = |program: &str, before: &[&str]| {
        let mut args: Vec<String> = before.iter().map(|a| a.to_string()).collect();
        args.push(file.clone());
        args.extend(argument.map(Into::into));
        Some((program.to_string(), args))
    };
    match ext.as_str() {
        "ps1" if cfg!(windows) => {
            // Print UTF-8, so Arabic and emoji come through, then run the file. PowerShell
            // would run what follows `-Command` as code, so the text comes from the variable.
            let text = argument.map(|_| format!(" $env:{ARGUMENT}"));
            Some((
                "powershell".into(),
                vec![
                    "-NoProfile".into(),
                    "-ExecutionPolicy".into(),
                    "Bypass".into(),
                    "-Command".into(),
                    format!(
                        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; & '{}'{}",
                        file.replace('\'', "''"),
                        text.unwrap_or_default()
                    ),
                ],
            ))
        }
        "ps1" => with("pwsh", &["-NoProfile", "-File"]),
        // Started by itself, so that the standard library quotes the text for cmd. It can't
        // have lines there.
        "bat" | "cmd" if cfg!(windows) => {
            let text = argument.map(|text| text.replace(['\r', '\n'], " "));
            Some((file, text.into_iter().collect()))
        }
        "py" => with(if cfg!(windows) { "python" } else { "python3" }, &[]),
        "js" | "mjs" => with("node", &[]),
        "rb" => with("ruby", &[]),
        "sh" | "bash" if cfg!(unix) => with("bash", &[]),
        "zsh" if cfg!(unix) => with("zsh", &[]),
        "exe" if cfg!(windows) => Some((file, argument.map(Into::into).into_iter().collect())),
        "" if cfg!(unix) && is_executable(path) => {
            Some((file, argument.map(Into::into).into_iter().collect()))
        }
        _ => None,
    }
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

/// A script that takes an argument, called by name with text after it ("greet Sam"):
/// a row that runs it with that text, shown first.
pub fn with_argument(query: &str, commands: &[ScriptCommand]) -> Vec<Item> {
    let lower = query.trim_start().to_lowercase();
    commands
        .iter()
        .filter(|c| c.argument.is_some())
        .filter_map(|command| {
            let names = std::iter::once(command.title.to_lowercase())
                .chain(command.keywords.iter().cloned());
            let argument = names
                .filter_map(|name| {
                    let rest = lower.strip_prefix(&name)?.strip_prefix(' ')?;
                    // The original text, not lowercased.
                    let start = query.trim_start().len() - rest.len();
                    Some(query.trim_start()[start..].trim().to_string())
                })
                .find(|rest| !rest.is_empty())?;
            Some(
                Item::new(
                    command.id(),
                    format!("{}: {argument}", command.title),
                    command.run(Some(argument)),
                )
                .subtitle(command.subtitle())
                .kind("Script")
                .glyph(command.glyph()),
            )
        })
        .collect()
}

/// Commands whose title or keywords match, scored like apps. One that takes an argument
/// fills in its name, ready for the text.
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    commands: &[ScriptCommand],
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    commands
        .iter()
        .filter_map(|command| {
            let id = command.id();
            let texts = std::iter::once(command.title.as_str())
                .chain(command.keywords.iter().map(String::as_str));
            let score = searcher.score(query, texts, &id, frecency, now)?;
            Some((entry(command), score))
        })
        .collect()
}

/// The command's row: runs it, or gets ready for its argument.
pub fn entry(command: &ScriptCommand) -> Item {
    let (action, subtitle) = match &command.argument {
        Some(argument) => (
            Action::SetQuery(format!("{} ", command.trigger())),
            format!("Type {} after its name · {}", argument, command.subtitle()),
        ),
        None => (command.run(None), command.subtitle()),
    };
    Item::new(command.id(), &command.title, action)
        .subtitle(subtitle)
        .kind("Script")
        .glyph(command.glyph())
        .highlighted()
}

/// Example scripts written to a new scripts folder, so there is something to copy.
pub fn examples() -> Vec<(&'static str, &'static str)> {
    if cfg!(windows) {
        vec![
            (
                "say-hello.ps1",
                "# @lamhix.title Say Hello\r\n\
                 # @lamhix.description An example: type its name, a space and a name\r\n\
                 # @lamhix.icon 👋\r\n\
                 # @lamhix.argument Name\r\n\
                 # @lamhix.output show\r\n\
                 # @lamhix.keywords hello\r\n\
                 param([string]$Name = \"there\")\r\n\
                 \"Hello, $Name!\"\r\n\
                 \"It is $(Get-Date -Format 'HH:mm') on $env:COMPUTERNAME.\"\r\n",
            ),
            (
                "my-ip.ps1",
                "# @lamhix.title Copy My IP Address\r\n\
                 # @lamhix.description An example: copies this computer's local address\r\n\
                 # @lamhix.icon 🌐\r\n\
                 # @lamhix.output copy\r\n\
                 # @lamhix.keywords ip\r\n\
                 (Get-NetIPAddress -AddressFamily IPv4 | Where-Object { $_.InterfaceAlias -notlike '*Loopback*' } | Select-Object -First 1).IPAddress\r\n",
            ),
        ]
    } else {
        vec![
            (
                "say-hello.sh",
                "#!/usr/bin/env bash\n\
                 # @lamhix.title Say Hello\n\
                 # @lamhix.description An example: type its name, a space and a name\n\
                 # @lamhix.icon 👋\n\
                 # @lamhix.argument Name\n\
                 # @lamhix.output show\n\
                 # @lamhix.keywords hello\n\
                 echo \"Hello, ${1:-there}!\"\n\
                 echo \"It is $(date +%H:%M) on $(hostname).\"\n",
            ),
            (
                "my-ip.sh",
                "#!/usr/bin/env bash\n\
                 # @lamhix.title Copy My IP Address\n\
                 # @lamhix.description An example: copies this computer's local address\n\
                 # @lamhix.icon 🌐\n\
                 # @lamhix.output copy\n\
                 # @lamhix.keywords ip\n\
                 if command -v ipconfig >/dev/null && [ \"$(uname)\" = Darwin ]; then\n\
                 \x20   ipconfig getifaddr en0\n\
                 else\n\
                 \x20   hostname -I | awk '{print $1}'\n\
                 fi\n",
            ),
        ]
    }
}

/// Make the scripts folder with the examples if it doesn't exist yet.
pub fn ensure_dir(dir: &Path) -> std::io::Result<()> {
    if dir.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(dir)?;
    for (name, text) in examples() {
        let path = dir.join(name);
        // A byte-order mark lets Windows PowerShell read the emoji in the comments.
        let bytes = if name.ends_with(".ps1") {
            [&[0xEF, 0xBB, 0xBF][..], text.as_bytes()].concat()
        } else {
            text.as_bytes().to_vec()
        };
        std::fs::write(&path, bytes)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO: &str = "\u{feff}#!/usr/bin/env bash\n\
        # @lamhix.title Say Hello\n\
        # @lamhix.icon 👋\n\
        # @lamhix.argument Name\n\
        # @lamhix.output show\n\
        # @lamhix.keywords Greet, hi\n\
        echo hi\n";

    #[test]
    fn reads_the_header_in_any_comment_style() {
        let c = parse(Path::new("/s/hello.sh"), HELLO).expect("a command");
        assert_eq!(c.title, "Say Hello");
        assert_eq!(c.icon.as_deref(), Some("👋"));
        assert_eq!(c.argument.as_deref(), Some("Name"));
        assert_eq!(c.output, Output::Show);
        assert_eq!(c.keywords, ["greet", "hi"]);
        assert_eq!(c.trigger(), "greet");
        let bat = parse(
            Path::new("x.bat"),
            "REM @lamhix.title Clean Up\r\n:: @lamhix.output copy\r\n",
        )
        .unwrap();
        assert_eq!((bat.title.as_str(), bat.output), ("Clean Up", Output::Copy));
        assert!(parse(Path::new("helper.sh"), "echo no header\n").is_none());
    }

    #[test]
    fn name_then_text_runs_with_that_text() {
        let c = parse(Path::new("/s/hello.sh"), HELLO).unwrap();
        let rows = with_argument("greet Sam Smith", std::slice::from_ref(&c));
        assert_eq!(rows[0].title, "Say Hello: Sam Smith");
        match &rows[0].action {
            Action::Script(run) => assert_eq!(run.argument.as_deref(), Some("Sam Smith")),
            other => panic!("{other:?}"),
        }
        assert!(with_argument("greet", std::slice::from_ref(&c)).is_empty());
        assert!(with_argument("greeting x", std::slice::from_ref(&c)).is_empty());
        assert_eq!(
            with_argument("Say Hello Sam", &[c])[0].title,
            "Say Hello: Sam"
        );
    }

    #[test]
    fn found_by_title_and_one_with_an_argument_fills_in_its_name() {
        let c = parse(Path::new("/s/hello.sh"), HELLO).unwrap();
        let rows = matching(
            &mut Searcher::default(),
            "say hel",
            &[c],
            &Frecency::default(),
            0,
        );
        assert_eq!(rows[0].0.title, "Say Hello");
        assert_eq!(rows[0].0.action, Action::SetQuery("greet ".into()));
    }

    /// Text with quotes, several lines and what a shell would run reaches the script whole,
    /// and nothing in it runs.
    #[test]
    fn the_text_is_never_run() {
        let dir = tempfile::tempdir().unwrap();
        let run = |name: &str, script: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, script).unwrap();
            let (program, args) = runner(&path, Some(text)).unwrap();
            let output = std::process::Command::new(program)
                .args(args)
                .env(ARGUMENT, text)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).replace("\r\n", "\n")
        };
        let text = "Sam's list; echo one\necho two & echo three $(echo four)";
        if cfg!(windows) {
            let ps1 = "param([string]$Name)\n[Console]::Out.Write(\"<$Name>\")";
            assert_eq!(run("a b's.ps1", ps1, text), format!("<{text}>"));
            let bat = run("c d.bat", "@echo off\r\necho ^<%1^>\r\n", text);
            assert_eq!(bat.lines().count(), 1, "{bat}");
        } else {
            let sh = "printf '<%s>' \"$1\"";
            assert_eq!(run("a b's.sh", sh, text), format!("<{text}>"));
        }
    }

    #[test]
    fn new_folder_gets_examples_that_load() {
        let dir = tempfile::tempdir().unwrap();
        let scripts = dir.path().join("scripts");
        ensure_dir(&scripts).unwrap();
        let loaded = load(&scripts);
        let titles: Vec<_> = loaded.iter().map(|c| c.title.as_str()).collect();
        assert_eq!(titles, ["Copy My IP Address", "Say Hello"]);
        assert_eq!(loaded[1].icon.as_deref(), Some("👋"));
    }
}
