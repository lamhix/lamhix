//! Running timers (started from the launcher), with a system notification when one ends.

use std::time::Duration;

use gpui::{App, Global};
use lamhix_core::now_secs;
use lamhix_core::timers::{Timer, format_seconds};
use lamhix_core::undo::Kind;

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
    log::info!("timer {id} started: {}", format_seconds(seconds));
    go_on(
        Timer {
            id,
            label,
            ends_at: now_secs() + seconds,
            seconds,
        },
        cx,
    );
}

/// Run a timer until it ends, a cancelled one too. One that is over by now ends at once.
pub fn go_on(timer: Timer, cx: &mut App) {
    let (id, left) = (timer.id, timer.ends_at.saturating_sub(now_secs()));
    cx.default_global::<Timers>().running.push(timer);
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_secs(left))
            .await;
        cx.update(|cx| finish(id, cx));
    })
    .detach();
}

pub fn cancel(id: u64, cx: &mut App) {
    let running = &mut cx.default_global::<Timers>().running;
    let Some(at) = running.iter().position(|timer| timer.id == id) else {
        return;
    };
    let timer = running.remove(at);
    log::info!("timer {id} cancelled");
    let title = match timer.label.as_str() {
        "" => format!("Cancelled the {} timer", format_seconds(timer.seconds)),
        label => format!("Cancelled the timer “{label}”"),
    };
    crate::undo::add(title, Kind::Timer(timer), cx);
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
    crate::native::notify(title, body);
}
