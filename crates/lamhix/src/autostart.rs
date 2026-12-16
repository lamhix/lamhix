//! Start Lamhix at login. Off unless the user turns it on.
//!
//! Windows: a value under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` that starts
//! `lamhix --hidden`. Other platforms: not yet (launchd agent / XDG autostart planned).

#[cfg(target_os = "windows")]
pub use windows_impl::{is_enabled, set_enabled};

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
pub fn is_enabled() -> bool {
    false
}

#[cfg(not(target_os = "windows"))]
#[allow(dead_code)]
pub fn set_enabled(_enabled: bool) -> anyhow::Result<()> {
    anyhow::bail!("starting at login is not supported on this platform yet")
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
