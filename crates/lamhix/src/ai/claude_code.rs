//! The `claude` program on this computer: where it is, installing it and signing in to it.
//!
//! Both are its own: Lamhix starts the installer from claude.ai and the program's sign-in,
//! which opens the browser, and never sees the account's secrets.

use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long the user has to finish in the browser.
const SIGN_IN_TIME: Duration = Duration::from_secs(10 * 60);

/// Where it is installed. An app started from the desktop doesn't get the PATH of a
/// terminal, so its usual places are looked at too.
pub fn find() -> Option<PathBuf> {
    let mut places: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|path| std::env::split_paths(&path).collect())
        .unwrap_or_default();
    if let Some(home) = dirs::home_dir() {
        places.extend(
            [
                ".local/bin",
                ".claude/local",
                ".npm-global/bin",
                ".bun/bin",
                "AppData/Roaming/npm",
            ]
            .map(|place| home.join(place)),
        );
    }
    if cfg!(unix) {
        places.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"].map(PathBuf::from));
    }
    let names: &[&str] = if cfg!(windows) {
        &["claude.exe", "claude.cmd"]
    } else {
        &["claude"]
    };
    places
        .iter()
        .flat_map(|place| names.iter().map(move |name| place.join(name)))
        .find(|file| file.is_file())
}

/// `program`, without a console window of its own.
pub fn quietly(program: &Path) -> Command {
    let mut command = Command::new(program);
    // Not in a project of the user's, whose notes it would read.
    command.current_dir(std::env::temp_dir());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Whether someone is signed in to `program`, and who when it says so.
pub fn account(program: &Path) -> Result<Option<String>, ()> {
    let mut command = quietly(program);
    command.args(["auth", "status"]).stderr(Stdio::null());
    let said = run(command, Duration::from_secs(15), &AtomicBool::new(false));
    read_account(&said.map(|(_, said)| said).unwrap_or_default())
}

/// Only a clear no counts: older versions can't say, and asking tells soon enough.
fn read_account(said: &str) -> Result<Option<String>, ()> {
    let said: Value = serde_json::from_str(said).unwrap_or_default();
    if said["loggedIn"] == false {
        return Err(());
    }
    Ok(said["email"].as_str().map(Into::into))
}

/// Run the installer its makers offer for this system.
pub fn install() -> Result<(), String> {
    let mut command = if cfg!(windows) {
        let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        let powershell = r"System32\WindowsPowerShell\v1.0\powershell.exe";
        let mut command = quietly(&Path::new(&system).join(powershell));
        command.args(["-NoProfile", "-NonInteractive", "-Command"]);
        command.arg("irm https://claude.ai/install.ps1 | iex");
        command
    } else {
        let mut command = quietly(Path::new("bash"));
        // All of it before any of it runs.
        command.arg("-c").arg(
            "from=https://claude.ai/install.sh
             if command -v curl >/dev/null; then script=$(curl -fsSL $from)
             else script=$(wget -qO- $from); fi && bash -c \"$script\"",
        );
        command
    };
    command.stderr(Stdio::null());
    let failed = "Claude Code could not be installed. Check your connection and try again.";
    let (worked, said) = run(
        command,
        Duration::from_secs(60 * 60),
        &AtomicBool::new(false),
    )
    .map_err(|err| {
        log::warn!("the installer of Claude Code did not start: {err}");
        failed.to_string()
    })?;
    if worked && find().is_some() {
        log::info!("Claude Code is installed");
        return Ok(());
    }
    log::warn!("Claude Code is not installed: {}", last_line(&said));
    Err(failed.into())
}

/// Let `claude` open the browser and wait until the user is done there.
pub fn sign_in(cancelled: &AtomicBool) -> Result<(), String> {
    let program = find().ok_or("Claude Code isn't installed on this computer.")?;
    let mut command = quietly(&program);
    command.args(["auth", "login"]).stderr(Stdio::null());
    let (worked, said) = run(command, SIGN_IN_TIME, cancelled).map_err(|err| {
        log::warn!("{}: {err}", program.display());
        "Claude Code could not be started.".to_string()
    })?;
    if worked {
        log::info!("signed in to Claude Code");
        return Ok(());
    }
    if cancelled.load(Ordering::Relaxed) {
        return Err(String::new());
    }
    // What it says holds the address of the sign-in: not for the log.
    log::warn!("not signed in to Claude Code");
    Err(match said.rsplit_once("Couldn't log in: ") {
        Some((_, why)) => why.trim().into(),
        None => "The sign-in was not finished. Try again.".into(),
    })
}

/// Run `command` to its end, for at most `time`: whether it worked, and what it said.
fn run(
    mut command: Command,
    time: Duration,
    cancelled: &AtomicBool,
) -> std::io::Result<(bool, String)> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()?;
    let reading = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut said = Vec::new();
            let _ = stdout.read_to_end(&mut said);
            String::from_utf8_lossy(&said).into_owned()
        })
    });
    let worked = wait(&mut child, time, cancelled)?;
    // A child of a stopped program may hold its output open.
    let said = match (worked, reading) {
        (Some(_), Some(reading)) => reading.join().unwrap_or_default(),
        _ => String::new(),
    };
    Ok((worked == Some(true), said))
}

/// `None` when it was stopped before its end.
fn wait(
    child: &mut Child,
    time: Duration,
    cancelled: &AtomicBool,
) -> std::io::Result<Option<bool>> {
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status.success()));
        }
        if cancelled.load(Ordering::Relaxed) || started.elapsed() > time {
            child.kill()?;
            child.wait()?;
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn last_line(said: &str) -> &str {
    let mut lines = said.lines().rev().map(str::trim);
    lines
        .find(|line| !line.is_empty())
        .unwrap_or("it said nothing")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_clear_no_is_signed_out() {
        assert_eq!(
            read_account(r#"{"loggedIn": false, "authMethod": "none"}"#),
            Err(())
        );
        let signed_in = r#"{"loggedIn": true, "email": "sam@example.com"}"#;
        assert_eq!(read_account(signed_in), Ok(Some("sam@example.com".into())));
        assert_eq!(read_account(r#"{"loggedIn": true}"#), Ok(None));
        assert_eq!(read_account("error: unknown command 'auth'"), Ok(None));
        assert_eq!(read_account(""), Ok(None));
    }

    #[test]
    fn a_program_is_waited_for_and_can_be_stopped() {
        let command = |line: &str| {
            let mut command = quietly(Path::new(if cfg!(windows) { "cmd" } else { "sh" }));
            command
                .arg(if cfg!(windows) { "/c" } else { "-c" })
                .arg(line);
            command
        };
        let never = AtomicBool::new(false);
        let minute = Duration::from_secs(60);
        let (worked, said) = run(command("echo done"), minute, &never).unwrap();
        assert_eq!((worked, last_line(&said)), (true, "done"));
        assert!(!run(command("exit 3"), minute, &never).unwrap().0);

        let slow = if cfg!(windows) {
            "ping -n 30 127.0.0.1"
        } else {
            "sleep 30"
        };
        let started = Instant::now();
        assert!(
            !run(command(slow), minute, &AtomicBool::new(true))
                .unwrap()
                .0
        );
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
