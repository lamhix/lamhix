//! Starting an application, detached from the launcher.

use std::process::{Command, Stdio};

use anyhow::Context as _;

use crate::apps::{AppEntry, Launch};

pub fn launch(app: &AppEntry) -> anyhow::Result<()> {
    match &app.launch {
        Launch::Open(path) => {
            open::that_detached(path).with_context(|| format!("opening {}", path.display()))
        }
        Launch::Exec { command, terminal } => {
            let line = if *terminal {
                // Honour $TERMINAL, fall back to a common default.
                let term = std::env::var("TERMINAL").unwrap_or_else(|_| "xterm".into());
                format!("{term} -e {command}")
            } else {
                command.clone()
            };
            Command::new("sh")
                .arg("-c")
                .arg(&line)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .with_context(|| format!("running `{line}`"))?;
            Ok(())
        }
    }
}

/// Start an app on a folder: an editor on a project.
pub fn launch_on(app: &AppEntry, folder: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg("-a").arg(&app.id);
        command
    };
    // Without its program known, the app alone is the best there is.
    #[cfg(not(target_os = "macos"))]
    let mut command = match &app.program {
        Some(program) => Command::new(program),
        None => return launch(app),
    };
    command
        .arg(folder)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("starting {} on {folder}", app.name))?;
    Ok(())
}

/// Open a URL, file or folder with the system's default handler.
pub fn open_target(target: &str) -> anyhow::Result<()> {
    // On Windows the shell call the `open` crate makes for a folder can succeed without
    // showing anything; starting Explorer on it always opens a window.
    #[cfg(target_os = "windows")]
    if std::path::Path::new(target).is_dir() {
        Command::new("explorer")
            .arg(target)
            .spawn()
            .with_context(|| format!("running explorer {target}"))?;
        return Ok(());
    }
    open::that_detached(target).with_context(|| format!("opening {target}"))
}

/// Show `path` selected in the file manager (its folder, where selecting isn't possible).
pub fn reveal(path: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{path}"))
            .spawn()
            .context("running explorer")?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", path])
            .spawn()
            .context("running open -R")?;
        Ok(())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let folder = std::path::Path::new(path)
            .parent()
            .map_or(path.into(), |p| p.to_string_lossy().into_owned());
        open_target(&folder)
    }
}
