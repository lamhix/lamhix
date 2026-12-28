//! Which app a window or a process belongs to on Linux, where nothing tells for sure: a
//! window has a class (its app id on Wayland), a process its command line, and an app the
//! name of its `.desktop` file, a `StartupWMClass` and what it runs.

use std::path::Path;

use crate::AppEntry;
use crate::apps::Launch;

/// Programs that run others: they say nothing about the app.
const RUNNERS: &[&str] = &[
    "env",
    "sh",
    "bash",
    "dash",
    "zsh",
    "fish",
    "python",
    "python3",
    "perl",
    "ruby",
    "node",
    "java",
    "mono",
    "wine",
    "flatpak",
    "snap",
    "bwrap",
    "electron",
    "gjs",
    "gjs-console",
    "gapplication",
    "gtk-launch",
    "dbus-launch",
    "sudo",
    "pkexec",
    "nice",
    "xterm",
];

/// Terminals by the names of their windows and programs, without what is before a dot
/// (`org.gnome.Console`). Ctrl+V means something else in them.
const TERMINALS: &[&str] = &[
    "alacritty",
    "blackbox",
    "console",
    "contour",
    "cool-retro-term",
    "cosmicterm",
    "deepin-terminal",
    "foot",
    "footclient",
    "ghostty",
    "gnome-terminal",
    "gnome-terminal-server",
    "guake",
    "kgx",
    "kitty",
    "konsole",
    "lxterminal",
    "mate-terminal",
    "ptyxis",
    "qterminal",
    "rio",
    "roxterm",
    "sakura",
    "st",
    "st-256color",
    "tabbed",
    "terminal",
    "terminator",
    "terminology",
    "termite",
    "tilda",
    "tilix",
    "warp",
    "wezterm",
    "wezterm-gui",
    "xfce4-terminal",
    "yakuake",
];

/// What pastes from the clipboard in a window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteKeys {
    CtrlV,
    CtrlShiftV,
    /// Only rxvt.
    CtrlAltV,
}

/// The keys that paste in a window with these classes (or app id), run by `program`.
pub fn paste_keys(classes: &[&str], program: Option<&str>) -> PasteKeys {
    let class = |class: &&str| class.rsplit('.').next().unwrap_or(class).to_lowercase();
    let mut names: Vec<String> = classes.iter().map(class).collect();
    names.extend(program.map(|program| file_name(program).to_lowercase()));
    if names.iter().any(|name| name.contains("rxvt")) {
        PasteKeys::CtrlAltV
    } else if names.iter().any(|name| TERMINALS.contains(&&**name)) {
        PasteKeys::CtrlShiftV
    } else {
        PasteKeys::CtrlV
    }
}

/// Programs whose windows show files.
const FILE_MANAGERS: &[&str] = &[
    "caja",
    "cosmic-files",
    "dolphin",
    "doublecmd",
    "index",
    "io.elementary.files",
    "krusader",
    "nautilus",
    "nemo",
    "pcmanfm",
    "pcmanfm-qt",
    "spacefm",
    "thunar",
];

/// Whether a window with these classes (or app id), run by `program`, shows files: "Thunar",
/// "org.gnome.Nautilus".
pub fn is_file_manager(classes: &[&str], program: Option<&str>) -> bool {
    let known = |name: &str| {
        let name = name.to_lowercase();
        let last = name.rsplit('.').next().unwrap_or_default().to_owned();
        FILE_MANAGERS.contains(&&*name) || FILE_MANAGERS.contains(&&*last)
    };
    classes.iter().any(|class| known(class))
        || program.is_some_and(|program| known(file_name(program)))
}

fn is_runner(program: &str) -> bool {
    RUNNERS.contains(&program) || program.starts_with("python3.") || program.starts_with("electron")
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The name of the program that a command line runs; `None` for one that runs others.
pub fn program_of(command: &str) -> Option<String> {
    let mut words = command
        .split_whitespace()
        .map(|word| word.trim_matches(['"', '\'']));
    let mut first = words.next()?;
    if file_name(first) == "env" {
        first = words.find(|word| !word.contains('=') && !word.starts_with('-'))?;
    }
    let name = file_name(first).to_lowercase();
    (!name.is_empty() && !is_runner(&name)).then_some(name)
}

/// The program that `app` starts, unless that is a terminal's or one that runs others.
fn own_program(app: &AppEntry) -> Option<String> {
    match &app.launch {
        Launch::Exec {
            command,
            terminal: false,
        } => program_of(command),
        _ => None,
    }
}

/// `firefox` of `/usr/share/applications/firefox.desktop`.
fn entry_name(app: &AppEntry) -> String {
    let stem = Path::new(&app.id).file_stem().unwrap_or_default();
    stem.to_string_lossy().to_lowercase()
}

/// The app of a window with these classes (or app id), run by `program`.
pub fn owner<'a>(
    classes: &[&str],
    program: Option<&str>,
    apps: &'a [AppEntry],
) -> Option<&'a AppEntry> {
    let classes: Vec<String> = classes
        .iter()
        .map(|class| class.trim().to_lowercase())
        .filter(|class| !class.is_empty())
        .collect();
    let program = program
        .map(|program| file_name(program).to_lowercase())
        .filter(|program| !is_runner(program));
    let is_class = |text: &str| classes.iter().any(|class| class == text);
    let entry = |app: &&AppEntry| is_class(&entry_name(app));
    let told = |app: &&AppEntry| {
        let class = app.window_class.as_deref().map(str::to_lowercase);
        class.is_some_and(|class| is_class(&class))
    };
    // org.gnome.Nautilus.desktop for a window that says "nautilus".
    let short = |app: &&AppEntry| {
        let name = entry_name(app);
        name.matches('.').count() >= 2 && name.rsplit('.').next().is_some_and(is_class)
    };
    let named = |app: &&AppEntry| is_class(&app.name.to_lowercase().replace(' ', "-"));
    let runs = |app: &&AppEntry| {
        own_program(app).is_some_and(|own| is_class(&own) || program.as_deref() == Some(&*own))
    };
    // Several entries may start the same program; the plain one has the shortest name.
    let shortest = |app: &&AppEntry| app.name.len();
    apps.iter()
        .find(told)
        .or_else(|| apps.iter().find(entry))
        .or_else(|| apps.iter().find(short))
        .or_else(|| apps.iter().find(named))
        .or_else(|| apps.iter().filter(runs).min_by_key(shortest))
}

