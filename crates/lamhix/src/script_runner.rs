//! Script commands (see `lamhix_core::script_commands`): the list from the scripts folder,
//! read again when the folder changes, and running one in the background.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::SystemTime;

use gpui::{App, AppContext as _, Global, Task};
use lamhix_core::script_commands::{self, Run, ScriptCommand};

struct Scripts {
    dir: Option<PathBuf>,
    signature: Vec<(PathBuf, Option<SystemTime>)>,
    commands: Vec<ScriptCommand>,
}
impl Global for Scripts {}

pub fn init(cx: &mut App) {
    let dir = crate::config::path(cx).and_then(|path| script_commands::dir_for(&path));
    cx.set_global(Scripts {
        dir,
        signature: Vec::new(),
        commands: Vec::new(),
    });
    reload_if_changed(cx);
}

/// Read the folder again if a script was added, removed or changed (checked on show).
pub fn reload_if_changed(cx: &mut App) {
    let state = cx.global::<Scripts>();
    let Some(dir) = state.dir.clone() else {
        return;
    };
    let signature = script_commands::signature(&dir);
    if signature == state.signature {
        return;
    }
    let commands = script_commands::load(&dir);
    if !commands.is_empty() || !state.commands.is_empty() {
        log::info!("{} script commands in {}", commands.len(), dir.display());
    }
    let state = cx.global_mut::<Scripts>();
    state.signature = signature;
    state.commands = commands;
}

pub fn list(cx: &App) -> &[ScriptCommand] {
    cx.try_global::<Scripts>()
        .map_or(&[], |state| state.commands.as_slice())
}

pub fn dir(cx: &App) -> Option<PathBuf> {
    cx.try_global::<Scripts>()
        .and_then(|state| state.dir.clone())
}

/// Make the folder (with examples, the first time) and open it.
pub fn open_dir(cx: &mut App) -> anyhow::Result<()> {
    let dir = dir(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    script_commands::ensure_dir(&dir)?;
    reload_if_changed(cx);
    lamhix_core::open_target(&dir.to_string_lossy())?;
    log::info!("opened {}", dir.display());
    Ok(())
}

/// What a script printed.
pub struct Finished {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Finished {
    /// The printed lines, without empty ones at the end.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = self
            .stdout
            .lines()
            .map(|l| l.trim_end().to_string())
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines
    }

    /// A one-line reason for a failure.
    pub fn error(&self) -> String {
        self.stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("it stopped with an error")
            .to_string()
    }
}

/// Run a script on a background thread: its folder as the working folder, the argument
/// after the file and in `LAMHIX_ARGUMENT`, no console window.
pub fn run(run: &Run, cx: &App) -> Task<Finished> {
    let run = run.clone();
    cx.background_spawn(async move {
        let failed = |stderr: String| Finished {
            ok: false,
            stdout: String::new(),
            stderr,
        };
        let Some((program, mut args)) = script_commands::runner(&run.path) else {
            return failed(format!("{} can't be run here", run.path.display()));
        };
        let argument = run.argument.clone().unwrap_or_default();
        if run.argument.is_some() {
            args.push(argument.clone());
        }
        let mut command = std::process::Command::new(&program);
        command
            .args(&args)
            .env("LAMHIX_ARGUMENT", &argument)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(dir) = run.path.parent() {
            command.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        match command.output() {
            Ok(output) => Finished {
                ok: output.status.success(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            },
            Err(err) => failed(format!("could not start {program}: {err}")),
        }
    })
}

/// A system notification, for scripts that run with the launcher closed.
pub fn notify(title: String, body: String) {
    std::thread::spawn(move || {
        if let Err(err) = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .appname("Lamhix")
            .show()
        {
            log::warn!("could not show the notification: {err}");
        }
    });
}
