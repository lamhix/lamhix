//! Asking for a file with the dialog of the system.
//!
//! On macOS that dialog is a window of Lamhix, and so are two things to look after. Lamhix
//! has to be the app in front, or the dialog is behind the others and gets no keys. And the
//! launcher, which the dialog takes the keyboard from, must hide alone: hiding the whole app
//! takes the dialog with it, which then comes back and hides the launcher at every try to
//! open it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{App, PathPromptOptions};

static OPEN: AtomicUsize = AtomicUsize::new(0);

/// Whether a dialog is open.
#[cfg(target_os = "macos")]
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed) > 0
}

/// Counts as an open dialog until it is dropped.
struct Asking;

impl Asking {
    fn new(cx: &App) -> Self {
        OPEN.fetch_add(1, Ordering::Relaxed);
        #[cfg(target_os = "macos")]
        cx.activate(true);
        #[cfg(not(target_os = "macos"))]
        let _ = cx;
        Self
    }
}

impl Drop for Asking {
    fn drop(&mut self) {
        OPEN.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Ask for files that are there; `None` if none was chosen.
pub fn open_files(
    options: PathPromptOptions,
    cx: &App,
) -> impl Future<Output = Option<Vec<PathBuf>>> + use<> {
    let asking = Asking::new(cx);
    let picked = cx.prompt_for_paths(options);
    async move {
        let picked = picked.await;
        drop(asking);
        picked.ok()?.ok()?
    }
}

/// Ask where to save a file; `None` if no place was chosen.
pub fn save_file(
    folder: &Path,
    name: &str,
    cx: &App,
) -> impl Future<Output = Option<PathBuf>> + use<> {
    let asking = Asking::new(cx);
    let picked = cx.prompt_for_new_path(folder, Some(name));
    async move {
        let picked = picked.await;
        drop(asking);
        picked.ok()?.ok()?
    }
}

/// Nothing was chosen, and the launcher doesn't come back: the app before is in front again.
pub fn leave(cx: &App) {
    #[cfg(target_os = "macos")]
    if !is_open() && !crate::native::launcher_visible() {
        cx.hide();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}
