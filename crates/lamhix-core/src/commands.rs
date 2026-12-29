//! Built-in commands: system actions (lock, sleep, restart…) and Lamhix's own.
//! Found by name or keyword, in English or Arabic.

use std::sync::LazyLock;

use crate::items::{Action, Glyph, Item};
use crate::placement::{self, Position};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    Lock,
    Sleep,
    Restart,
    ShutDown,
    SignOut,
    EmptyTrash,
    VolumeUp,
    VolumeDown,
    ToggleMute,
    /// Switch the system between light and dark appearance.
    ToggleDarkMode,
    /// Handled by the app, not [`run_system`].
    Quit,
    Rescan,
    ToggleAutostart,
    /// Open the scripts folder (made with examples the first time).
    OpenScriptsFolder,
    /// Open the extensions folder (made with an example the first time).
    OpenExtensionsFolder,
    /// Open the settings screen, at this extension when given.
    OpenSettings(Option<&'static str>),
    ClearClipboard,
    /// Take back the last change (see [`crate::undo`]).
    UndoLast,
    /// Paste what was copied last on another computer.
    PasteFromDevice,
    /// Stop or go on sending what is copied here to the other computers.
    ToggleSharing,
    /// Save everything you set up in one file, for another computer.
    ExportSettings,
    /// Pick such a file and show what is in it.
    ImportSettings,
    /// Bring in the file shown last.
    ApplyImport,
    /// Fix the text selected in the app in front, typed with the wrong keyboard layout on.
    FixLayout,
    /// The AI commands, on the text selected in the app in front.
    SelectedText,
    ScreenText,
    /// Pick a part of the screen and ask the AI about it.
    AskScreen,
    /// Have the AI write something where the cursor is.
    AiWrite,
    /// Turn files into another kind.
    ConvertFiles,
    /// Look for a newer release and install it.
    CheckForUpdates,
    /// Have the desktop let Lamhix see windows.
    AllowWindows,
    /// The welcome tour, again.
    WelcomeTour,
    /// Move the window that was in front before Lamhix opened.
    Place(crate::placement::Placement),
    /// Keep the place of the window that was in front, under a name.
    SavePlace,
    /// Choose a part of the screen for that window on a grid.
    PlaceOnGrid,
}

impl Command {
    /// Whether [`run_system`] carries it out (the rest are the app's own).
    pub fn is_system(self) -> bool {
        matches!(
            self,
            Self::Lock
                | Self::Sleep
                | Self::Restart
                | Self::ShutDown
                | Self::SignOut
                | Self::EmptyTrash
                | Self::VolumeUp
                | Self::VolumeDown
                | Self::ToggleMute
                | Self::ToggleDarkMode
        )
    }
}

/// What a row in the command list does.
#[derive(Debug, Clone, Copy)]
pub enum Target {
    Run(Command),
    /// Switch to a mode by typing its prefix.
    Mode(&'static str),
}

/// Id of [`Command::UndoLast`].
pub const UNDO: &str = "cmd:undo";
/// Id of [`Command::SelectedText`].
pub const SELECTED_TEXT: &str = "cmd:aitext";
/// Id of [`Command::AskScreen`].
pub const ASK_SCREEN: &str = "cmd:aiscreen";
/// Id of [`Command::AiWrite`].
pub const AI_WRITE: &str = "cmd:aiwrite";

/// Whether it is only of use with an AI chosen.
pub fn needs_ai(spec: &Spec) -> bool {
    [
        ASK_SCREEN,
        AI_WRITE,
        crate::tasks::LIST,
        crate::adjust::COMMAND,
    ]
    .contains(&spec.id)
}

pub struct Spec {
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    /// Other words that find it. Arabic is written normalized (see `layouts::normalize_arabic`).
    pub keywords: &'static [&'static str],
    pub glyph: &'static str,
    pub target: Target,
    pub confirm: bool,
}

