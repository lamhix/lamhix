//! Finding installed applications on each platform.
//!
//! - Windows: `shell:AppsFolder` (what the Start menu lists, Store apps included), falling
//!   back to `.lnk` shortcuts in the Start Menu folders.
//! - macOS: `.app` bundles in the standard Applications folders.
//! - Linux/BSD: freedesktop `.desktop` entries in the XDG data dirs, and what was unpacked
//!   into `/opt` without one (see `unpacked_apps`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// One launchable application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppEntry {
    /// Stable key used for frecency (the file the entry came from).
    pub id: String,
    /// Display name, also what we fuzzy-match against.
    pub name: String,
    pub launch: Launch,
    /// Icon theme name or path from a `.desktop` file (Linux); other platforms find icons
    /// from `launch`.
    pub icon: Option<String>,
    /// A packaged (Store/MSIX) app on Windows.
    pub packaged: bool,
    /// The program's file on Windows, to know its windows by; `None` where it isn't told.
    #[serde(default)]
    pub program: Option<String>,
    /// What its windows call themselves on Linux (`StartupWMClass`), where the entry tells.
    #[serde(default)]
    pub window_class: Option<String>,
}

/// How to start an [`AppEntry`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Launch {
    /// Hand the path to the OS (a `.lnk` on Windows, an `.app` bundle on macOS).
    Open(PathBuf),
    /// A freedesktop `Exec=` command line with field codes already removed.
    Exec { command: String, terminal: bool },
}

/// Scan the platform's usual locations. Never fails: unreadable folders are skipped.
pub fn discover() -> Vec<AppEntry> {
    let mut apps = platform_discover();
    dedupe_by_name(&mut apps);
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps
}

/// Where the last scan is kept, so the next start can show apps before scanning.
pub fn default_cache_path() -> Option<PathBuf> {
    dirs::cache_dir().map(|d| d.join("lamhix").join("apps.json"))
}

/// The app list saved by [`save_cache`], or `None` if missing or unreadable.
pub fn load_cache(path: &Path) -> Option<Vec<AppEntry>> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// Save the app list atomically (write a temp file, then rename).
pub fn save_cache(path: &Path, apps: &[AppEntry]) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec(apps)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Keep the first entry for each case-insensitive name (user entries are scanned first,
/// so they win over system-wide ones).
fn dedupe_by_name(apps: &mut Vec<AppEntry>) {
    let mut seen = HashSet::new();
    apps.retain(|a| seen.insert(a.name.to_lowercase()));
}

#[cfg(target_os = "windows")]
fn platform_discover() -> Vec<AppEntry> {
    let apps = crate::win::discover_apps();
    if apps.is_empty() {
        start_menu_shortcuts()
    } else {
        apps
    }
}

#[cfg(target_os = "windows")]
fn start_menu_shortcuts() -> Vec<AppEntry> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(PathBuf::from(appdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Some(programdata) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(programdata).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut apps = Vec::new();
    for root in roots {
        walk(&root, 4, &mut |path| {
            if has_extension(path, "lnk")
                && let Some(name) = file_stem(path)
                && !is_noise_shortcut(&name)
            {
                apps.push(AppEntry {
                    id: path.to_string_lossy().into_owned(),
                    name,
                    launch: Launch::Open(path.to_path_buf()),
                    icon: None,
                    packaged: false,
                    program: None,
                    window_class: None,
                });
            }
            false
        });
    }
    apps
}

#[cfg(target_os = "macos")]
fn platform_discover() -> Vec<AppEntry> {
    let mut roots = vec![
        PathBuf::from("/Applications"),
        PathBuf::from("/System/Applications"),
        PathBuf::from("/System/Applications/Utilities"),
    ];
    if let Some(home) = dirs::home_dir() {
        roots.insert(0, home.join("Applications"));
    }
    let mut apps = Vec::new();
    for root in roots {
        walk(&root, 2, &mut |path| {
            // Finder hides names that start with a dot, such as Karabiner's
            // ".Karabiner-VirtualHIDDevice-Manager.app" helper: so does Lamhix.
            if path
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with('.'))
            {
                return true;
            }
            if has_extension(path, "app") {
                if let Some(name) = file_stem(path) {
                    apps.push(AppEntry {
                        id: path.to_string_lossy().into_owned(),
                        name,
                        launch: Launch::Open(path.to_path_buf()),
                        icon: None,
                        packaged: false,
                        program: None,
                        window_class: None,
                    });
                }
                return true; // don't descend into the bundle
            }
            false
        });
    }
    apps
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_discover() -> Vec<AppEntry> {
    let mut apps = Vec::new();
    for dir in xdg_application_dirs() {
        walk(&dir, 3, &mut |path| {
            if has_extension(path, "desktop")
                && let Ok(text) = std::fs::read(path)
                && let Some(entry) = parse_desktop_entry(&String::from_utf8_lossy(&text), path)
            {
                apps.push(entry);
            }
            false
        });
    }
    let folders = crate::unpacked_apps::folders(dirs::home_dir().as_deref());
    let unpacked = crate::unpacked_apps::find(&folders, &apps);
    apps.extend(unpacked);
    apps
}

#[cfg(all(unix, not(target_os = "macos")))]
fn xdg_application_dirs() -> Vec<PathBuf> {
    let data_home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".local/share")));
    let data_dirs = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    application_dirs(data_home.as_deref(), &data_dirs)
}

