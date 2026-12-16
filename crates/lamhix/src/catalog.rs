//! App-wide state that outlives the launcher window: the app list and frecency.
//! Kept outside the window so reopening it never rescans the disk.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, Global};
use lamhix_core::{AppEntry, Frecency};

pub struct Catalog {
    pub apps: Arc<Vec<AppEntry>>,
    pub frecency: Frecency,
    frecency_path: Option<PathBuf>,
}

impl Catalog {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let frecency_path = Frecency::default_path();
        let frecency = frecency_path
            .as_deref()
            .map(Frecency::load)
            .unwrap_or_default();
        let this = Self {
            apps: Arc::new(Vec::new()),
            frecency,
            frecency_path,
        };
        Self::rescan(cx);
        this
    }

    /// Scan installed apps on a background thread, then swap the list in.
    pub fn rescan(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let started = std::time::Instant::now();
            let apps = cx.background_spawn(async { lamhix_core::discover() }).await;
            log::info!("found {} apps in {:?}", apps.len(), started.elapsed());
            this.update(cx, |this, cx| {
                this.apps = Arc::new(apps);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn record_launch(&mut self, id: &str) {
        self.frecency.record(id, lamhix_core::now_secs());
        if let Some(path) = &self.frecency_path
            && let Err(err) = self.frecency.save(path)
        {
            log::warn!("could not save frecency: {err:#}");
        }
    }
}

pub struct GlobalCatalog(pub Entity<Catalog>);
impl Global for GlobalCatalog {}

pub fn init(cx: &mut App) {
    let catalog = cx.new(Catalog::new);
    cx.set_global(GlobalCatalog(catalog));
}

pub fn get(cx: &App) -> Entity<Catalog> {
    cx.global::<GlobalCatalog>().0.clone()
}
