//! Builds the file index in the background a few seconds after startup, then refreshes it
//! every quarter of an hour.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::files::FileIndex;

#[derive(Default)]
struct Files(Option<Arc<FileIndex>>);
impl Global for Files {}

pub fn init(cx: &mut App) {
    cx.set_global(Files::default());
    cx.spawn(async move |cx| {
        // Let startup and the first open finish first.
        cx.background_executor().timer(Duration::from_secs(3)).await;
        loop {
            let index = cx
                .background_spawn(async { FileIndex::build(&FileIndex::default_roots()) })
                .await;
            cx.update(|cx| cx.set_global(Files(Some(Arc::new(index)))));
            cx.background_executor()
                .timer(Duration::from_secs(15 * 60))
                .await;
        }
    })
    .detach();
}

pub fn get(cx: &App) -> Option<&FileIndex> {
    cx.try_global::<Files>()
        .and_then(|files| files.0.as_deref())
}
