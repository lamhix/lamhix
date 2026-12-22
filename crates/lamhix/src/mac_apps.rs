//! An app's processes on macOS: asking them to quit, ending them, and moving the app to
//! the Trash.

use lamhix_core::AppEntry;
use lamhix_core::uninstall::Uninstall;

use crate::mac_windows::{bundle_of, pid_of, workspace};
use crate::objc::{self, Id, class, items, send, send3, string};

fn running(pid: u32) -> Id {
    // SAFETY: null for a pid that is gone, which answers null to everything.
    unsafe {
        send(
            class(c"NSRunningApplication"),
            c"runningApplicationWithProcessIdentifier:",
            pid as usize,
        )
    }
}

/// The processes of an app; none for Lamhix and for the Finder, which is the desktop.
pub fn processes(app: &AppEntry) -> Vec<u32> {
    let _pool = objc::Pool::new();
    let id = app.id.to_lowercase();
    if id.ends_with("/finder.app") {
        return Vec::new();
    }
    // SAFETY: an NSArray of NSRunningApplication.
    let pids: Vec<i32> = unsafe {
        items(send(workspace(), c"runningApplications", 0))
            .into_iter()
            .map(pid_of)
            .collect()
    };
    pids.into_iter()
        .filter(|&pid| pid > 0 && pid as u32 != std::process::id())
        .filter(|&pid| bundle_of(pid).is_some_and(|bundle| bundle.to_lowercase() == id))
        .map(|pid| pid as u32)
        .collect()
}

/// As Cmd+Q would; the app may ask about unsaved work.
pub fn ask_to_quit(pids: &[u32]) {
    let _pool = objc::Pool::new();
    for &pid in pids {
        // SAFETY: a method without arguments.
        unsafe { send(running(pid), c"terminate", 0) };
    }
}

pub fn end(pids: &[u32]) -> anyhow::Result<()> {
    let _pool = objc::Pool::new();
    let mut ended = pids.is_empty();
    for &pid in pids {
        // SAFETY: a method without arguments that returns a BOOL, in the low byte.
        ended |= unsafe { send(running(pid), c"forceTerminate", 0) as usize & 0xff != 0 };
    }
    anyhow::ensure!(ended, "macOS did not allow it");
    Ok(())
}

/// Apps you put there yourself, not the ones that come with macOS.
pub fn uninstaller(app: &AppEntry) -> Option<Uninstall> {
    let path = &app.id;
    let own = dirs::home_dir().map(|home| format!("{}/", home.display()));
    let yours =
        path.starts_with("/Applications/") || own.is_some_and(|home| path.starts_with(&home));
    let lamhix = std::env::current_exe().is_ok_and(|exe| exe.starts_with(path));
    (yours && !lamhix && path.ends_with(".app") && std::path::Path::new(path).is_dir())
        .then(|| Uninstall::Trash { path: path.clone() })
}

pub fn move_to_trash(path: &str) -> anyhow::Result<()> {
    let _pool = objc::Pool::new();
    let mut error: Id = std::ptr::null_mut();
    // SAFETY: the error is only written where there is one, and freed with the pool.
    let moved = unsafe {
        let url = send(class(c"NSURL"), c"fileURLWithPath:", string(path) as usize);
        let files = send(class(c"NSFileManager"), c"defaultManager", 0);
        send3(
            files,
            c"trashItemAtURL:resultingItemURL:error:",
            url as usize,
            0,
            &raw mut error as usize,
        ) as usize
            & 0xff
            != 0
    };
    // SAFETY: an NSError or null.
    let why = unsafe { objc::text(send(error, c"localizedDescription", 0)) };
    anyhow::ensure!(moved, "{why}");
    log::info!("moved {path} to the Trash");
    Ok(())
}
