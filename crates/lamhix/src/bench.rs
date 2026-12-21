//! `lamhix bench [file]`: opens the launcher the way a user does and measures what they
//! feel: the first open after starting, opening again right away, opening after it has
//! waited hidden and given its memory back (the usual hotkey case), building results for
//! typical searches, and memory once it settles (and after trimming, as when it waits
//! hidden). Writes JSON to `file`
//! (default `lamhix-bench.json`) and quits. CI runs it on every push.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{App, AsyncApp};

use crate::launcher;

/// Searches a user types: an app prefix, a word, maths, a command, a miss.
const QUERIES: &[&str] = &["c", "chr", "settings", "(2^10 + 24) * 3", "lock", "qwzx"];
const WARM_SHOWS: usize = 15;
const IDLE_SHOWS: usize = 7;

pub fn out_path(arg: Option<&str>) -> PathBuf {
    PathBuf::from(arg.unwrap_or("lamhix-bench.json"))
}

pub fn run(started: Instant, out: PathBuf, cx: &mut App) {
    launcher::toggle(started, cx);
    cx.spawn(async move |cx| {
        let report = measure(cx).await;
        match std::fs::write(&out, &report) {
            Ok(()) => log::info!("bench written to {}", out.display()),
            Err(err) => log::error!("could not write {}: {err}", out.display()),
        }
        println!("{report}");
        cx.update(|cx| cx.quit());
    })
    .detach();
}

async fn sleep(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(ms))
        .await;
}

/// The next painted show, or `None` after 20 seconds.
async fn next_frame(cx: &mut AsyncApp) -> Option<Duration> {
    for _ in 0..2000 {
        if let Some(elapsed) = cx.update(launcher::take_last_open) {
            return Some(elapsed);
        }
        sleep(cx, 10).await;
    }
    None
}

fn ms(d: Duration) -> f64 {
    (d.as_secs_f64() * 100_000.0).round() / 100.0
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len() / 2).copied()
}

async fn measure(cx: &mut AsyncApp) -> String {
    let cold = next_frame(cx).await;

    // Wait for the app scan, so searches rank a real list.
    for _ in 0..300 {
        if cx.update(launcher::app_count) > 0 {
            break;
        }
        sleep(cx, 50).await;
    }
    let apps = cx.update(launcher::app_count);

    let mut warm = Vec::new();
    for _ in 0..WARM_SHOWS {
        cx.update(launcher::hide);
        sleep(cx, 120).await;
        cx.update(|cx| {
            launcher::take_last_open(cx);
            launcher::show(Instant::now(), cx);
        });
        if let Some(elapsed) = next_frame(cx).await {
            warm.push(ms(elapsed));
        }
    }

    // Opening after it waited: hidden long enough to trim, so memory comes back on the way.
    let mut idle_opens = Vec::new();
    for _ in 0..IDLE_SHOWS {
        cx.update(launcher::hide);
        sleep(cx, 300).await;
        crate::native::trim_memory();
        sleep(cx, 2000).await;
        cx.update(|cx| {
            launcher::take_last_open(cx);
            launcher::show(Instant::now(), cx);
        });
        if let Some(elapsed) = next_frame(cx).await {
            idle_opens.push(ms(elapsed));
        }
    }

    let mut searches = Vec::new();
    for query in QUERIES {
        // The best of three: the first run warms caches no user waits on twice.
        let best = (0..3)
            .filter_map(|_| cx.update(|cx| launcher::timed_search(query, cx)))
            .min();
        if let Some(best) = best {
            searches.push(format!("    {:?}: {}", query, ms(best)));
        }
    }

    // Let background loading (file index, bookmarks) settle, then read memory.
    sleep(cx, 3000).await;
    let mb = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    let memory = lamhix_core::processes::own_memory().map(mb);
    let private = lamhix_core::processes::own_private_memory().map(mb);
    // What is left while it waits hidden (the launcher trims after a while; here at once).
    crate::native::trim_memory();
    sleep(cx, 1000).await;
    let idle = lamhix_core::processes::own_memory().map(mb);

    let number = |v: Option<f64>| v.map_or("null".to_string(), |v| format!("{v:.2}"));
    format!(
        "{{\n  \"os\": {:?},\n  \"apps\": {apps},\n  \"cold_open_ms\": {},\n  \"warm_open_median_ms\": {},\n  \"warm_open_max_ms\": {},\n  \"idle_open_median_ms\": {},\n  \"idle_open_max_ms\": {},\n  \"search_ms\": {{\n{}\n  }},\n  \"memory_mb\": {},\n  \"private_memory_mb\": {},\n  \"idle_memory_mb\": {}\n}}",
        std::env::consts::OS,
        number(cold.map(ms)),
        number(median(warm.clone())),
        number(warm.iter().copied().reduce(f64::max)),
        number(median(idle_opens.clone())),
        number(idle_opens.iter().copied().reduce(f64::max)),
        searches.join(",\n"),
        number(memory),
        number(private),
        number(idle),
    )
}
