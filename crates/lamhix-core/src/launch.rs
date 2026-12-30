use std::process::{Command, Stdio};

use anyhow::Context as _;

use crate::Start as _;
use crate::apps::{AppEntry, Launch};

pub fn launch(app: &AppEntry) -> anyhow::Result<()> {
    match &app.launch {
        Launch::Open(path) => {
            open::that_detached(path).with_context(|| format!("opening {}", path.display()))
        }
        Launch::Exec { command, terminal } => {
            let line = if *terminal {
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
                .start()
                .with_context(|| format!("running `{line}`"))?;
            Ok(())
        }
    }
}

pub fn launch_on(app: &AppEntry, folder: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg("-a").arg(&app.id);
        command
    };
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
        .start()
        .with_context(|| format!("starting {} on {folder}", app.name))?;
    Ok(())
}

pub fn open_target(target: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    if std::path::Path::new(target).is_dir() {
        Command::new("explorer")
            .arg(target)
            .start()
            .with_context(|| format!("running explorer {target}"))?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    if target.len() > 2000
        && target.starts_with("http")
        && let Some(browser) = browser()
    {
        Command::new(&browser)
            .arg(target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .start()
            .with_context(|| format!("running {}", browser.display()))?;
        return Ok(());
    }
    open::that_detached(target).with_context(|| format!("opening {target}"))
}

#[cfg(target_os = "windows")]
fn browser() -> Option<std::path::PathBuf> {
    use windows::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW};
    use windows::core::{PWSTR, w};
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: `path` and `len` outlive the call, which writes at most `len` characters.
    unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_EXECUTABLE,
            w!("https"),
            w!("open"),
            Some(PWSTR(path.as_mut_ptr())),
            &mut len,
        )
        .ok()
        .ok()?;
    }
    let path = String::from_utf16_lossy(&path[..(len as usize).saturating_sub(1)]);
    Some(std::path::PathBuf::from(path)).filter(|path| path.is_file())
}

pub fn reveal(path: &str) -> anyhow::Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(format!("/select,{path}"))
            .start()
            .context("running explorer")?;
        Ok(())
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", path])
            .start()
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

#[cfg(all(test, target_os = "windows"))]
mod tests {
    #[test]
    fn finds_the_default_browser() {
        let browser = super::browser().expect("Windows comes with one");
        assert_eq!(browser.extension().unwrap().to_ascii_lowercase(), "exe");
    }
}
