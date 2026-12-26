//! Pages of the system's settings app: "wifi", "dark mode", "الصوت" open the right page.
//! Words in other languages come from the language files (see `lang.rs`).

use crate::apps::{AppEntry, Launch};
use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// One settings page and how to open it on each system. Empty: not available there.
pub struct Page {
    pub title: &'static str,
    /// Other words that find it, in English (other languages: `lang.rs`).
    pub keywords: &'static [&'static str],
    /// `ms-settings:` page.
    pub windows: &'static str,
    /// System Settings extension id (macOS 13+).
    pub macos: &'static str,
    /// `gnome-control-center` panel.
    pub gnome: &'static str,
    /// KDE `systemsettings` module.
    pub kde: &'static str,
}

const fn page(
    title: &'static str,
    keywords: &'static [&'static str],
    windows: &'static str,
    macos: &'static str,
    gnome: &'static str,
    kde: &'static str,
) -> Page {
    Page {
        title,
        keywords,
        windows,
        macos,
        gnome,
        kde,
    }
}

pub const PAGES: &[Page] = &[
    page(
        "Wi-Fi",
        &["wifi", "wireless"],
        "network-wifi",
        "com.apple.wifi-settings-extension",
        "wifi",
        "kcm_networkmanagement",
    ),
    page(
        "Network",
        &["network", "ethernet", "internet", "vpn", "proxy"],
        "network",
        "com.apple.Network-Settings.extension",
        "network",
        "kcm_networkmanagement",
    ),
    page(
        "Bluetooth",
        &["bluetooth"],
        "bluetooth",
        "com.apple.BluetoothSettings",
        "bluetooth",
        "kcm_bluetooth",
    ),
    page(
        "Display",
        &["display", "screen", "resolution", "monitor", "scale"],
        "display",
        "com.apple.Displays-Settings.extension",
        "display",
        "kcm_kscreen",
    ),
    page(
        "Night Light",
        &["night light", "night shift", "blue light"],
        "nightlight",
        "com.apple.Displays-Settings.extension",
        "display",
        "kcm_nightlight",
    ),
    page(
        "Sound",
        &["sound", "audio", "volume", "speakers", "microphone"],
        "sound",
        "com.apple.Sound-Settings.extension",
        "sound",
        "kcm_pulseaudio",
    ),
    page(
        "Appearance & Dark Mode",
        &["dark mode", "light mode", "theme", "colors", "accent"],
        "colors",
        "com.apple.Appearance-Settings.extension",
        "background",
        "kcm_lookandfeel",
    ),
    page(
        "Wallpaper",
        &["wallpaper", "background", "desktop background"],
        "personalization-background",
        "com.apple.Wallpaper-Settings.extension",
        "background",
        "kcm_wallpaper",
    ),
    page(
        "Notifications",
        &["notifications", "do not disturb", "focus"],
        "notifications",
        "com.apple.Notifications-Settings.extension",
        "notifications",
        "kcm_notifications",
    ),
    page(
        "Battery & Power",
        &["battery", "power", "sleep settings", "energy"],
        "batterysaver",
        "com.apple.Battery-Settings.extension",
        "power",
        "kcm_powerdevilprofilesconfig",
    ),
    page(
        "Storage",
        &["storage", "disk space"],
        "storagesense",
        "com.apple.settings.Storage",
        "",
        "",
    ),
    page(
        "Keyboard",
        &["keyboard", "input", "layouts"],
        "keyboard",
        "com.apple.Keyboard-Settings.extension",
        "keyboard",
        "kcm_keyboard",
    ),
    page(
        "Mouse & Trackpad",
        &["mouse", "trackpad", "touchpad"],
        "mousetouchpad",
        "com.apple.Trackpad-Settings.extension",
        "mouse",
        "kcm_mouse",
    ),
    page(
        "Language & Region",
        &["language", "region", "locale"],
        "regionlanguage",
        "com.apple.Localization-Settings.extension",
        "region",
        "kcm_regionandlang",
    ),
    page(
        "Date & Time",
        &["date", "time zone", "clock settings"],
        "dateandtime",
        "com.apple.Date-Time-Settings.extension",
        "datetime",
        "kcm_clock",
    ),
    page(
        "Apps & Uninstall",
        &["apps", "uninstall", "programs", "remove app"],
        "appsfeatures",
        "com.apple.settings.Storage",
        "applications",
        "",
    ),
    page(
        "Default Apps",
        &["default apps", "default browser"],
        "defaultapps",
        "com.apple.Desktop-Settings.extension",
        "default-apps",
        "kcm_componentchooser",
    ),
    page(
        "Startup Apps",
        &["startup", "login items", "autostart apps"],
        "startupapps",
        "com.apple.LoginItems-Settings.extension",
        "",
        "kcm_autostart",
    ),
    page(
        "Updates",
        &["update", "windows update", "software update"],
        "windowsupdate",
        "com.apple.Software-Update-Settings.extension",
        "",
        "",
    ),
    page(
        "Privacy & Security",
        &[
            "privacy",
            "security",
            "permissions",
            "location",
            "camera access",
        ],
        "privacy",
        "com.apple.settings.PrivacySecurity.extension",
        "privacy",
        "",
    ),
    page(
        "Users & Accounts",
        &["users", "accounts", "password", "sign-in options"],
        "accounts",
        "com.apple.Users-Groups-Settings.extension",
        "user-accounts",
        "kcm_users",
    ),
    page(
        "Printers",
        &["printer", "printers", "scanner"],
        "printers",
        "com.apple.Print-Scan-Settings.extension",
        "printers",
        "kcm_printer_manager",
    ),
    page(
        "About This Computer",
        &["about", "system info", "specs", "computer name"],
        "about",
        "com.apple.SystemProfiler.AboutExtension",
        "about",
        "kcm_about-distro",
    ),
    page(
        "Taskbar & Dock",
        &["taskbar", "dock", "menu bar"],
        "taskbar",
        "com.apple.Desktop-Settings.extension",
        "",
        "kcm_desktoppaths",
    ),
    page(
        "Multitasking & Snap",
        &[
            "multitasking",
            "snap",
            "virtual desktops",
            "spaces",
            "mission control",
        ],
        "multitasking",
        "com.apple.Desktop-Settings.extension",
        "multitasking",
        "kcm_kwin_virtualdesktops",
    ),
    page(
        "Accessibility",
        &[
            "accessibility",
            "magnifier",
            "narrator",
            "voiceover",
            "zoom",
        ],
        "easeofaccess",
        "com.apple.Accessibility-Settings.extension",
        "universal-access",
        "kcm_access",
    ),
];

