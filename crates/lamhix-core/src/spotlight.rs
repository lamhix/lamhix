//! Cmd+Space on a Mac opens Spotlight until that is turned off in System Settings, and
//! macOS lets another app register the same keys without a word: they just never arrive. So
//! Lamhix has to look for itself.

/// Whether Cmd+Space opens Spotlight now. Takes a moment: not for the main thread.
pub fn has_cmd_space() -> bool {
    #[cfg(target_os = "macos")]
    return std::process::Command::new("/usr/bin/defaults")
        .args(["export", "com.apple.symbolichotkeys", "-"])
        .output()
        .is_ok_and(|out| out.status.success() && in_settings(&out.stdout));
    #[cfg(not(target_os = "macos"))]
    false
}

/// The same from the system's keyboard shortcuts, a property list. Those never changed are
/// not in it.
#[cfg(any(target_os = "macos", test))]
fn in_settings(shortcuts: &[u8]) -> bool {
    /// "Show Spotlight search".
    const SPOTLIGHT: &str = "64";
    /// The key code of Space, and the flag of Cmd alone.
    const CMD_SPACE: [i64; 2] = [49, 1 << 20];
    let Ok(all) = plist::Value::from_reader(std::io::Cursor::new(shortcuts)) else {
        return false;
    };
    let within = |value: &plist::Value, key: &str| value.as_dictionary()?.get(key).cloned();
    let Some(shortcut) =
        within(&all, "AppleSymbolicHotKeys").and_then(|all| within(&all, SPOTLIGHT))
    else {
        return true;
    };
    // Setup scripts leave numbers and texts where System Settings writes true and false.
    let number = |value: &plist::Value| {
        let text = || value.as_string()?.parse().ok();
        let flag = || value.as_boolean().map(i64::from);
        value.as_signed_integer().or_else(flag).or_else(text)
    };
    if within(&shortcut, "enabled").and_then(|on| number(&on)) == Some(0) {
        return false;
    }
    let keys = within(&shortcut, "value").and_then(|value| within(&value, "parameters"));
    match keys.as_ref().and_then(plist::Value::as_array) {
        Some(keys) => keys.iter().skip(1).filter_map(number).eq(CMD_SPACE),
        None => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(shortcut: &str) -> bool {
        in_settings(
            format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?><plist version=\"1.0\"><dict>\
                 <key>AppleSymbolicHotKeys</key><dict>{shortcut}</dict></dict></plist>"
            )
            .as_bytes(),
        )
    }

    fn spotlight(enabled: &str, key: u32, flags: u32) -> bool {
        with(&format!(
            "<key>64</key><dict><key>enabled</key>{enabled}<key>value</key><dict>\
             <key>parameters</key><array><integer>32</integer><integer>{key}</integer>\
             <integer>{flags}</integer></array><key>type</key><string>standard</string>\
             </dict></dict>"
        ))
    }

    #[test]
    fn spotlight_has_the_keys_until_they_are_turned_off() {
        // Never touched.
        assert!(with(""));
        assert!(with("<key>60</key><dict><key>enabled</key><false/></dict>"));
        assert!(spotlight("<true/>", 49, 1_048_576));
        assert!(spotlight("<integer>1</integer>", 49, 1_048_576));
        // Turned off, by hand or by a script.
        for off in ["<false/>", "<integer>0</integer>", "<string>0</string>"] {
            assert!(!spotlight(off, 49, 1_048_576), "{off}");
        }
        assert!(!with(
            "<key>64</key><dict><key>enabled</key><false/></dict>"
        ));
        // Option+Space, say.
        assert!(!spotlight("<true/>", 49, 524_288));
        assert!(!in_settings(b"not a list"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn this_mac_can_be_asked() {
        let out = std::process::Command::new("/usr/bin/defaults")
            .args(["export", "com.apple.symbolichotkeys", "-"])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert!(plist::Value::from_reader(std::io::Cursor::new(out.stdout)).is_ok());
    }
}
