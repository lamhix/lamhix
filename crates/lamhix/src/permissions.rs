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

    fn name(self) -> &'static str {
        match self {
            Self::Control => "control",
            Self::Screen => "screen",
            Self::Files => "files",
            Self::Apps => "apps",
        }
    }

    pub fn is_a_question(self) -> bool {
        self == Self::Apps
    }

    pub fn needs_restart(self) -> bool {
        matches!(self, Self::Screen | Self::Files)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    No,
    AfterRestart,
    Yes,
}

pub fn access(permission: Permission) -> Access {
    if is_allowed(permission) {
        return Access::Yes;
    }
    match permission.needs_restart() && is_allowed_to_a_new_start(permission) {
        true => Access::AfterRestart,
        false => Access::No,
    }
}

pub fn all_access() -> [Access; ALL.len()] {
    ALL.map(access)
}

pub fn command_line(name: Option<&str>) -> i32 {
    let asked = ALL.into_iter().find(|one| Some(one.name()) == name);
    match asked.map(is_allowed) {
        Some(true) => 0,
        Some(false) => 1,
        None => 2,
    }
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
fn is_allowed_to_a_new_start(_: Permission) -> bool {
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
use mac::is_allowed_to_a_new_start;
#[cfg(target_os = "macos")]
pub use mac::{ask, is_allowed, prepare};

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CString, c_char, c_void};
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

    pub fn is_allowed_to_a_new_start(permission: Permission) -> bool {
        use std::os::unix::ffi::OsStrExt as _;
        let Ok(lamhix) = std::env::current_exe() else {
            return false;
        };
        let words = [
            lamhix.as_os_str().as_bytes(),
            b"allowed",
            permission.name().as_bytes(),
        ];
        let Ok(words) = words
            .map(CString::new)
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
        else {
            return false;
        };
        unsafe { run_on_its_own(&words) == Some(0) }
    }

    unsafe fn run_on_its_own(words: &[CString]) -> Option<i32> {
        type Disclaim = unsafe extern "C" fn(*mut libc::posix_spawnattr_t, i32) -> i32;
        let mut args: Vec<*mut c_char> =
            words.iter().map(|word| word.as_ptr().cast_mut()).collect();
        args.push(std::ptr::null_mut());
        unsafe {
            let mut how: libc::posix_spawnattr_t = std::mem::zeroed();
            if libc::posix_spawnattr_init(&mut how) != 0 {
                return None;
            }
            let disclaim = libc::dlsym(
                libc::RTLD_DEFAULT,
                c"responsibility_spawnattrs_setdisclaim".as_ptr(),
            );
            if !disclaim.is_null() {
                std::mem::transmute::<*mut c_void, Disclaim>(disclaim)(&mut how, 1);
            }
            let mut child = 0;
            let started = libc::posix_spawn(
                &mut child,
                args[0],
                std::ptr::null(),
                &how,
                args.as_ptr(),
                *libc::_NSGetEnviron(),
            );
            libc::posix_spawnattr_destroy(&mut how);
            let mut ended = 0;
            let done = started == 0 && libc::waitpid(child, &mut ended, 0) == child;
            (done && libc::WIFEXITED(ended)).then(|| libc::WEXITSTATUS(ended))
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
