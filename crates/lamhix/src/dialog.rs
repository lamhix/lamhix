use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::{App, PathPromptOptions};

static OPEN: AtomicUsize = AtomicUsize::new(0);

#[cfg(target_os = "macos")]
pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed) > 0
}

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

pub fn leave(cx: &App) {
    #[cfg(target_os = "macos")]
    if !is_open() && !crate::native::launcher_visible() {
        cx.hide();
    }
    #[cfg(not(target_os = "macos"))]
    let _ = cx;
}
