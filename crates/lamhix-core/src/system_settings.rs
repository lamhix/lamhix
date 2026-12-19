//! Pages of the system's settings app: "wifi", "dark mode", "الصوت" open the right page.

use crate::apps::{AppEntry, Launch};
use crate::frecency::Frecency;
use crate::items::{Action, Glyph, Item};
use crate::search::Searcher;

/// One settings page and how to open it on each system. Empty: not available there.
pub struct Page {
    pub title: &'static str,
    /// Other words that find it. Arabic normalized (see `layouts::normalize_arabic`).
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
        &["wifi", "wireless", "واي فاي", "الواي فاي", "شبكه لاسلكيه"],
        "network-wifi",
        "com.apple.wifi-settings-extension",
        "wifi",
        "kcm_networkmanagement",
    ),
    page(
        "Network",
        &[
            "network",
            "ethernet",
            "internet",
            "vpn",
            "proxy",
            "الشبكه",
            "الانترنت",
        ],
        "network",
        "com.apple.Network-Settings.extension",
        "network",
        "kcm_networkmanagement",
    ),
    page(
        "Bluetooth",
        &["bluetooth", "بلوتوث", "البلوتوث"],
        "bluetooth",
        "com.apple.BluetoothSettings",
        "bluetooth",
        "kcm_bluetooth",
    ),
    page(
        "Display",
        &[
            "display",
            "screen",
            "resolution",
            "monitor",
            "scale",
            "الشاشه",
            "العرض",
            "الدقه",
        ],
        "display",
        "com.apple.Displays-Settings.extension",
        "display",
        "kcm_kscreen",
    ),
    page(
        "Night Light",
        &["night light", "night shift", "blue light", "الاضاءه الليليه"],
        "nightlight",
        "com.apple.Displays-Settings.extension",
        "display",
        "kcm_nightlight",
    ),
    page(
        "Sound",
        &[
            "sound",
            "audio",
            "volume",
            "speakers",
            "microphone",
            "الصوت",
            "مايكروفون",
        ],
        "sound",
        "com.apple.Sound-Settings.extension",
        "sound",
        "kcm_pulseaudio",
    ),
    page(
        "Appearance & Dark Mode",
        &[
            "dark mode",
            "light mode",
            "theme",
            "colors",
            "accent",
            "الوضع الداكن",
            "المظهر",
            "الالوان",
        ],
        "colors",
        "com.apple.Appearance-Settings.extension",
        "background",
        "kcm_lookandfeel",
    ),
    page(
        "Wallpaper",
        &[
            "wallpaper",
            "background",
            "desktop background",
            "خلفيه",
            "الخلفيه",
        ],
        "personalization-background",
        "com.apple.Wallpaper-Settings.extension",
        "background",
        "kcm_wallpaper",
    ),
    page(
        "Notifications",
        &[
            "notifications",
            "do not disturb",
            "focus",
            "الاشعارات",
            "التنبيهات",
        ],
        "notifications",
        "com.apple.Notifications-Settings.extension",
        "notifications",
        "kcm_notifications",
    ),
    page(
        "Battery & Power",
        &[
            "battery",
            "power",
            "sleep settings",
            "energy",
            "البطاريه",
            "الطاقه",
        ],
        "batterysaver",
        "com.apple.Battery-Settings.extension",
        "power",
        "kcm_powerdevilprofilesconfig",
    ),
    page(
        "Storage",
        &["storage", "disk space", "التخزين", "المساحه"],
        "storagesense",
        "com.apple.settings.Storage",
        "",
        "",
    ),
    page(
        "Keyboard",
        &["keyboard", "input", "layouts", "لوحه المفاتيح", "الكيبورد"],
        "keyboard",
        "com.apple.Keyboard-Settings.extension",
        "keyboard",
        "kcm_keyboard",
    ),
    page(
        "Mouse & Trackpad",
        &[
            "mouse",
            "trackpad",
            "touchpad",
            "الماوس",
            "الفاره",
            "لوحه اللمس",
        ],
        "mousetouchpad",
        "com.apple.Trackpad-Settings.extension",
        "mouse",
        "kcm_mouse",
    ),
    page(
        "Language & Region",
        &["language", "region", "locale", "اللغه", "المنطقه"],
        "regionlanguage",
        "com.apple.Localization-Settings.extension",
        "region",
        "kcm_regionandlang",
    ),
    page(
        "Date & Time",
        &[
            "date",
            "time zone",
            "clock settings",
            "التاريخ والوقت",
            "المنطقه الزمنيه",
        ],
        "dateandtime",
        "com.apple.Date-Time-Settings.extension",
        "datetime",
        "kcm_clock",
    ),
    page(
        "Apps & Uninstall",
        &[
            "apps",
            "uninstall",
            "programs",
            "remove app",
            "التطبيقات",
            "الغاء التثبيت",
            "حذف برنامج",
        ],
        "appsfeatures",
        "com.apple.settings.Storage",
        "applications",
        "",
    ),
    page(
        "Default Apps",
        &["default apps", "default browser", "التطبيقات الافتراضيه"],
        "defaultapps",
        "com.apple.Desktop-Settings.extension",
        "default-apps",
        "kcm_componentchooser",
    ),
    page(
        "Startup Apps",
        &["startup", "login items", "autostart apps", "بدء التشغيل"],
        "startupapps",
        "com.apple.LoginItems-Settings.extension",
        "",
        "kcm_autostart",
    ),
    page(
        "Updates",
        &[
            "update",
            "windows update",
            "software update",
            "التحديثات",
            "تحديث النظام",
        ],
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
            "الخصوصيه",
            "الامان",
        ],
        "privacy",
        "com.apple.settings.PrivacySecurity.extension",
        "privacy",
        "",
    ),
    page(
        "Users & Accounts",
        &[
            "users",
            "accounts",
            "password",
            "sign-in options",
            "المستخدمين",
            "الحسابات",
        ],
        "accounts",
        "com.apple.Users-Groups-Settings.extension",
        "user-accounts",
        "kcm_users",
    ),
    page(
        "Printers",
        &["printer", "printers", "scanner", "الطابعه", "الطابعات"],
        "printers",
        "com.apple.Print-Scan-Settings.extension",
        "printers",
        "kcm_printer_manager",
    ),
    page(
        "About This Computer",
        &[
            "about",
            "system info",
            "specs",
            "computer name",
            "عن الجهاز",
            "معلومات النظام",
        ],
        "about",
        "com.apple.SystemProfiler.AboutExtension",
        "about",
        "kcm_about-distro",
    ),
    page(
        "Taskbar & Dock",
        &["taskbar", "dock", "menu bar", "شريط المهام"],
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
            "سطح المكتب الافتراضي",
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
            "تسهيل الاستخدام",
        ],
        "easeofaccess",
        "com.apple.Accessibility-Settings.extension",
        "universal-access",
        "kcm_access",
    ),
];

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
        })))
    }
}

/// Settings pages matching `query`, with their scores (to merge with apps).
pub fn matching(
    searcher: &mut Searcher,
    query: &str,
    frecency: &Frecency,
    now: u64,
) -> Vec<(Item, f32)> {
    PAGES
        .iter()
        .filter_map(|page| {
            let action = action(page)?;
            let id = format!("settings:{}", page.title);
            let texts = std::iter::once(page.title).chain(page.keywords.iter().copied());
            let score = searcher.score(query, texts, &id, frecency, now)?;
            let item = Item::new(id, page.title, action)
                .subtitle("System settings")
                .kind("Settings")
                .glyph(Glyph::Text("⚙".into()))
                .highlighted();
            Some((item, score))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::results::tests::{app, titles};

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
