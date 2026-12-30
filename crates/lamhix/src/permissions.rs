use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Permission {
    Control,
    Screen,
    Files,
    Apps,
}

pub const ALL: [Permission; 4] = [
    Permission::Control,
    Permission::Screen,
    Permission::Files,
    Permission::Apps,
];

impl Permission {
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

    pub fn is_a_question(self) -> bool {
        self == Self::Apps
    }

    pub fn needs_restart(self) -> bool {
        matches!(self, Self::Screen | Self::Files)
    }
}

pub fn allowed() -> [bool; ALL.len()] {
    ALL.map(is_allowed)
}

static HOLD: AtomicBool = AtomicBool::new(false);

pub fn hold(hold: bool) {
    HOLD.store(hold, Ordering::Relaxed);
}

pub fn holds_files() -> bool {
    HOLD.load(Ordering::Relaxed) && !is_allowed(Permission::Files)
}

#[cfg(not(target_os = "macos"))]
pub fn is_allowed(_: Permission) -> bool {
    true
}

#[cfg(not(target_os = "macos"))]
pub fn ask(_: Permission) {}

#[cfg(not(target_os = "macos"))]
pub fn prepare() {}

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
    const ASKED: [&str; 2] = ["com.apple.finder", "com.apple.systemevents"];

    static APPS: AtomicBool = AtomicBool::new(false);

    pub fn is_allowed(permission: Permission) -> bool {
        match permission {
            Permission::Control => crate::native::accessibility_allowed(),
            // SAFETY: no arguments; it only looks.
            Permission::Screen => unsafe { CGPreflightScreenCaptureAccess() },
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

    pub fn ask(permission: Permission) {
        log::info!("asking for {permission:?}");
        match permission {
            Permission::Control => {
                is_allowed(Permission::Control);
                open_settings_page(crate::native::ACCESSIBILITY_SETTINGS);
            }
            Permission::Screen => {
                std::thread::spawn(|| {
                    // SAFETY: no arguments.
                    unsafe { CGRequestScreenCaptureAccess() };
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
            Permission::Apps => {
                super::ASKING.store(true, Ordering::Relaxed);
                std::thread::spawn(|| {
                    wake_system_events();
                    let answers = ASKED.map(|app| permission_to_automate(app, true));
                    const REFUSED: i32 = -1743;
                    let refused = answers.contains(&REFUSED);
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
