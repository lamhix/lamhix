//! Running timers (started from the launcher), with a system notification when one ends.

use std::time::Duration;

use gpui::{App, Global};
use lamhix_core::now_secs;
use lamhix_core::timers::{Timer, format_seconds};

#[derive(Default)]
struct Timers {
    running: Vec<Timer>,
    next_id: u64,
}
impl Global for Timers {}

pub fn running(cx: &App) -> &[Timer] {
    cx.try_global::<Timers>()
        .map_or(&[], |timers| timers.running.as_slice())
}

pub fn start(seconds: u64, label: String, cx: &mut App) {
    let timers = cx.default_global::<Timers>();
    timers.next_id += 1;
    let id = timers.next_id;
    timers.running.push(Timer {
        id,
        label,
        ends_at: now_secs() + seconds,
        seconds,
    });
    log::info!("timer {id} started: {}", format_seconds(seconds));
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(seconds))
            .await;
        cx.update(|cx| finish(id, cx));
    })
    .detach();
}

pub fn cancel(id: u64, cx: &mut App) {
    cx.default_global::<Timers>().running.retain(|t| t.id != id);
    log::info!("timer {id} cancelled");
}

fn finish(id: u64, cx: &mut App) {
    let timers = cx.default_global::<Timers>();
    let Some(index) = timers.running.iter().position(|t| t.id == id) else {
        return; // cancelled
    };
    let timer = timers.running.remove(index);
    let title = if timer.label.is_empty() {
        "Time's up".to_string()
    } else {
        format!("Time's up: {}", timer.label)
    };
    let body = format!("Your {} timer is done.", format_seconds(timer.seconds));
    log::info!("timer {id} done");
    std::thread::spawn(move || {
        if let Err(err) = notify_rust::Notification::new()
            .summary(&title)
            .body(&body)
            .appname("Lamhix")
            .show()
        {
            log::warn!("could not show the notification: {err}");
        }
    });
}
