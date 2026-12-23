//! Keeps exchange rates fresh: loads the cached ones at startup, refetches in the
//! background when they are older than half a day, checking hourly.

use std::time::Duration;

use gpui::{App, AppContext as _, Global};
use lamhix_core::currency::{FEED, MAX_AGE_SECS, Rates};
use lamhix_core::now_secs;

#[derive(Default)]
struct ExchangeRates(Option<Rates>);
impl Global for ExchangeRates {}

pub fn init(cx: &mut App) {
    let cached = Rates::cache_path().as_deref().and_then(Rates::load);
    cx.set_global(ExchangeRates(cached));
    cx.spawn(async move |cx| {
        loop {
            let stale = cx.update(|cx| {
                cx.global::<ExchangeRates>()
                    .0
                    .as_ref()
                    .is_none_or(|r| now_secs().saturating_sub(r.updated) > MAX_AGE_SECS)
            });
            if stale {
                let fetched = cx
                    .background_spawn(async {
                        let body = crate::net::agent()
                            .get(FEED)
                            .call()?
                            .body_mut()
                            .read_to_string()?;
                        let rates = Rates::from_feed(&body)?;
                        if let Some(path) = Rates::cache_path() {
                            rates.save(&path)?;
                        }
                        anyhow::Ok(rates)
                    })
                    .await;
                match fetched {
                    Ok(rates) => {
                        log::info!("exchange rates updated ({} currencies)", rates.rates.len());
                        cx.update(|cx| cx.set_global(ExchangeRates(Some(rates))));
                    }
                    Err(err) => log::warn!("exchange rates: {err:#}"),
                }
            }
            cx.background_executor()
                .timer(Duration::from_secs(60 * 60))
                .await;
        }
    })
    .detach();
}

pub fn get(cx: &App) -> Option<&Rates> {
    cx.try_global::<ExchangeRates>()
        .and_then(|rates| rates.0.as_ref())
}
