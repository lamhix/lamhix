//! Start Lamhix at login. Off unless the user turns it on (tray menu on Windows,
//! `lamhix autostart on` anywhere).
//!
//! - Windows: a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//! - macOS: a LaunchAgent in `~/Library/LaunchAgents`.
//! - Linux: an XDG autostart entry in `~/.config/autostart`.
//!
//! Each starts `lamhix --hidden`.

#[cfg(target_os = "windows")]
pub use windows_impl::{is_enabled, set_enabled};

#[cfg(not(target_os = "windows"))]
pub use file_impl::{is_enabled, set_enabled};

/// The file that turns autostart on, on platforms where it is a file.
#[cfg(not(target_os = "windows"))]
mod file_impl {
    use std::path::PathBuf;

    use anyhow::Context as _;

    fn entry_path() -> Option<PathBuf> {
        if cfg!(target_os = "macos") {
            dirs::home_dir().map(|h| h.join("Library/LaunchAgents/com.lamhix.launcher.plist"))
        } else {
            dirs::config_dir().map(|c| c.join("autostart/lamhix.desktop"))
        }
    }

    fn entry_contents(exe: &str) -> String {
        if cfg!(target_os = "macos") {
            let exe = exe
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.lamhix.launcher</string>
    <key>ProgramArguments</key>
    <array>
        <string>{exe}</string>
        <string>--hidden</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#
            )
        } else {
            format!(
                "[Desktop Entry]\nType=Application\nName=Lamhix\nExec=\"{exe}\" --hidden\nX-GNOME-Autostart-enabled=true\n"
            )
        }
    }

    pub fn is_enabled() -> bool {
        entry_path().is_some_and(|p| p.exists())
    }

    pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        let path = entry_path().context("no home folder")?;
        if !enabled {
            if path.exists() {
                std::fs::remove_file(&path).with_context(|| format!("removing {path:?}"))?;
            }
            log::info!("autostart off");
            return Ok(());
        }
        let exe = std::env::current_exe().context("finding the lamhix binary")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, entry_contents(&exe.to_string_lossy()))
            .with_context(|| format!("writing {path:?}"))?;
        log::info!("autostart on: {path:?}");
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn entry_names_the_binary_and_starts_hidden() {
            let text = super::entry_contents("/opt/lamhix/bin/lamhix");
            assert!(text.contains("/opt/lamhix/bin/lamhix"));
            assert!(text.contains("--hidden"));
        }
    }
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use anyhow::Context as _;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::{HSTRING, w};

    const RUN_KEY: windows::core::PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
    const VALUE: windows::core::PCWSTR = w!("Lamhix");

    pub fn is_enabled() -> bool {
        unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                RRF_RT_REG_SZ,
                None,
                None,
                None,
            )
            .is_ok()
        }
    }

    pub fn set_enabled(enabled: bool) -> anyhow::Result<()> {
        if !enabled {
            let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, VALUE) };
            // Already absent is fine.
            if result.is_err() && is_enabled() {
                anyhow::bail!("could not remove the Run entry: {result:?}");
            }
            log::info!("autostart off");
            return Ok(());
        }
        let exe = std::env::current_exe().context("finding lamhix.exe")?;
        let command = format!("\"{}\" --hidden", exe.display());
        let wide: Vec<u16> = command.encode_utf16().chain(Some(0)).collect();
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                VALUE,
                REG_SZ.0,
                Some(wide.as_ptr() as *const _),
                (wide.len() * 2) as u32,
            )
        };
        result.ok().context("writing the Run entry")?;
        log::info!("autostart on: {}", HSTRING::from(command));
        Ok(())
    }
}
