//! Links that open Lamhix: `lamhix://store/weather` shows that extension in the store, for
//! the Install button on its page. A link only fills in a search. Any website can have one,
//! so what it leads to waits for Enter.
//!
//! The system has to know whose links these are: on macOS `Info.plist` says so, on Linux
//! `lamhix.desktop` and `install.sh`, on Windows the installer, and [`register`] for a copy
//! that came another way.

/// The search the link stands for; `None` when it is no link of Lamhix's.
pub fn search_for(link: &str) -> Option<String> {
    let rest = link
        .get(..SCHEME.len())
        .filter(|scheme| scheme.eq_ignore_ascii_case(SCHEME))
        .map(|_| &link[SCHEME.len()..])?;
    let id = rest
        .trim_matches('/')
        .strip_prefix("store")
        .and_then(|rest| rest.strip_prefix('/'))
        .filter(|id| id.len() <= 40)
        .filter(|id| id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    // Of one it doesn't know, from a later Lamhix maybe, the store at least.
    Some(format!(
        "{}{}",
        lamhix_core::store::PREFIX,
        id.unwrap_or("")
    ))
}

const SCHEME: &str = "lamhix:";

/// Take these links, unless a Lamhix that is still there does already.
#[cfg(target_os = "windows")]
pub fn register() {
    use std::path::Path;

    // Not one that is being worked on or tested.
    if cfg!(debug_assertions) || std::env::var_os("LAMHIX_INSTANCE").is_some_and(|i| !i.is_empty())
    {
        return;
    }
    let taken = windows_impl::command().is_some_and(|command| {
        let exe = command.trim_start_matches('"').split('"').next();
        exe.is_some_and(|exe| Path::new(exe).is_file())
    });
    if taken {
        return;
    }
    match windows_impl::register() {
        Ok(()) => log::info!("lamhix:// links open this copy"),
        Err(err) => log::warn!("lamhix:// links: {err:#}"),
    }
}

#[cfg(not(target_os = "windows"))]
pub fn register() {}

#[cfg(target_os = "windows")]
mod windows_impl {
    use anyhow::Context as _;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegGetValueW, RegSetKeyValueW,
    };
    use windows::core::{PCWSTR, w};

    const KEY: PCWSTR = w!(r"Software\Classes\lamhix");
    const COMMAND: PCWSTR = w!(r"Software\Classes\lamhix\shell\open\command");

    /// What Windows runs for a link now.
    pub fn command() -> Option<String> {
        let mut text = [0u16; 1024];
        let mut bytes = size_of_val(&text) as u32;
        // SAFETY: `bytes` is the size of `text`, which outlives the call.
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                COMMAND,
                None,
                RRF_RT_REG_SZ,
                None,
                Some(text.as_mut_ptr().cast()),
                Some(&mut bytes),
            )
        };
        read.is_ok().then(|| {
            let end = text.iter().position(|&c| c == 0).unwrap_or(text.len());
            String::from_utf16_lossy(&text[..end])
        })
    }

    pub fn register() -> anyhow::Result<()> {
        let exe = std::env::current_exe().context("finding lamhix.exe")?;
        set(KEY, None, "URL:Lamhix")?;
        set(KEY, Some(w!("URL Protocol")), "")?;
        set(COMMAND, None, &format!("\"{}\" \"%1\"", exe.display()))
    }

    fn set(key: PCWSTR, name: Option<PCWSTR>, value: &str) -> anyhow::Result<()> {
        let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
        // SAFETY: the length is that of `wide`, which outlives the call.
        let result = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key,
                name.unwrap_or(PCWSTR::null()),
                REG_SZ.0,
                Some(wide.as_ptr().cast()),
                (wide.len() * 2) as u32,
            )
        };
        result.ok().context("writing to the registry")
    }
}

#[cfg(test)]
mod tests {
    use super::search_for;

    #[test]
    fn a_link_is_only_a_search_in_the_store() {
        let search = |link| search_for(link).unwrap();
        assert_eq!(search("lamhix://store/weather"), "store weather");
        assert_eq!(search("LAMHIX://store/weather/"), "store weather");
        assert_eq!(search("lamhix://store"), "store ");
        for odd in [
            "lamhix:",
            "lamhix://run/shutdown",
            "lamhix://store/../../x",
            "lamhix://store/a%20b",
            "lamhix://store/weather\nquit",
            "lamhix://store/weather --hidden",
            "lamhix://storeweather",
        ] {
            assert_eq!(search(odd), "store ", "{odd}");
        }
        for other in ["", "store", "https://lamhix.com", "lamhi", "é"] {
            assert_eq!(search_for(other), None, "{other}");
        }
    }
}
