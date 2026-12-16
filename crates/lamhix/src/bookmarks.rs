//! Loads browser bookmarks in the background at startup and every ten minutes.

use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::bookmarks::{Bookmark, load_all};

#[derive(Default)]
struct Bookmarks(Vec<Bookmark>);
impl Global for Bookmarks {}

pub fn init(cx: &mut App) {
    cx.set_global(Bookmarks::default());
    cx.spawn(async move |cx| {
        loop {
            let found = cx.background_spawn(async { load_all() }).await;
            log::info!("{} bookmarks", found.len());
            cx.update(|cx| cx.set_global(Bookmarks(found)));
            cx.background_executor()
                .timer(Duration::from_secs(10 * 60))
                .await;
        }
    })
    .detach();
}

pub fn get(cx: &App) -> &[Bookmark] {
    cx.try_global::<Bookmarks>().map_or(&[], |b| b.0.as_slice())
}
