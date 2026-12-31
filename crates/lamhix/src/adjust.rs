use gpui::App;
use lamhix_core::adjust::{self, Change, More};
use lamhix_core::ai::Provider;

use crate::{autostart, launcher, native, plugin_host};

pub fn make(changes: Vec<Change>, cx: &mut App) -> Vec<Change> {
    let failed = |title: &str, err: &anyhow::Error| {
        log::error!("{title}: {err:#}");
        native::notify("Could not change it".into(), format!("{title}. {err:#}"));
    };
    if changes.iter().any(|change| !change.parts.is_empty())
        && let Err(err) = crate::config::change(cx, |doc| adjust::write(&changes, doc))
    {
        failed("The settings", &err);
        return Vec::new();
    }
    let mut made = Vec::new();
    for change in changes {
        let result = match &change.more {
            None => Ok(()),
            Some(More::StartAtLogin(on)) => {
                let result = autostart::set_enabled(*on);
                crate::tray::sync(cx);
                result
            }
            Some(More::Install(id)) => plugin_host::install(id, cx),
            Some(More::Remove(id)) => plugin_host::remove(id, cx).map(|()| {
                let kind = lamhix_core::undo::Kind::Extension(id.clone());
                crate::undo::add(change.title.clone(), kind, cx);
            }),
        };
        match result {
            Ok(()) => {
                log::info!("changed as asked: {}", change.title);
                made.push(change);
            }
            Err(err) => failed(&change.title, &err),
        }
    }
    let changed = |key: &str| {
        let mut parts = made.iter().flat_map(|change| &change.parts);
        parts.any(|part| part.path == [key] && part.after.is_some())
    };
    if changed("mouse_keys")
        && let Some(how) = crate::move_windows::not_allowed()
    {
        native::notify("Windows can't be moved yet".into(), how);
    }
    if changed("ai")
        && let Some(provider) = crate::config::get(cx).ai_provider()
    {
        sign_in_first(provider, cx);
    }
    made
}

fn sign_in_first(provider: Provider, cx: &App) {
    let ready = crate::ai::ready(provider, cx);
    cx.spawn(async move |cx| {
        if !matches!(ready.await, crate::ai::Ready::Yes(_)) {
            cx.update(|cx| launcher::settings_at("ai", cx));
        }
    })
    .detach();
}
