use crate::apps::AppEntry;

#[derive(Debug, Clone, PartialEq)]
pub enum Action {
    Launch(Box<AppEntry>),
    Copy(String),
    Open(String),
    SetQuery(String),
    Run(crate::commands::Command),
    Focus(u64),
    Paste(String),
    PasteClip(Box<crate::clipboard::Clip>),
    CopyClip(Box<crate::clipboard::Clip>),
    StartTimer(u64, String),
    CancelTimer(u64),
    Reveal(String),
    TogglePin(String),
    Forget(String),
    CloseWindow(u64),
    SetHotkey(String),
    AddHotkeyStep(String),
    RemoveHotkey(String),
    SetName(String),
    DeleteClip(String),
    Undo(Option<u64>),
    ForgetChanges,
    WorkOut(String),
    Steps(Vec<crate::steps::Step>),
    PinClip(String, bool),
    OpenWorkspace(String),
    SaveWorkspace(String),
    RenameWorkspace(String),
    DeleteWorkspace(String),
    Script(crate::script_commands::Run),
    Kill(Vec<u32>, String),
    Quit(Box<AppEntry>),
    Relaunch(Box<AppEntry>),
    ForceQuit(Box<AppEntry>),
    RunAsAdmin(Box<AppEntry>),
    Uninstall(Box<AppEntry>, crate::uninstall::Uninstall),
    InstallExtension(String),
    RemoveExtension(String),
    Ask(String),
    Chat(ChatDo),
    AskFiles(Vec<std::path::PathBuf>),
    Convert(Vec<std::path::PathBuf>, Option<crate::convert::Wish>),
    ConvertSelected(Option<crate::convert::Wish>),
    ChooseAi(String),
    SetAi(String, Option<crate::ai::Choice>),
    Replace(String),
    AskAbout(String),
    Plugin { plugin: String, action: String },
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChatDo {
    Delete,
    Pin(bool),
    Rename,
    AddFiles,
    Say(&'static str),
    Models(bool),
    Model(crate::ai::Choice, bool),
    Efforts,
    Effort(Option<String>),
    Web(bool),
}

impl Action {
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
            Self::WorkOut(_) => "work it out",
            Self::Steps(_) => "do it",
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

    pub fn warning(&self) -> Option<&'static str> {
        match self {
            Self::ForceQuit(_) => Some("Unsaved work is lost. Enter again"),
            Self::Uninstall(..) => Some("Enter again to uninstall"),
            Self::Chat(ChatDo::Delete) => Some("Enter again to delete"),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Glyph {
    App(String),
    Text(String),
    Svg(std::sync::Arc<str>),
    Image(std::path::PathBuf),
    Color(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub kind: &'static str,
    pub glyph: Glyph,
    pub action: Action,
    pub highlight: bool,
    pub confirm: bool,
    pub large: bool,
    pub pinned: bool,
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

    pub fn with_id(mut self, id: String) -> Self {
        self.id = id;
        self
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
