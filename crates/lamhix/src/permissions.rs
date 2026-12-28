//! What macOS asks the user to allow Lamhix. The welcome tour asks for all of it at once,
//! so it doesn't come up one by one while Lamhix is being used.
//!
//! An app can't turn these on by itself. The most it can do is get into the list of the right
//! page of System Settings and open it.

use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    /// Pressing keys in other apps and moving their windows.
    Control,
    /// Pictures of the screen, to read text in them.
    Screen,
    /// Every folder. Without it macOS asks for the desktop, the documents and the downloads
    /// one after the other, as Lamhix looks for file names there.
    Files,
    /// Asking Finder and the system for something: sleep, restart, dark mode, the Trash.
    Apps,
}

pub const ALL: [Permission; 4] = [
    Permission::Control,
    Permission::Screen,
    Permission::Files,
    Permission::Apps,
];

impl Permission {
    /// What it is for, and what macOS calls it.
    pub fn text(self) -> (&'static str, String) {
        match self {
            Self::Control => (
                "Paste, expand snippets and move windows",
                crate::native::access_page().into(),
            ),
            Self::Screen => ("Copy text from the screen", "Screen Recording".into()),
            Self::Files => ("Find your files and folders", "Full Disk Access".into()),
            Self::Apps => (
                "Sleep, restart, dark mode, empty the Trash",
                "Automation".into(),
            ),
        }
    }

    /// Whether macOS shows a question to answer, and not a page of its settings.
    pub fn is_a_question(self) -> bool {
        self == Self::Apps
    }

    /// Whether it counts only for a Lamhix that starts after it was allowed.
    pub fn needs_restart(self) -> bool {
        matches!(self, Self::Screen | Self::Files)
    }
}

/// Which of [`ALL`] are allowed. Not on the main thread: it asks other processes.
pub fn allowed() -> [bool; ALL.len()] {
    ALL.map(is_allowed)
}

/// Set while a new install hasn't come past the page with the permissions: until then
/// Lamhix looks into no folder that macOS asks about.
static HOLD: AtomicBool = AtomicBool::new(false);

pub fn hold(hold: bool) {
    HOLD.store(hold, Ordering::Relaxed);
}

/// Whether looking into the user's folders would have macOS ask before the tour did.
pub fn holds_files() -> bool {
    HOLD.load(Ordering::Relaxed) && !is_allowed(Permission::Files)
}

#[cfg(not(target_os = "macos"))]
pub fn is_allowed(_: Permission) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn ask(_: Permission) {}

/// Have those that only a running app can answer about ready to be looked at.
#[cfg(not(target_os = "macos"))]
pub fn prepare() {}

/// Whether the user was asked a question that still waits for an answer.
pub fn is_asking() -> bool {
    ASKING.load(Ordering::Relaxed)
}

