//! Has the AI work out which settings somebody wants changed, and changes them once they say
//! so (see `lamhix_core::adjust`).

use gpui::{App, AppContext as _, Task};
use lamhix_core::adjust::{self, Change, Here, More, Plan};
use lamhix_core::ai::Provider;
use lamhix_core::preferences as prefs;

use crate::{autostart, launcher, native, plugin_host};

/// What `typed` would change.
pub fn work_out(typed: &str, cx: &App) -> Task<Plan> {
    if adjust::holds_key(typed) {
        return Task::ready(Plan::Problem(adjust::KEY.into()));
    }
    let typed = typed.to_string();
    cx.spawn(async move |cx| {
        let starts = cx.background_spawn(async { autostart::is_enabled() }).await;
        let asked = cx.update(|cx| {
            let doc = settings(cx)?;
            let question = format!("They typed:\n{typed}");
            Ok::<_, String>(crate::ai::answer(
                adjust::instructions(&doc, starts),
                question,
                cx,
            ))
        });
        let wanted = match asked {
            Ok(answer) => answer.await.and_then(|answer| adjust::read(&answer)),
            Err(problem) => Err(problem),
        };
        let wanted = match wanted {
            Ok(wanted) => wanted,
            Err(problem) => return Plan::Problem(problem),
        };
        let models = match adjust::needs_models(&wanted) {
            true => cx.update(|cx| crate::ai::all_models(cx)).await,
            false => Vec::new(),
        };
        let plan = cx.update(|cx| {
            let doc = settings(cx)?;
            let mut here = Here {
                find: &mut |name| launcher::find_items(name, cx),
                title: &|id| launcher::item_title(id, cx),
                check_keys: &|keys, id, doc| crate::hotkey::check(keys, id, doc, cx),
                models: &models,
                installed: plugin_host::list(cx),
                starts_at_login: starts,
            };
            let (changes, problems) = adjust::changes(&wanted, &doc, &mut here);
            Ok::<_, String>(Plan::Understood(changes, problems))
        });
        // The test runners in scripts/test read this line (RUST_LOG=lamhix=debug).
        log::debug!("the AI made this of it: {plan:?}");
        plan.unwrap_or_else(Plan::Problem)
    })
}

fn settings(cx: &App) -> Result<prefs::Document, String> {
    let path = crate::config::path(cx).ok_or("There is no settings folder.")?;
    prefs::load(&path).map_err(|_| "settings.toml has a mistake. Fix it first.".into())
}

/// Make these changes. Gives those that worked; what didn't is said in a notification.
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
                // The test scripts read this line.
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

/// Another AI answers now: where it needs a key, a sign-in or its program, that comes next.
fn sign_in_first(provider: Provider, cx: &App) {
    let ready = crate::ai::ready(provider, cx);
    cx.spawn(async move |cx| {
        if !matches!(ready.await, crate::ai::Ready::Yes(_)) {
            cx.update(|cx| launcher::settings_at("ai", cx));
        }
    })
    .detach();
}