/// Where the entries of apps are, the first ones counting most. What `XDG_DATA_DIRS` says,
/// and then the usual places: a bare window manager often starts without the login scripts
/// that would add those of Flatpak and Snap to it.
#[allow(dead_code)]
fn application_dirs(data_home: Option<&Path>, data_dirs: &str) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = Vec::new();
    let named = data_dirs.split(':').filter(|dir| !dir.is_empty());
    let places = data_home
        .map(Path::to_path_buf)
        .into_iter()
        .chain(named.map(PathBuf::from))
        .chain(["/usr/local/share".into(), "/usr/share".into()])
        .chain(data_home.map(|home| home.join("flatpak/exports/share")))
        .chain([
            "/var/lib/flatpak/exports/share".into(),
            "/var/lib/snapd/desktop".into(),
        ]);
    for place in places {
        let dir = place.join("applications");
        if !all.contains(&dir) {
            all.push(dir);
        }
    }
    all
}

/// Parse the `[Desktop Entry]` group of a freedesktop `.desktop` file.
/// Returns `None` for entries that should not be shown (hidden, NoDisplay, not an app).
pub fn parse_desktop_entry(text: &str, source: &Path) -> Option<AppEntry> {
    let mut in_main_group = false;
    let mut name = None;
    let mut exec = None;
    let mut terminal = false;
    let mut icon = None;
    let mut is_app = false;
    let mut window_class = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') {
            in_main_group = line == "[Desktop Entry]";
            continue;
        }
        if !in_main_group || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Type" => is_app = value.trim() == "Application",
            "Name" => name = Some(value.trim().to_string()),
            "Exec" => exec = Some(value.trim().to_string()),
            "Terminal" => terminal = value.trim() == "true",
            "Icon" => icon = Some(value.trim().to_string()).filter(|i| !i.is_empty()),
            "StartupWMClass" => {
                window_class = Some(value.trim().to_string()).filter(|class| !class.is_empty())
            }
            "NoDisplay" | "Hidden" if value.trim() == "true" => return None,
            _ => {}
        }
    }
    if !is_app {
        return None;
    }
    let command = strip_field_codes(&exec?);
    if command.is_empty() {
        return None;
    }
    Some(AppEntry {
        id: source.to_string_lossy().into_owned(),
        name: name?,
        launch: Launch::Exec { command, terminal },
        icon,
        packaged: false,
        program: None,
        window_class,
    })
}

/// Remove `%f %F %u %U %i %c %k` style field codes from an `Exec=` value. `%%` becomes `%`.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            if let Some('%') = chars.next() {
                out.push('%')
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Uninstallers and docs clutter Windows Start Menu folders.
pub fn is_noise_shortcut(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["uninstall", "readme", "release notes", "documentation"]
        .iter()
        .any(|w| lower.contains(w))
}

