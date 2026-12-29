//! One row in the launcher, whatever produced it: an app, a calculator answer, a command…

use crate::apps::AppEntry;

/// What Enter does on a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Launch(Box<AppEntry>),
    /// Put text on the clipboard.
    Copy(String),
    /// Open a URL or path with the system's default handler.
    Open(String),
    /// Replace the search text (enters a mode such as clipboard history).
    SetQuery(String),
    Run(crate::commands::Command),
    /// Bring an open window to the front (see `open_windows`).
    Focus(u64),
    /// Put text on the clipboard and paste it into the app that was in front.
    Paste(String),
    /// Paste a copied image or files again, or only put them on the clipboard.
    PasteClip(Box<crate::clipboard::Clip>),
    CopyClip(Box<crate::clipboard::Clip>),
    /// Start a timer: seconds and a label (may be empty).
    StartTimer(u64, String),
    CancelTimer(u64),
    /// Show a file or folder in the file manager.
    Reveal(String),
    /// Pin or unpin the item with this id.
    TogglePin(String),
    /// Forget how often this id was used.
    Forget(String),
    CloseWindow(u64),
    /// Record a hotkey for the item with this id, or take its hotkey away.
    SetHotkey(String),
    /// Make the hotkey one of two steps: the next key follows it.
    AddHotkeyStep(String),
    RemoveHotkey(String),
    /// Give the item with this id a short name (the editor opens with the current one).
    SetName(String),
    /// Remove the clip with this id from clipboard history.
    DeleteClip(String),
    /// Take back the change with this id (see `undo`), or the last one.
    Undo(Option<u64>),
    /// Have the AI make a scheduled task of this (see `tasks`).
    Plan(String),
    /// Have the AI work out which settings to change (see `adjust`).
    Adjust(String),
    /// Change these settings.
    Change(Vec<crate::adjust::Change>),
    /// Do this at its time.
    Schedule(Box<crate::tasks::Task>),
    /// Something about the task with this id.
    Task(u64, crate::tasks::TaskDo),
    /// Let go of what could be taken back.
    ForgetChanges,
    /// Pin (true) or unpin the clip with this id.
    PinClip(String, bool),
    /// Bring this workspace's windows back (see `workspaces`).
    OpenWorkspace(String),
    /// Keep the windows open now under this name.
    SaveWorkspace(String),
    RenameWorkspace(String),
    DeleteWorkspace(String),
    /// Run a script command.
    Script(crate::script_commands::Run),
    /// End these processes (all of one program, or what listens on a port).
    Kill(Vec<u32>, String),
    /// Close an app and what it keeps running in the background.
    Quit(Box<AppEntry>),
    /// Quit it and open it again.
    Relaunch(Box<AppEntry>),
    /// End it at once, without asking it.
    ForceQuit(Box<AppEntry>),
    RunAsAdmin(Box<AppEntry>),
    Uninstall(Box<AppEntry>, crate::uninstall::Uninstall),
    /// Install the extension with this id from the store, or its newer version.
    InstallExtension(String),
    RemoveExtension(String),
    /// Ask the AI this, in the launcher. Empty: go on with the last conversation.
    Ask(String),
    /// Something about the conversation that is open.
    Chat(ChatDo),
    /// Ask the AI about these files.
    AskFiles(Vec<std::path::PathBuf>),
    /// Turn these files into another kind: this one, or one that is chosen next.
    Convert(Vec<std::path::PathBuf>, Option<crate::convert::Wish>),
    /// The same with those selected or copied in the file manager.
    ConvertSelected(Option<crate::convert::Wish>),
    /// Choose who answers the AI command with this name.
    ChooseAi(String),
    /// This one answers it from now on; `None`: the usual one.
    SetAi(String, Option<crate::ai::Choice>),
    /// Paste this over the text selected in the app in front.
    Replace(String),
    /// Do the AI command with this name with the text selected in the app in front.
    AskAbout(String),
    /// Ask a running extension to do one of its actions.
    Plugin {
        plugin: String,
        action: String,
    },
}

