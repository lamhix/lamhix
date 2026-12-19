//! App-wide state that outlives the launcher window: the app list, icons and frecency.
//! Kept outside the window so showing it never touches the disk.
//!
//! Startup order: the cached app list is read synchronously (well under a millisecond),
//! so the very first frame already has results. Icons and a fresh scan follow in the
//! background and swap in when ready.

use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, BgraImage, Context, Entity, Global, ImageFrame, ImageSource, RenderImage,
};
use lamhix_core::{AppEntry, Frecency, Icon, app_cache, icons};

/// Icon edge in pixels: twice the drawn size, so they stay sharp on HiDPI screens.
/// Icon edge in pixels for the screen's scale: rows draw them 30 points wide, so 32 at
/// 100 %, 48 at 150 %, 64 at 200 %. Bigger ones would only cost memory (196 icons at 64
/// are 3.2 MB, at 32 under 1 MB).
fn icon_pixels() -> u32 {
    let scale = crate::native::screen_scale();
    ((30. * scale / 8.).ceil() as u32 * 8).clamp(32, 128)
}

pub struct Catalog {
    pub apps: Arc<Vec<AppEntry>>,
    /// Keyed by [`AppEntry::id`].
    pub icons: Rc<HashMap<String, ImageSource>>,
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
        let cached = app_cache::default_cache_path()
            .as_deref()
            .and_then(app_cache::load_cache)
            .unwrap_or_default();
        log::info!("{} apps from cache", cached.len());
        let this = Self {
            apps: Arc::new(cached),
            icons: Rc::default(),
            frecency,
            frecency_path,
        };
        Self::load_icons(cx, this.apps.clone());
        Self::rescan(cx);
        this
    }

    /// Scan installed apps on a background thread, then swap the list in if it changed.
    pub fn rescan(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let apps = cx
                .background_spawn(async {
                    let apps = lamhix_core::discover();
                    if let Some(path) = app_cache::default_cache_path()
                        && let Err(err) = app_cache::save_cache(&path, &apps)
                    {
                        log::warn!("could not save app cache: {err:#}");
                    }
                    apps
                })
                .await;
            log::info!("scanned {} apps in {:?}", apps.len(), started.elapsed());
            let changed = this
                .update(cx, |this, cx| {
                    if *this.apps == apps {
                        return None;
                    }
                    this.apps = Arc::new(apps);
                    cx.notify();
                    Some(this.apps.clone())
                })
                .ok()
                .flatten();
            if let Some(apps) = changed {
                this.update(cx, |_, cx| Self::load_icons(cx, apps)).ok();
            }
        })
        .detach();
    }

    /// Load icons (disk cache first, then the OS) and turn them into GPU-ready images.
    fn load_icons(cx: &mut Context<Self>, apps: Arc<Vec<AppEntry>>) {
        if apps.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let started = Instant::now();
            let icons = cx
                .background_spawn(async move {
                    let cache = icons::default_cache_dir();
                    let loaded = lamhix_core::load_icons(&apps, icon_pixels(), cache.as_deref());
                    apps.iter()
                        .zip(loaded)
                        .filter_map(|(app, icon)| Some((app.id.clone(), decode(icon?)?)))
                        .collect::<Vec<_>>()
                })
                .await;
            // `ImageSource` isn't `Send`; wrap the decoded images on this thread.
            let icons: HashMap<String, ImageSource> = icons
                .into_iter()
                .map(|(id, icon)| (id, icon.into()))
                .collect();
            log::info!("loaded {} icons in {:?}", icons.len(), started.elapsed());
            this.update(cx, |this, cx| {
                this.icons = Rc::new(icons);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub fn record_launch(&mut self, id: &str) {
        self.change_frecency(|frecency| frecency.record(id, lamhix_core::now_secs()));
    }

    /// Change usage or pins and save them.
    pub fn change_frecency(&mut self, change: impl FnOnce(&mut lamhix_core::Frecency)) {
        change(&mut self.frecency);
        if let Some(path) = &self.frecency_path
            && let Err(err) = self.frecency.save(path)
        {
            log::warn!("could not save frecency: {err:#}");
        }
    }
}

/// An icon decoded off the UI thread.
enum Decoded {
    Pixels(Arc<RenderImage>),
    File(PathBuf),
}

impl From<Decoded> for ImageSource {
    fn from(icon: Decoded) -> Self {
        match icon {
            Decoded::Pixels(image) => ImageSource::Render(image),
            Decoded::File(path) => ImageSource::from(path),
        }
    }
}

fn decode(icon: Icon) -> Option<Decoded> {
    match icon {
        Icon::Bgra {
            width,
            height,
            pixels,
            premultiplied,
        } => {
            let image = if premultiplied {
                BgraImage::from_premultiplied_bgra(width, height, pixels)
            } else {
                BgraImage::from_bgra(width, height, pixels)
            }
            .ok()?;
            let frame = ImageFrame {
                image,
                delay: Duration::ZERO,
            };
            Some(Decoded::Pixels(Arc::new(RenderImage::from_frames([frame]))))
        }
        Icon::File(path) => Some(Decoded::File(path)),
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