const TRASH: &str = if cfg!(windows) {
    "Empty Recycle Bin"
} else {
    "Empty Trash"
};
const SIGN_OUT: &str = if cfg!(target_os = "macos") {
    "Log Out"
} else {
    "Sign Out"
};

/// Those that place windows.
static PLACES: LazyLock<Vec<Spec>> = LazyLock::new(|| {
    let possible = |position: &&Position| placement::is_possible(position.placement);
    let positions = placement::all().filter(possible);
    positions
        .map(|position| Spec {
            id: position.command,
            title: position.title,
            subtitle: placement::subtitle(position.placement),
            keywords: position.keywords,
            glyph: "",
            target: Target::Run(Command::Place(position.placement)),
            confirm: false,
        })
        .collect()
});

/// Every command: those that place windows, then [`COMMANDS`].
pub fn all() -> impl Iterator<Item = &'static Spec> {
    PLACES.iter().chain(COMMANDS)
}

/// Whether it is only of use with another computer paired.
pub fn needs_device(spec: &Spec) -> bool {
    matches!(
        spec.target,
        Target::Run(Command::PasteFromDevice | Command::ToggleSharing)
    )
}

pub const COMMANDS: &[Spec] = &[
    Spec {
        id: "cmd:gridplace",
        title: "Place Window on Grid",
        subtitle: "Any part of the screen for the window you were in",
        keywords: &["window grid", "grid overlay"],
        glyph: "▦",
        target: Target::Run(Command::PlaceOnGrid),
        confirm: false,
    },
    Spec {
        id: "cmd:saveplace",
        title: "Save This Window's Place",
        subtitle: "Under a name, to put other windows there",
        keywords: &["save window position", "custom layout", "new position"],
        glyph: "＋",
        target: Target::Run(Command::SavePlace),
        confirm: false,
    },
    Spec {
        id: "cmd:lock",
        title: "Lock Screen",
        subtitle: "Lock the computer",
        keywords: &["lock"],
        glyph: "🔒",
        target: Target::Run(Command::Lock),
        confirm: false,
    },
    Spec {
        id: "cmd:sleep",
        title: "Sleep",
        subtitle: "Put the computer to sleep",
        keywords: &["sleep", "suspend"],
        glyph: "🌙",
        target: Target::Run(Command::Sleep),
        confirm: false,
    },
    Spec {
        id: "cmd:restart",
        title: "Restart",
        subtitle: "Restart the computer",
        keywords: &["restart", "reboot"],
        glyph: "↻",
        target: Target::Run(Command::Restart),
        confirm: true,
    },
    Spec {
        id: "cmd:shutdown",
        title: "Shut Down",
        subtitle: "Turn the computer off",
        keywords: &["shut down", "shutdown", "power off", "turn off"],
        glyph: "⏻",
        target: Target::Run(Command::ShutDown),
        confirm: true,
    },
    Spec {
        id: "cmd:signout",
        title: SIGN_OUT,
        subtitle: "End this session",
        keywords: &["sign out", "log out", "logout", "logoff"],
        glyph: "⎋",
        target: Target::Run(Command::SignOut),
        confirm: true,
    },
    Spec {
        id: "cmd:trash",
        title: TRASH,
        subtitle: "Delete everything in it for good",
        keywords: &["empty trash", "recycle bin", "trash"],
        glyph: "🗑",
        target: Target::Run(Command::EmptyTrash),
        confirm: true,
    },
    Spec {
        id: "cmd:volumeup",
        title: "Volume Up",
        subtitle: "Turn the sound up a step",
        keywords: &["volume up", "louder", "sound up"],
        glyph: "🔊",
        target: Target::Run(Command::VolumeUp),
        confirm: false,
    },
    Spec {
        id: "cmd:volumedown",
        title: "Volume Down",
        subtitle: "Turn the sound down a step",
        keywords: &["volume down", "quieter", "sound down"],
        glyph: "🔉",
        target: Target::Run(Command::VolumeDown),
        confirm: false,
    },
    Spec {
        id: "cmd:mute",
        title: "Toggle Mute",
        subtitle: "Mute or unmute the sound",
        keywords: &["mute", "unmute", "silence"],
        glyph: "🔇",
        target: Target::Run(Command::ToggleMute),
        confirm: false,
    },
    Spec {
        id: "cmd:darkmode",
        title: "Toggle Dark Mode",
        subtitle: "Switch the system between light and dark",
        keywords: &["dark mode", "light mode", "appearance", "theme"],
        glyph: "◐",
        target: Target::Run(Command::ToggleDarkMode),
        confirm: false,
    },
    Spec {
        id: "mode:emoji",
        title: "Search Emoji",
        subtitle: "Or type : and a word",
        keywords: &["emoji", "smiley"],
        glyph: "😀",
        target: Target::Mode(crate::emoji::PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:clipboard",
        title: "Clipboard History",
        subtitle: "What you copied recently. Or type clip and a space",
        keywords: &["clipboard", "history", "paste", "copied"],
        glyph: "📋",
        target: Target::Mode(crate::clipboard::PREFIX),
        confirm: false,
    },
    Spec {
        id: "cmd:fixlayout",
        title: "Fix Wrong Keyboard Layout",
        subtitle: "Select the text first. Best with a hotkey of its own",
        keywords: &[
            "fix layout",
            "wrong keyboard",
            "wrong language",
            "convert layout",
            "respell",
        ],
        glyph: "⇄",
        target: Target::Run(Command::FixLayout),
        confirm: false,
    },
    Spec {
        id: "cmd:convert",
        title: "Convert Files",
        subtitle: "Those selected in your file manager. Or type “to mp3”",
        keywords: &[
            "convert",
            "compress",
            "file converter",
            "video",
            "audio",
            "image",
            "photo",
            "pdf",
            "حول ملف",
            "ضغط",
        ],
        glyph: "⇥",
        target: Target::Run(Command::ConvertFiles),
        confirm: false,
    },
    Spec {
        id: SELECTED_TEXT,
        title: "AI on Selected Text",
        subtitle: "Select the text first. Best with a hotkey of its own",
        keywords: &["rewrite", "selected", "selection", "ذكاء", "نص محدد"],
        glyph: "✦",
        target: Target::Run(Command::SelectedText),
        confirm: false,
    },
    Spec {
        id: ASK_SCREEN,
        title: "AI Screen",
        subtitle: "Drag over an error, a chart or a picture, and ask",
        keywords: &[
            "ask ai about the screen",
            "screenshot",
            "explain screen",
            "picture",
            "شاشه",
            "ذكاء",
        ],
        glyph: "✦",
        target: Target::Run(Command::AskScreen),
        confirm: false,
    },
    Spec {
        id: AI_WRITE,
        title: "Write With AI",
        subtitle: "Say what you need; it goes where your cursor is",
        keywords: &["compose", "draft", "email", "reply", "اكتب", "ذكاء"],
        glyph: "✦",
        target: Target::Run(Command::AiWrite),
        confirm: false,
    },
    Spec {
        id: "cmd:screentext",
        title: "Copy Text From Screen",
        subtitle: "Drag over a picture, a video or an error message",
        keywords: &[
            "ocr",
            "screen text",
            "read text",
            "text from image",
            "extract text",
            "recognize text",
        ],
        glyph: "🔎",
        target: Target::Run(Command::ScreenText),
        confirm: false,
    },
    Spec {
        id: "cmd:clearclipboard",
        title: "Clear Clipboard History",
        subtitle: "Forget what you copied, except what you pinned",
        keywords: &["clear clipboard", "forget clipboard"],
        glyph: "🧹",
        target: Target::Run(Command::ClearClipboard),
        confirm: true,
    },
    Spec {
        id: "cmd:pastefromdevice",
        title: "Paste from Other Computer",
        subtitle: "What you copied there last. Best with a hotkey of its own",
        keywords: &[
            "paste from device",
            "paste from mac",
            "paste from windows",
            "remote clipboard",
        ],
        glyph: "⇤",
        target: Target::Run(Command::PasteFromDevice),
        confirm: false,
    },
    Spec {
        id: "cmd:sharecopies",
        title: "Pause or Resume Sharing Copies",
        subtitle: "Whether your other computers get what you copy here",
        keywords: &[
            "share copies",
            "pause clipboard",
            "stop sharing",
            "sync clipboard",
        ],
        glyph: "⏯",
        target: Target::Run(Command::ToggleSharing),
        confirm: false,
    },
    Spec {
        id: "cmd:welcome",
        title: "Welcome Tour",
        subtitle: "What Lamhix does, in a few steps",
        keywords: &["welcome", "tour", "help", "getting started", "permissions"],
        glyph: "👋",
        target: Target::Run(Command::WelcomeTour),
        confirm: false,
    },
    Spec {
        id: "mode:windows",
        title: "Switch Windows",
        subtitle: "Jump to an open window. Or type w and a space",
        keywords: &["windows", "switch", "alt tab"],
        glyph: "▣",
        target: Target::Mode(crate::open_windows::PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:workspaces",
        title: "Workspaces",
        subtitle: "Save the open windows, or bring them back. Or type ws and a space",
        keywords: &[
            "save workspace",
            "save windows",
            "session",
            "window arrangement",
        ],
        glyph: "▦",
        target: Target::Mode(crate::workspaces::PREFIX),
        confirm: false,
    },
    Spec {
        id: UNDO,
        title: "Undo Last Change",
        subtitle: "Take back what you last deleted, replaced, moved or set",
        keywords: &["undo", "take back", "bring back", "revert"],
        glyph: "↶",
        target: Target::Run(Command::UndoLast),
        confirm: false,
    },
    Spec {
        id: "mode:undo",
        title: "Recent Changes",
        subtitle: "What you can still undo. Or type undo and a space",
        keywords: &["undo", "changes", "deleted", "restore deleted"],
        glyph: "↶",
        target: Target::Mode(crate::undo::PREFIX),
        confirm: false,
    },
    Spec {
        id: crate::tasks::LIST,
        title: "Schedule",
        subtitle: "Say when and what, in your own words, and see what is scheduled",
        keywords: &[
            "scheduled tasks",
            "automate",
            "cron",
            "reminders",
            "every day",
        ],
        glyph: "◷",
        target: Target::Mode(crate::tasks::PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:projects",
        title: "Recent Projects",
        subtitle: "Folders opened in VS Code or Zed. Or type p and a space",
        keywords: &["projects", "recent projects", "open project"],
        glyph: "{ }",
        target: Target::Mode(crate::projects::PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:kill",
        title: "Kill Process",
        subtitle: "End a program that hangs. Or type kill and a space",
        keywords: &["kill", "end task", "force quit", "task manager"],
        glyph: "✕",
        target: Target::Mode(crate::processes::KILL_PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:port",
        title: "Find What Uses a Port",
        subtitle: "See what listens on a port and end it. Or type port and a space",
        keywords: &["port", "listening", "localhost"],
        glyph: "⇌",
        target: Target::Mode(crate::processes::PORT_PREFIX),
        confirm: false,
    },
    Spec {
        id: "cmd:scripts",
        title: "Open Script Commands Folder",
        subtitle: "Put a script here and it becomes a Lamhix command",
        keywords: &["scripts", "script commands", "create command"],
        glyph: "›_",
        target: Target::Run(Command::OpenScriptsFolder),
        confirm: false,
    },
    Spec {
        id: "mode:store",
        title: "Extension Store",
        subtitle: "Weather, notes and more to add. Or type store and a space",
        keywords: &[
            "store",
            "extensions",
            "plugins",
            "install extension",
            "marketplace",
        ],
        glyph: "◆",
        target: Target::Mode(crate::store::PREFIX),
        confirm: false,
    },
    Spec {
        id: "cmd:extensions",
        title: "Open Extensions Folder",
        subtitle: "Each folder in it is an extension you installed",
        keywords: &["extensions", "plugins", "install extension"],
        glyph: "◆",
        target: Target::Run(Command::OpenExtensionsFolder),
        confirm: false,
    },
    Spec {
        id: "cmd:settings",
        title: "Lamhix Settings",
        subtitle: "Hotkey, search engine, clipboard, snippets, aliases and extensions",
        keywords: &[
            "settings",
            "preferences",
            "config",
            "aliases",
            "hotkey",
            "extensions",
            "snippets",
        ],
        glyph: "⚙",
        target: Target::Run(Command::OpenSettings(None)),
        confirm: false,
    },
    Spec {
        id: crate::adjust::COMMAND,
        title: "Change a Setting",
        subtitle: "Say what to change, in your own words, and see it before it is done",
        keywords: &["settings", "set up", "configure", "turn on", "turn off"],
        glyph: "⚙",
        target: Target::Mode(crate::adjust::PREFIX),
        confirm: false,
    },
    // After Lamhix's own settings: that word alone finds these as well.
    Spec {
        id: "cmd:connectdevice",
        title: "Connect Another Computer",
        subtitle: "What you copy on one can then be pasted on the other",
        keywords: &[
            "pair",
            "connect device",
            "devices",
            "universal clipboard",
            "link computer",
            "sync settings",
            "same settings",
            "my computers",
            "share clipboard",
            "share settings",
        ],
        glyph: "⇄",
        target: Target::Run(Command::OpenSettings(Some("devices"))),
        confirm: false,
    },
    Spec {
        id: "cmd:exportsettings",
        title: "Export Settings",
        subtitle: "Everything you set up, in one file for another computer",
        keywords: &[
            "export settings",
            "share settings",
            "share config",
            "backup settings",
            "move to another computer",
            "sync",
        ],
        glyph: "⇧",
        target: Target::Run(Command::ExportSettings),
        confirm: false,
    },
    Spec {
        id: "cmd:importsettings",
        title: "Import Settings",
        subtitle: "From a file that Export Settings made",
        keywords: &["import settings", "import config", "restore settings"],
        glyph: "⇩",
        target: Target::Run(Command::ImportSettings),
        confirm: false,
    },
    Spec {
        id: "mode:files",
        title: "Search Files",
        subtitle: "Files and folders by name. Or type f and a space",
        keywords: &["files", "find file", "documents"],
        glyph: "🔍",
        target: Target::Mode(crate::files::PREFIX),
        confirm: false,
    },
    Spec {
        id: "mode:folders",
        title: "Search Folders",
        subtitle: "Every folder on this computer. Or type fo and a space",
        keywords: &["folders", "find folder", "directories"],
        glyph: "📁",
        target: Target::Mode(crate::files::FOLDERS_PREFIX),
        confirm: false,
    },
    Spec {
        id: "cmd:quit",
        title: "Quit Lamhix",
        subtitle: "Stop Lamhix until you start it again",
        keywords: &["quit", "exit", "close lamhix"],
        glyph: "✕",
        target: Target::Run(Command::Quit),
        confirm: false,
    },
    Spec {
        id: "cmd:update",
        title: "Check for Updates",
        subtitle: "Install the latest version of Lamhix",
        keywords: &["update", "upgrade", "new version"],
        glyph: "⬆",
        target: Target::Run(Command::CheckForUpdates),
        confirm: false,
    },
    Spec {
        id: "cmd:rescan",
        title: "Rescan Apps",
        subtitle: "Look for newly installed apps",
        keywords: &["rescan", "refresh", "reload apps"],
        glyph: "⟳",
        target: Target::Run(Command::Rescan),
        confirm: false,
    },
    Spec {
        id: "cmd:autostart",
        title: "Start at Login",
        subtitle: "Turn starting Lamhix at login on or off",
        keywords: &["autostart", "startup", "launch at login"],
        glyph: "⚡",
        target: Target::Run(Command::ToggleAutostart),
        confirm: false,
    },
];

/// Command rows whose title or keywords match `query`, with their match score.
pub fn matching(
    searcher: &mut crate::search::Searcher,
    query: &str,
    frecency: &crate::frecency::Frecency,
    now: u64,
    specs: &[&Spec],
) -> Vec<(Item, f32)> {
    let folded = crate::lang::fold(query);
    specs
        .iter()
        .filter_map(|spec| {
            let more = crate::lang::get().command(spec.id).iter();
            let more = more.filter(|word| crate::lang::begins(word, &folded));
            let texts = std::iter::once(spec.title)
                .chain(spec.keywords.iter().copied())
                .chain(more.map(String::as_str));
            let score = searcher.score(query, texts, spec.id, frecency, now)?;
            Some((item(spec), score))
        })
        .collect()
}

pub fn item(spec: &Spec) -> Item {
    let action = match spec.target {
        Target::Run(command) => Action::Run(command),
        Target::Mode(prefix) => Action::SetQuery(prefix.to_string()),
    };
    let mut item = Item::new(spec.id, spec.title, action)
        .kind("Command")
        .glyph(Glyph::Text(spec.glyph.into()))
        .subtitle(spec.subtitle)
        .highlighted();
    item.confirm = spec.confirm;
    let icon = match spec.id {
        SELECTED_TEXT => Some(""),
        ASK_SCREEN => Some("screen"),
        AI_WRITE => Some("write"),
        _ => None,
    };
    if let Some(name) = icon {
        item.glyph = crate::ai::commands::icon(name);
    }
    if matches!(spec.target, Target::Run(Command::ConvertFiles)) {
        item.glyph = crate::convert::icon();
    }
    if let Target::Run(Command::Place(placement)) = spec.target {
        item.glyph = placement::icon(placement);
    }
    item
}

/// Carry out a system command. Lamhix's own commands are the app's to run.
pub fn run_system(command: Command) -> anyhow::Result<()> {
    anyhow::ensure!(command.is_system(), "{command:?} is not a system command");
    platform::run(command)
}

#[cfg(target_os = "windows")]
mod platform {
    use std::os::windows::process::CommandExt as _;
    use std::process::Command as Process;

    use anyhow::Context as _;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Power::SetSuspendState;
    use windows::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD, RegGetValueW, RegSetKeyValueW,
    };
    use windows::Win32::System::Shutdown::LockWorkStation;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
        VIRTUAL_KEY, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
    };
    use windows::Win32::UI::Shell::{
        SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        HWND_BROADCAST, SMTO_ABORTIFHUNG, SendMessageTimeoutW, WM_SETTINGCHANGE,
    };
    use windows::core::{PCWSTR, w};

    use super::Command;
    use crate::Start as _;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn shutdown(arg: &str) -> anyhow::Result<()> {
        Process::new("shutdown")
            .args([arg, "/t", "0"])
            .creation_flags(CREATE_NO_WINDOW)
            .start()
            .context("running shutdown.exe")?;
        Ok(())
    }

    pub fn run(command: Command) -> anyhow::Result<()> {
        match command {
            Command::Lock => unsafe { LockWorkStation() }.context("locking"),
            Command::Sleep => {
                // Not hibernate, keep wake events.
                let ok = unsafe { SetSuspendState(false, false, false) };
                anyhow::ensure!(ok, "the system refused to sleep");
                Ok(())
            }
            Command::Restart => shutdown("/r"),
            Command::ShutDown => shutdown("/s"),
            Command::SignOut => {
                Process::new("shutdown")
                    .arg("/l")
                    .creation_flags(CREATE_NO_WINDOW)
                    .start()
                    .context("running shutdown.exe")?;
                Ok(())
            }
            Command::EmptyTrash => {
                let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
                // Fails when the bin is already empty; that is fine.
                if let Err(err) = unsafe { SHEmptyRecycleBinW(None, PCWSTR::null(), flags) } {
                    log::info!("recycle bin: {err}");
                }
                Ok(())
            }
            // The media keys: Windows shows its own volume overlay. Each press is 2%.
            Command::VolumeUp => press(VK_VOLUME_UP, 5),
            Command::VolumeDown => press(VK_VOLUME_DOWN, 5),
            Command::ToggleMute => press(VK_VOLUME_MUTE, 1),
            Command::ToggleDarkMode => toggle_dark_mode(),
            _ => unreachable!("checked by run_system"),
        }
    }

    fn press(key: VIRTUAL_KEY, times: usize) -> anyhow::Result<()> {
        let event = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let inputs: Vec<INPUT> = (0..times)
            .flat_map(|_| [event(KEYBD_EVENT_FLAGS(0)), event(KEYEVENTF_KEYUP)])
            .collect();
        let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
        anyhow::ensure!(
            sent as usize == inputs.len(),
            "the volume keys were blocked"
        );
        Ok(())
    }

    const PERSONALIZE: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");

    /// Flip apps and the system (taskbar, Start) together, following the apps setting.
    fn toggle_dark_mode() -> anyhow::Result<()> {
        let mut light: u32 = 1;
        let mut size = size_of::<u32>() as u32;
        let read = unsafe {
            RegGetValueW(
                HKEY_CURRENT_USER,
                PERSONALIZE,
                w!("AppsUseLightTheme"),
                RRF_RT_REG_DWORD,
                None,
                Some((&raw mut light).cast()),
                Some(&mut size),
            )
        };
        if read.is_err() {
            light = 1;
        }
        let next: u32 = if light == 0 { 1 } else { 0 };
        for name in [w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")] {
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    PERSONALIZE,
                    name,
                    REG_DWORD.0,
                    Some((&raw const next).cast()),
                    size_of::<u32>() as u32,
                )
            }
            .ok()
            .context("changing the theme setting")?;
        }
        // Tell open windows (Explorer, the taskbar) to repaint.
        unsafe {
            SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(w!("ImmersiveColorSet").as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                200,
                None,
            );
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use anyhow::Context as _;

    use super::Command;
    use crate::Start as _;

    fn osascript(script: &str) -> anyhow::Result<()> {
        std::process::Command::new("osascript")
            .args(["-e", script])
            .start()
            .context("running osascript")?;
        Ok(())
    }

    pub fn run(command: Command) -> anyhow::Result<()> {
        match command {
            // Locks when "require password after sleep" is immediate, the default.
            Command::Lock => {
                std::process::Command::new("pmset")
                    .arg("displaysleepnow")
                    .start()
                    .context("running pmset")?;
                Ok(())
            }
            Command::Sleep => osascript(r#"tell application "System Events" to sleep"#),
            Command::Restart => osascript(r#"tell application "System Events" to restart"#),
            Command::ShutDown => osascript(r#"tell application "System Events" to shut down"#),
            Command::SignOut => osascript(r#"tell application "System Events" to log out"#),
            Command::EmptyTrash => osascript(r#"tell application "Finder" to empty trash"#),
            Command::VolumeUp => osascript(
                "set volume output volume ((output volume of (get volume settings)) + 10)",
            ),
            Command::VolumeDown => osascript(
                "set volume output volume ((output volume of (get volume settings)) - 10)",
            ),
            Command::ToggleMute => {
                osascript("set volume output muted (not (output muted of (get volume settings)))")
            }
            Command::ToggleDarkMode => osascript(
                r#"tell application "System Events" to tell appearance preferences to set dark mode to not dark mode"#,
            ),
            _ => unreachable!("checked by run_system"),
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    use anyhow::Context as _;

    use super::Command;
    use crate::Start as _;

    fn spawn(program: &str, args: &[&str]) -> anyhow::Result<()> {
        std::process::Command::new(program)
            .args(args)
            .start()
            .with_context(|| format!("running {program}"))?;
        Ok(())
    }

    fn shell(script: &str) -> anyhow::Result<()> {
        spawn("sh", &["-c", script])
    }

    pub fn run(command: Command) -> anyhow::Result<()> {
        match command {
            Command::Lock => spawn("loginctl", &["lock-session"]),
            Command::Sleep => spawn("systemctl", &["suspend"]),
            Command::Restart => spawn("systemctl", &["reboot"]),
            Command::ShutDown => spawn("systemctl", &["poweroff"]),
            Command::SignOut => {
                let session = std::env::var("XDG_SESSION_ID").unwrap_or_default();
                spawn("loginctl", &["terminate-session", &session])
            }
            Command::EmptyTrash => spawn("gio", &["trash", "--empty"]),
            // PipeWire's wpctl, else PulseAudio's pactl.
            Command::VolumeUp => shell(
                "wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ 10%+ || pactl set-sink-volume @DEFAULT_SINK@ +10%",
            ),
            Command::VolumeDown => shell(
                "wpctl set-volume @DEFAULT_AUDIO_SINK@ 10%- || pactl set-sink-volume @DEFAULT_SINK@ -10%",
            ),
            Command::ToggleMute => shell(
                "wpctl set-mute @DEFAULT_AUDIO_SINK@ toggle || pactl set-sink-mute @DEFAULT_SINK@ toggle",
            ),
            // GNOME and the desktops that follow its color-scheme key.
            Command::ToggleDarkMode => shell(
                "k=org.gnome.desktop.interface; if [ \"$(gsettings get $k color-scheme)\" = \"'prefer-dark'\" ]; \
                 then gsettings set $k color-scheme default; else gsettings set $k color-scheme prefer-dark; fi",
            ),
            _ => unreachable!("checked by run_system"),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::results::tests::{app, titles};

    #[test]
    fn finds_commands_by_name_and_keyword() {
        let apps = [app("Steam")];
        assert_eq!(titles("lock", &apps)[0], "Lock Screen");
        assert_eq!(titles("reboot", &apps)[0], "Restart");
        assert_eq!(titles("إطفاء", &apps)[0], "Shut Down");
        assert_eq!(titles("قفل", &apps)[0], "Lock Screen");
        // Typed on the wrong layout: "lock" on Arabic keys.
        assert_eq!(titles("مخؤن", &apps)[0], "Lock Screen");
        assert_eq!(titles("mute", &apps)[0], "Toggle Mute");
        assert_eq!(titles("الوضع الليلي", &apps)[0], "Toggle Dark Mode");
        // Words come from languages/ar.toml, written with hamza and taa marbuta.
        assert_eq!(titles("اعاده تشغيل", &apps)[0], "Restart");
        assert_eq!(titles("إعادة تشغيل", &apps)[0], "Restart");
        assert_eq!(titles("volume up", &apps)[0], "Volume Up");
        assert_eq!(
            titles("undo", &apps)[..2],
            ["Undo Last Change", "Recent Changes"]
        );
        assert_eq!(titles("history", &apps)[0], "Clipboard History");
        assert_eq!(titles("deleted", &apps)[0], "Recent Changes");
    }

    #[test]
    fn commands_stay_out_of_the_way_when_browsing() {
        let apps = [app("Steam")];
        assert_eq!(titles("", &apps), vec!["Steam"]);
    }

    #[test]
    fn dangerous_commands_ask_twice() {
        for spec in super::all() {
            let dangerous = matches!(
                spec.target,
                super::Target::Run(
                    super::Command::Restart
                        | super::Command::ShutDown
                        | super::Command::SignOut
                        | super::Command::EmptyTrash
                        | super::Command::ClearClipboard
                )
            );
            assert_eq!(spec.confirm, dangerous, "{}", spec.title);
        }
    }
}
