//! Builds the file indexes in the background a few seconds after startup: the home folder,
//! refreshed every quarter of an hour, then the rest of the computer, which changes less
//! and takes longer, every two hours.

use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::files::{FileIndex, Place};

const REFRESH: Duration = Duration::from_secs(15 * 60);
/// Refreshes of the home folder for each one of the rest.
const ROUNDS: usize = 8;

/// The home folder's index, then the rest of the computer's.
#[derive(Default)]
struct Files(Vec<Arc<FileIndex>>);
impl Global for Files {}

pub fn init(cx: &mut App) {
    cx.set_global(Files::default());
    cx.spawn(async move |cx| {
        // Let startup and the first open finish first.
        cx.background_executor().timer(Duration::from_secs(3)).await;
        while crate::permissions::holds_files() {
            cx.background_executor().timer(Duration::from_secs(1)).await;
        }
        for round in (0..ROUNDS).cycle() {
            let home = cx
                .background_spawn(async { FileIndex::build(&Place::home(), &[]) })
                .await;
            cx.update(|cx| set(0, home, cx));
            if round == 0 {
                let rest = cx
                    .background_spawn(async {
                        FileIndex::build(&Place::elsewhere(), &Place::home())
                    })
                    .await;
                cx.update(|cx| set(1, rest, cx));
            }
            cx.background_executor().timer(REFRESH).await;
        }
    })
    .detach();
}

fn set(place: usize, index: FileIndex, cx: &mut App) {
    let files = &mut cx.global_mut::<Files>().0;
    match files.get_mut(place) {
        Some(old) => *old = Arc::new(index),
        None => files.push(Arc::new(index)),
    }
}

pub fn get(cx: &App) -> &[Arc<FileIndex>] {
    cx.try_global::<Files>().map_or(&[], |files| &files.0)
}