/// What macOS calls the page under Privacy & Security where an app is allowed to press keys
/// and move windows, by its version. Its Accessibility page is only for assistive apps since
/// 27.3.
pub fn access_page(macos: &str) -> &'static str {
    let mut parts = macos.split('.').map(|part| part.parse().unwrap_or(0));
    let version: (u32, u32) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
    if version >= (27, 3) {
        "System & App Protection Override"
    } else if version >= (27, 0) {
        "Device Control and Data Access"
    } else {
        "Accessibility"
    }
}

/// How this platform opens `page`, or `None` if it has no such page.
fn action(page: &Page) -> Option<Action> {
    if cfg!(target_os = "windows") {
        (!page.windows.is_empty()).then(|| Action::Open(format!("ms-settings:{}", page.windows)))
    } else if cfg!(target_os = "macos") {
        (!page.macos.is_empty())
            .then(|| Action::Open(format!("x-apple.systempreferences:{}", page.macos)))
    } else {
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_lowercase();
        let command = if desktop.contains("kde") && !page.kde.is_empty() {
            format!("systemsettings {}", page.kde)
        } else if !page.gnome.is_empty() {
            format!("gnome-control-center {}", page.gnome)
        } else {
            return None;
        };
        Some(Action::Launch(Box::new(AppEntry {
            id: format!("settings:{}", page.title),
            name: page.title.to_string(),
            launch: Launch::Exec {
                command,
                terminal: false,
            },
            icon: None,
            packaged: false,
            program: None,
            window_class: None,
        })))
    }
}

fn item(page: &Page) -> Option<Item> {
    let action = action(page)?;
    Some(
        Item::new(format!("settings:{}", page.title), page.title, action)
            .subtitle("System settings")
            .kind("Settings")
            .glyph(Glyph::Text("⚙".into()))
            .highlighted(),
    )
}

/// The settings page with this title, if this system has it.
pub fn find(title: &str) -> Option<Item> {
    item(PAGES.iter().find(|page| page.title == title)?)
}

/// Settings pages matching `query`, with their scores (to merge with apps).
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    let folded = crate::lang::fold(query);
    PAGES
        .iter()
        .filter_map(|page| {
            let item = item(page)?;
            let more = crate::lang::get().settings_page(page.title).iter();
            let more = more.filter(|word| crate::lang::begins(word, &folded));
            let texts = std::iter::once(page.title)
                .chain(page.keywords.iter().copied())
                .chain(more.map(String::as_str));
            let score = searcher.score(query, texts, &item.id, frecency, now)?;
            Some((item, score))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::results::tests::{app, titles};

    #[test]
    fn the_access_page_has_the_name_of_its_macos() {
        use super::access_page;
        for old in ["", "15.6.1", "26.2", "26.10"] {
            assert_eq!(access_page(old), "Accessibility", "{old}");
        }
        for version in ["27.0", "27", "27.2.1"] {
            assert_eq!(access_page(version), "Device Control and Data Access");
        }
        for version in ["27.3", "27.10", "28.0"] {
            assert_eq!(access_page(version), "System & App Protection Override");
        }
    }

    #[test]
    fn finds_pages_by_name_keyword_and_arabic() {
        let apps = [app("Steam")];
        assert_eq!(titles("wifi", &apps)[0], "Wi-Fi");
        // The toggle first, the settings page right after it.
        let dark = titles("dark mode", &apps);
        assert_eq!(dark[0], "Toggle Dark Mode");
        assert!(dark.iter().any(|t| t == "Appearance & Dark Mode"));
        assert_eq!(titles("بلوتوث", &apps)[0], "Bluetooth");
        assert_eq!(titles("الصوت", &apps)[0], "Sound");
    }

    #[test]
    fn every_page_has_somewhere_to_go_on_windows_and_macos() {
        for page in super::PAGES {
            assert!(!page.windows.is_empty(), "{}", page.title);
            assert!(!page.macos.is_empty(), "{}", page.title);
        }
    }
}