/// Whether a process with this command line (its words end in zeros, as in `/proc`) is
/// `app`'s.
pub fn runs(app: &AppEntry, command_line: &str) -> bool {
    let Some(own) = own_program(app) else {
        return false;
    };
    let mut words = command_line.split('\0');
    let first = file_name(words.next().unwrap_or_default()).to_lowercase();
    // A script is run by its language: "python3 /usr/bin/terminator".
    first == own
        || is_runner(&first)
            && words
                .find(|word| !word.starts_with('-'))
                .is_some_and(|script| {
                    script.contains('/') && file_name(script).to_lowercase() == own
                })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(file: &str, name: &str, command: &str, class: Option<&str>) -> AppEntry {
        AppEntry {
            id: format!("/usr/share/applications/{file}.desktop"),
            name: name.into(),
            launch: Launch::Exec {
                command: command.into(),
                terminal: false,
            },
            icon: None,
            packaged: false,
            program: None,
            window_class: class.map(Into::into),
        }
    }

    #[test]
    fn terminals_paste_with_other_keys() {
        for class in ["st-256color", "Alacritty", "org.gnome.Console", "kitty"] {
            assert_eq!(paste_keys(&[class], None), PasteKeys::CtrlShiftV, "{class}");
        }
        let named = paste_keys(&["scratchpad"], Some("/usr/local/bin/st"));
        assert_eq!(named, PasteKeys::CtrlShiftV);
        assert_eq!(paste_keys(&["urxvt", "URxvt"], None), PasteKeys::CtrlAltV);
        for class in [
            "firefox",
            "Steam",
            "jetbrains-rider",
            "org.gnome.TextEditor",
        ] {
            assert_eq!(paste_keys(&[class], None), PasteKeys::CtrlV, "{class}");
        }
        assert_eq!(paste_keys(&[], None), PasteKeys::CtrlV);
    }

    fn apps() -> Vec<AppEntry> {
        vec![
            app(
                "firefox-private",
                "Firefox Private Window",
                "firefox --private-window",
                None,
            ),
            app("firefox", "Firefox", "/usr/lib/firefox/firefox", None),
            app("org.gnome.Nautilus", "Files", "nautilus --new-window", None),
            app(
                "code",
                "Visual Studio Code",
                "/usr/share/code/code",
                Some("Code"),
            ),
            app("mousepad", "Text Editor", "mousepad", None),
            app("terminator", "Terminator", "env X=1 terminator", None),
            app(
                "org.gimp.GIMP",
                "GIMP",
                "/usr/bin/flatpak run --branch=stable org.gimp.GIMP",
                None,
            ),
        ]
    }

    #[test]
    fn a_window_finds_its_app() {
        let apps = apps();
        let name = |classes: &[&str], program: Option<&str>| {
            owner(classes, program, &apps).map(|app| app.name.as_str())
        };
        assert_eq!(name(&["Navigator", "firefox"], None), Some("Firefox"));
        assert_eq!(name(&["org.gnome.Nautilus"], None), Some("Files"));
        assert_eq!(name(&["nautilus"], None), Some("Files"));
        assert_eq!(name(&["code", "Code"], None), Some("Visual Studio Code"));
        assert_eq!(
            name(&["org.gimp.GIMP"], Some("/usr/bin/bwrap")),
            Some("GIMP")
        );
        assert_eq!(
            name(&["Something"], Some("/usr/bin/mousepad")),
            Some("Text Editor")
        );
        assert_eq!(name(&["Something"], Some("/usr/bin/python3")), None);
        assert_eq!(name(&["", ""], None), None);
    }

    #[test]
    fn a_process_belongs_to_the_app_that_starts_it() {
        let apps = apps();
        let running = |line: &str| -> Vec<&str> {
            let own = apps.iter().filter(|app| runs(app, line));
            own.map(|app| app.name.as_str()).collect()
        };
        assert_eq!(running("/usr/bin/mousepad\0notes.txt\0"), ["Text Editor"]);
        assert_eq!(running("python3\0/usr/bin/terminator\0"), ["Terminator"]);
        assert_eq!(running("bash\0-c\0sleep 9\0"), [""; 0]);
        assert_eq!(running("vim\0/etc/mousepad\0"), [""; 0]);
        // Flatpak runs many apps: which one this is, it doesn't say.
        assert_eq!(running("/usr/bin/flatpak\0run\0org.other.App\0"), [""; 0]);
    }
}
