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

pub fn open_dir(cx: &mut App) -> anyhow::Result<()> {
    let dir = dir(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    script_commands::ensure_dir(&dir)?;
    reload_if_changed(cx);
    lamhix_core::open_target(&dir.to_string_lossy())?;
    log::info!("opened {}", dir.display());
    Ok(())
}

pub struct Finished {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
}

impl Finished {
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

    pub fn error(&self) -> String {
        self.stderr
            .lines()
            .map(str::trim)
            .find(|l| !l.is_empty())
            .unwrap_or("it stopped with an error")
            .to_string()
    }
}

pub fn run(run: &Run, cx: &App) -> Task<Finished> {
    let run = run.clone();
    cx.background_spawn(async move {
        let failed = |stderr: String| Finished {
            ok: false,
            stdout: String::new(),
            stderr,
        };
        let argument = run.argument.as_deref();
        let Some((program, args)) = script_commands::runner(&run.path, argument) else {
            return failed(format!("{} can't be run here", run.path.display()));
        };
        let mut command = std::process::Command::new(&program);
        command
            .args(&args)
            .env(script_commands::ARGUMENT, argument.unwrap_or_default())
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

pub fn notify(title: String, body: String) {
    crate::native::notify(title, body);
}
