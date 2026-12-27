//! Keys and sign-ins, kept where the system keeps passwords: the Secret Service on Linux
//! (GNOME Keyring, KWallet), the Keychain on macOS, the Credential Manager on Windows.
//! A Linux desktop without one gets a file that only its user can read.

use gpui::{App, Task};

/// The name of an entry. A copy started for tests has its own.
fn entry(name: &str) -> String {
    let instance = lamhix_core::data_dir()
        .and_then(|dir| Some(dir.file_name()?.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "lamhix".into());
    format!("{instance}-{name}")
}

#[cfg(target_os = "linux")]
fn file(name: &str) -> Option<std::path::PathBuf> {
    Some(lamhix_core::data_dir()?.join("secrets").join(name))
}

pub fn read(name: &'static str, cx: &App) -> Task<Option<String>> {
    let kept = cx.read_credentials(&entry(name));
    cx.background_executor().spawn(async move {
        #[cfg(target_os = "linux")]
        if let Some(text) = file(name).and_then(|file| std::fs::read_to_string(file).ok()) {
            return Some(text);
        }
        match kept.await {
            Ok(kept) => String::from_utf8(kept?.1).ok(),
            Err(err) => {
                log::info!("nowhere to read {name} from: {err:#}");
                None
            }
        }
    })
}

/// Keep `text`, in place of what was there.
pub fn write(name: &'static str, text: String, cx: &App) -> Task<anyhow::Result<()>> {
    let kept = cx.write_credentials(&entry(name), "lamhix", text.as_bytes());
    #[cfg(target_os = "linux")]
    if let Some(file) = file(name) {
        return cx.background_executor().spawn(async move {
            // One in the file already stays there: it is read first.
            if !file.exists() && kept.await.is_ok() {
                return Ok(());
            }
            log::info!("{name} is kept in {}", file.display());
            write_file(&file, &text)
        });
    }
    kept
}

pub fn remove(name: &'static str, cx: &App) -> Task<()> {
    let removed = cx.delete_credentials(&entry(name));
    cx.background_executor().spawn(async move {
        #[cfg(target_os = "linux")]
        if let Some(file) = file(name) {
            let _ = std::fs::remove_file(file);
        }
        if let Err(err) = removed.await {
            log::info!("could not remove {name}: {err:#}");
        }
    })
}

/// Nobody else may read it, not even while it is being written.
#[cfg(target_os = "linux")]
fn write_file(path: &std::path::Path, text: &str) -> anyhow::Result<()> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    if let Some(dir) = path.parent() {
        lamhix_core::make_private(dir)?;
    }
    let new = path.with_extension("new");
    let _ = std::fs::remove_file(&new);
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    std::fs::rename(&new, path)?;
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn a_file_only_its_user_reads() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("secrets").join("key");
        for text in ["one", "two"] {
            write_file(&path, text).unwrap();
            assert_eq!(std::fs::read_to_string(&path).unwrap(), text);
        }
        let mode = |path: &std::path::Path| path.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&path), mode(path.parent().unwrap())), (0o600, 0o700));
    }
}
