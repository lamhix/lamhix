//! Print what app discovery and icon loading find on this machine, with timings.
//! `cargo run -p lamhix-core --example list_apps -- --all` lists every app.

use std::time::Instant;

fn main() {
    let started = Instant::now();
    let apps = lamhix_core::discover();
    let discovered = started.elapsed();

    let started = Instant::now();
    let cache = lamhix_core::icons::default_cache_dir();
    let icons = lamhix_core::load_icons(&apps, 64, cache.as_deref());
    let iconed = started.elapsed();

    if std::env::args().any(|a| a == "--all") {
        for (app, icon) in apps.iter().zip(&icons) {
            let mark = if icon.is_some() { "icon" } else { "    " };
            let kind = if app.packaged { "store" } else { "     " };
            println!("{mark} {kind} {:<40} {}", app.name, app.id);
        }
    }
    let packaged = apps.iter().filter(|a| a.packaged).count();
    let with_icon = icons.iter().filter(|i| i.is_some()).count();
    println!(
        "{} apps ({packaged} packaged) in {discovered:?}; {with_icon} icons in {iconed:?}",
        apps.len()
    );
}
