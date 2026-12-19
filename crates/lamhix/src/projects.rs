//! Loads the code editors' recent folders in the background at startup and every few
//! minutes, so a folder opened a moment ago is there the next time the launcher opens.

use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::projects::{Project, load_all};

#[derive(Default)]
struct Projects(Vec<Project>);
impl Global for Projects {}

pub fn init(cx: &mut App) {
    cx.set_global(Projects::default());
    cx.spawn(async move |cx| {
        loop {
            let found = cx.background_spawn(async { load_all() }).await;
            log::info!("{} recent projects", found.len());
            cx.update(|cx| cx.set_global(Projects(found)));
            cx.background_executor()
                .timer(Duration::from_secs(3 * 60))
                .await;
        }
    })
    .detach();
}

pub fn get(cx: &App) -> &[Project] {
    cx.try_global::<Projects>().map_or(&[], |p| p.0.as_slice())
}