/// What can be done with the conversation that is open, besides an answer.
#[derive(Debug, Clone, PartialEq)]
pub enum ChatDo {
    Delete,
    Pin(bool),
    Rename,
    /// Pick files to go with the next question.
    AddFiles,
    /// Say this, as if it was typed.
    Say(&'static str),
    /// Show the models; the last answer is written again by the one picked if `true`.
    Models(bool),
    /// From now on this one answers, or only in this chat, again, if `true`.
    Model(crate::ai::Choice, bool),
    Efforts,
    Effort(Option<String>),
    Web(bool),
}

impl Action {
    /// Verb for the Enter hint.
    pub fn verb(&self) -> &'static str {
        match self {
            Self::Launch(_) | Self::Open(_) | Self::OpenWorkspace(_) => "open",
            Self::SaveWorkspace(_) => "save",
            Self::RenameWorkspace(_) => "rename",
            Self::Copy(_) | Self::CopyClip(_) => "copy",
            Self::SetQuery(_) => "go",
            Self::Run(_) | Self::Script(_) | Self::AskAbout(_) | Self::Plugin { .. } => "run",
            Self::Ask(text) if text.is_empty() => "open",
            Self::Ask(_) => "ask",
            Self::Chat(ChatDo::Delete) => "delete",
            Self::Chat(_) | Self::ChooseAi(_) | Self::SetAi(..) => "choose",
            Self::AskFiles(_) => "ask about",
            Self::Convert(..) | Self::ConvertSelected(_) => "convert",
            Self::Replace(_) => "replace",
            Self::Focus(_) => "switch",
            Self::Paste(_) | Self::PasteClip(_) => "paste",
            Self::StartTimer(..) => "start",
            Self::CancelTimer(_) => "cancel",
            Self::Reveal(_) => "show",
            Self::TogglePin(_) | Self::PinClip(_, true) => "pin",
            Self::PinClip(_, false) => "unpin",
            Self::Forget(_) => "reset",
            Self::Undo(_) => "undo",
            Self::ForgetChanges => "clear",
            Self::Plan(_) | Self::Adjust(_) => "work it out",
            Self::Change(_) => "change it",
            Self::Schedule(_) => "schedule",
            Self::Task(..) => "do it now",
            Self::CloseWindow(_) => "close",
            Self::SetHotkey(_) | Self::AddHotkeyStep(_) | Self::SetName(_) => "set",
            Self::RemoveHotkey(_) | Self::RemoveExtension(_) => "remove",
            Self::InstallExtension(_) => "install",
            Self::DeleteClip(_) | Self::DeleteWorkspace(_) => "delete",
            Self::Kill(..) => "end",
            Self::Quit(_) => "quit",
            Self::Relaunch(_) => "restart",
            Self::ForceQuit(_) => "force quit",
            Self::RunAsAdmin(_) => "run as administrator",
            Self::Uninstall(..) => "uninstall",
        }
    }

    /// What the action panel says before it does this, on a second Enter; `None` for what
    /// it does right away.
    pub fn warning(&self) -> Option<&'static str> {
        match self {
            Self::ForceQuit(_) => Some("Unsaved work is lost. Enter again"),
            Self::Uninstall(..) => Some("Enter again to uninstall"),
            Self::Chat(ChatDo::Delete) => Some("Enter again to delete"),
            _ => None,
        }
    }
}

/// The picture at the start of a row.
#[derive(Debug, Clone, PartialEq)]
pub enum Glyph {
    /// The icon of the app with this id, or its initial while icons load.
    App(String),
    /// A symbol or emoji drawn as text.
    Text(String),
    /// A picture as the text of an SVG file.
    Svg(std::sync::Arc<str>),
    /// A small picture from a file.
    Image(std::path::PathBuf),
    /// A colour swatch, 0xRRGGBB.
    Color(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// Stable id, used for frecency. Apps use their [`AppEntry::id`].
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    /// Short label on the right: "App", "Calculator"…
    pub kind: &'static str,
    pub glyph: Glyph,
    pub action: Action,
    /// Highlight the query's matched letters in the title.
    pub highlight: bool,
    /// Ask for a second Enter before acting (restart, shut down…).
    pub confirm: bool,
    /// Draw the title large (answers).
    pub large: bool,
    /// Pinned to the top by the user.
    pub pinned: bool,
    /// The hotkey the user gave it.
    pub hotkey: Option<String>,
}

impl Item {
    pub fn new(id: impl Into<String>, title: impl Into<String>, action: Action) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: None,
            kind: "",
            glyph: Glyph::Text("•".into()),
            action,
            highlight: false,
            confirm: false,
            large: false,
            pinned: false,
            hotkey: None,
        }
    }

    pub fn app(app: &AppEntry) -> Self {
        Self {
            kind: if app.packaged { "Store app" } else { "App" },
            glyph: Glyph::App(app.id.clone()),
            highlight: true,
            ..Self::new(&app.id, &app.name, Action::Launch(Box::new(app.clone())))
        }
    }

    pub fn kind(mut self, kind: &'static str) -> Self {
        self.kind = kind;
        self
    }

    pub fn glyph(mut self, glyph: Glyph) -> Self {
        self.glyph = glyph;
        self
    }

    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    pub fn highlighted(mut self) -> Self {
        self.highlight = true;
        self
    }

    pub fn confirmed(mut self) -> Self {
        self.confirm = true;
        self
    }

    pub fn large(mut self) -> Self {
        self.large = true;
        self
    }
}