static ASKING: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "macos")]
pub use mac::{ask, is_allowed, prepare};

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::c_void;
    use std::process::{Command, Stdio};
    use std::sync::atomic::{AtomicBool, Ordering};

    use super::Permission;
    use crate::native::open_settings_page;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }
    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AECreateDesc(kind: u32, data: *const c_void, size: isize, desc: *mut Desc) -> i16;
        fn AEDisposeDesc(desc: *mut Desc) -> i16;
        fn AEDeterminePermissionToAutomateTarget(
            target: *const Desc,
            class: u32,
            id: u32,
            ask: bool,
        ) -> i32;
    }

    /// `AEDesc`, which the system's headers pack to two bytes.
    #[repr(C, packed(2))]
    struct Desc {
        kind: u32,
        data: *mut c_void,
    }

    const SCREEN: &str =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture";
    const FILES: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles";
    const AUTOMATION: &str =
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Automation";
    /// The apps that Lamhix's commands go through.
    const ASKED: [&str; 2] = ["com.apple.finder", "com.apple.systemevents"];

    /// Both of [`ASKED`] said yes. System Events ends when nobody needs it, and can't be
    /// asked about then.
    static APPS: AtomicBool = AtomicBool::new(false);

    pub fn is_allowed(permission: Permission) -> bool {
        match permission {
            Permission::Control => crate::native::accessibility_allowed(),
            // SAFETY: no arguments; it only looks.
            Permission::Screen => unsafe { CGPreflightScreenCaptureAccess() },
            // Only an app with access to everything may read this one. Trying puts Lamhix in
            // the list of the page.
            Permission::Files => dirs::home_dir().is_some_and(|home| {
                std::fs::File::open(home.join("Library/Application Support/com.apple.TCC/TCC.db"))
                    .is_ok()
            }),
            Permission::Apps => {
                if !APPS.load(Ordering::Relaxed)
                    && ASKED
                        .iter()
                        .all(|app| permission_to_automate(app, false) == 0)
                {
                    APPS.store(true, Ordering::Relaxed);
                }
                APPS.load(Ordering::Relaxed)
            }
        }
    }

    /// Have macOS ask the user, or open the page where it is allowed with Lamhix in the list.
    pub fn ask(permission: Permission) {
        log::info!("asking for {permission:?}");
        match permission {
            // Looking whether it is allowed put Lamhix in the list. Asking for it would show a
            // question of macOS over the page, which only leads there too.
            Permission::Control => {
                is_allowed(Permission::Control);
                open_settings_page(crate::native::ACCESSIBILITY_SETTINGS);
            }
            Permission::Screen => {
                std::thread::spawn(|| {
                    // SAFETY: no arguments.
                    unsafe { CGRequestScreenCaptureAccess() };
                    // Puts Lamhix in the list, and the first time macOS shows a question
                    // with a button to it. Later it says nothing.
                    std::thread::sleep(std::time::Duration::from_secs(1));
                    if !crate::mac_windows::permission_question() {
                        open_settings_page(SCREEN);
                    }
                });
            }
            Permission::Files => {
                is_allowed(Permission::Files);
                open_settings_page(FILES);
            }
            // Asking waits for the answer.
            Permission::Apps => {
                super::ASKING.store(true, Ordering::Relaxed);
                std::thread::spawn(|| {
                    wake_system_events();
                    // Both, also when the first is refused.
                    let answers = ASKED.map(|app| permission_to_automate(app, true));
                    const REFUSED: i32 = -1743;
                    let refused = answers.contains(&REFUSED);
                    // It asks only once. After a no there is only the page.
                    if refused {
                        open_settings_page(AUTOMATION);
                    }
                    super::ASKING.store(false, Ordering::Relaxed);
                });
            }
        }
    }

    pub fn prepare() {
        if !APPS.load(Ordering::Relaxed) {
            std::thread::spawn(wake_system_events);
        }
    }

    /// Start System Events, without its window or an icon, so it can be asked about.
    fn wake_system_events() {
        let started = Command::new("/usr/bin/open")
            .args(["-g", "-j", "-b", "com.apple.systemevents"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if let Err(err) = started {
            log::warn!("could not start System Events: {err}");
        }
    }

    /// 0 when Lamhix may send it Apple events. With `ask` it waits for the user.
    fn permission_to_automate(app: &str, ask: bool) -> i32 {
        const BUNDLE_ID: u32 = u32::from_be_bytes(*b"bund");
        const ANY: u32 = u32::from_be_bytes(*b"****");
        let mut target = Desc {
            kind: 0,
            data: std::ptr::null_mut(),
        };
        // SAFETY: the bytes are copied, and what is made is given back.
        unsafe {
            let made = AECreateDesc(
                BUNDLE_ID,
                app.as_ptr().cast(),
                app.len() as isize,
                &mut target,
            );
            if made != 0 {
                return made.into();
            }
            let answer = AEDeterminePermissionToAutomateTarget(&target, ANY, ANY, ask);
            AEDisposeDesc(&mut target);
            answer
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_wait_for_the_tour_only_where_macos_would_ask() {
        assert!(!holds_files());
        hold(true);
        assert_eq!(holds_files(), !is_allowed(Permission::Files));
        hold(false);
        assert!(!holds_files());
    }
}