/// Depth-limited directory walk. `visit` returns `true` to skip descending into a directory.
#[allow(dead_code)]
fn walk(dir: &Path, depth: usize, visit: &mut dyn FnMut(&Path) -> bool) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in read.flatten() {
        let path = entry.path();
        let skip = visit(&path);
        if !skip && depth > 0 && entry.file_type().is_ok_and(|t| t.is_dir()) {
            walk(&path, depth - 1, visit);
        }
    }
}

#[allow(dead_code)]
fn has_extension(path: &Path, ext: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(ext))
}

#[allow(dead_code)]
fn file_stem(path: &Path) -> Option<String> {
    path.file_stem().map(|s| s.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_normal_desktop_entry() {
        let text = "[Desktop Entry]\nType=Application\nName=Firefox\nExec=firefox %u\nIcon=firefox\nTerminal=false\n\n[Desktop Action new-window]\nName=New Window\nExec=firefox --new-window %u\n";
        let entry = parse_desktop_entry(text, Path::new("/usr/share/applications/firefox.desktop"))
            .unwrap();
        assert_eq!(entry.name, "Firefox");
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        assert_eq!(
            entry.launch,
            Launch::Exec {
                command: "firefox".into(),
                terminal: false
            }
        );
    }

    #[test]
    fn skips_hidden_and_non_apps() {
        let hidden = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n";
        assert!(parse_desktop_entry(hidden, Path::new("x.desktop")).is_none());
        let link = "[Desktop Entry]\nType=Link\nName=Site\nURL=https://example.com\n";
        assert!(parse_desktop_entry(link, Path::new("s.desktop")).is_none());
    }

    #[test]
    fn looks_in_the_usual_places_too() {
        let dirs = |home: Option<&str>, data: &str| -> Vec<String> {
            application_dirs(home.map(Path::new), data)
                .iter()
                .map(|dir| dir.to_string_lossy().replace('\\', "/"))
                .collect()
        };
        let usual = [
            "/usr/local/share/applications",
            "/usr/share/applications",
            "/var/lib/flatpak/exports/share/applications",
            "/var/lib/snapd/desktop/applications",
        ];
        assert_eq!(dirs(None, ""), usual);
        let all = dirs(Some("/home/ann/.local/share"), "/opt/share:/usr/share");
        assert_eq!(
            all[..4],
            [
                "/home/ann/.local/share/applications",
                "/opt/share/applications",
                "/usr/share/applications",
                "/usr/local/share/applications"
            ]
        );
        assert_eq!(
            all[4],
            "/home/ann/.local/share/flatpak/exports/share/applications"
        );
        assert_eq!(all.len(), 7);
    }

    #[test]
    fn strips_field_codes() {
        assert_eq!(strip_field_codes("code --new %F"), "code --new");
        assert_eq!(strip_field_codes("app --pct=50%% %u"), "app --pct=50%");
    }

    #[test]
    fn filters_noise_shortcuts() {
        assert!(is_noise_shortcut("Uninstall Foo"));
        assert!(!is_noise_shortcut("Visual Studio Code"));
    }

    #[test]
    fn cache_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("apps.json");
        let apps = vec![AppEntry {
            id: "a".into(),
            name: "Alpha".into(),
            launch: Launch::Exec {
                command: "alpha".into(),
                terminal: true,
            },
            icon: Some("alpha".into()),
            packaged: false,
            program: None,
            window_class: None,
        }];
        save_cache(&path, &apps).unwrap();
        assert_eq!(load_cache(&path), Some(apps));
        assert_eq!(load_cache(&dir.path().join("missing.json")), None);
    }

    #[test]
    fn dedupes_case_insensitively() {
        let mk = |id: &str, name: &str| AppEntry {
            id: id.into(),
            name: name.into(),
            launch: Launch::Open(PathBuf::from(id)),
            icon: None,
            packaged: false,
            program: None,
            window_class: None,
        };
        let mut apps = vec![
            mk("user", "Zed"),
            mk("system", "zed"),
            mk("other", "Firefox"),
        ];
        dedupe_by_name(&mut apps);
        assert_eq!(apps.len(), 2);
        assert_eq!(apps[0].id, "user");
    }
}
