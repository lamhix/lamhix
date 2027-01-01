use std::time::Duration;

use gpui::{App, AppContext as _, Task};
use lamhix_core::adjust::{self, Here};
use lamhix_core::ai::Provider;
use lamhix_core::commands::Command;
use lamhix_core::preferences as prefs;
use lamhix_core::steps::{self, Plan, Step};
use lamhix_core::{Action, AppEntry, Item, now_secs, shortcuts};

use crate::app_control::{Then, failed};
use crate::{autostart, catalog, launcher, move_windows, native, plugin_host, workspace};

const BETWEEN: Duration = Duration::from_millis(150);

pub fn work_out(typed: &str, cx: &App) -> Task<Plan> {
    if adjust::holds_key(typed) {
        return Task::ready(Plan::Problem(adjust::KEY.into()));
    }
    let question = steps::question(typed);
    cx.spawn(async move |cx| {
        let starts = cx.background_spawn(async { autostart::is_enabled() }).await;
        let asked = cx.update(|cx| {
            let doc = settings(cx)?;
            let apps = apps_by_use(cx);
            let names = steps::app_names(apps.iter().collect());
            let instructions = steps::instructions(&doc, starts, &names);
            Ok::<_, String>(crate::ai::answer(instructions, question, cx))
        });
        let answer = match asked {
            Ok(answer) => answer.await.and_then(|answer| steps::read(&answer)),
            Err(problem) => Err(problem),
        };
        let answer = match answer {
            Ok(answer) => answer,
            Err(problem) => {
                log::debug!("the AI made no steps of it: {problem}");
                return Plan::Problem(problem);
            }
        };
        let models = match answer.needs_models() {
            true => cx.update(|cx| crate::ai::all_models(cx)).await,
            false => Vec::new(),
        };
        let plan = cx.update(|cx| plan(&answer, starts, &models, cx));
        log::debug!("the AI made this of it: {plan:?}");
        plan.unwrap_or_else(Plan::Problem)
    })
}

fn plan(
    answer: &steps::Answer,
    starts_at_login: bool,
    models: &[(Provider, Vec<lamhix_core::ai::Model>)],
    cx: &App,
) -> Result<Plan, String> {
    let doc = settings(cx)?;
    let apps = catalog::get(cx).read(cx).apps.clone();
    let mut here = Here {
        apps: &apps,
        find: &mut |name| launcher::find_items(name, cx),
        title: &|id| launcher::item_title(id, cx),
        check_keys: &|keys, id, doc| crate::hotkey::check(keys, id, doc, cx),
        models,
        installed: plugin_host::list(cx),
        starts_at_login,
    };
    Ok(answer.plan(&doc, &mut here))
}

fn apps_by_use(cx: &App) -> Vec<AppEntry> {
    let catalog = catalog::get(cx).read(cx);
    let now = now_secs();
    let mut apps = catalog.apps.to_vec();
    let used = |app: &AppEntry| catalog.frecency.score(&app.id, now);
    apps.sort_by(|a, b| used(b).total_cmp(&used(a)));
    apps
}

fn settings(cx: &App) -> Result<prefs::Document, String> {
    let path = crate::config::path(cx).ok_or("There is no settings folder.")?;
    prefs::load(&path).map_err(|_| "settings.toml has a mistake. Fix it first.".into())
}

pub fn run(steps: Vec<Step>, cx: &mut App) {
    let mut arranged = Vec::new();
    let mut others = Vec::new();
    for step in steps {
        match step {
            Step::Arrange(app, _, placement) => arranged.push((app, placement)),
            Step::Change(_) => {}
            other => others.push(other),
        }
    }
    let moves_window = |step: &Step| matches!(step, Step::Run(item, _) if matches!(item.action, Action::Run(Command::Place(_))));
    let (moves, others): (Vec<Step>, Vec<Step>) = others.into_iter().partition(moves_window);
    cx.spawn(async move |cx| {
        for step in moves {
            cx.update(|cx| run_one(&step, cx));
            cx.background_executor().timer(BETWEEN).await;
        }
        cx.update(|cx| arrange(&arranged, cx));
        for step in others {
            let times = match &step {
                Step::Run(_, times) => *times,
                _ => 1,
            };
            for _ in 0..times {
                cx.update(|cx| run_one(&step, cx));
                cx.background_executor().timer(BETWEEN).await;
            }
        }
    })
    .detach();
}

fn arrange(arranged: &[(Box<AppEntry>, lamhix_core::placement::Placement)], cx: &mut App) {
    if arranged.is_empty() {
        return;
    }
    let apps: Vec<_> = arranged
        .iter()
        .map(|(app, placement)| (&**app, *placement))
        .collect();
    let gaps = crate::config::get(cx).gaps();
    let gaps = gaps.scaled(native::display_scale((0, 0)));
    let spots = steps::spots(&apps, &native::displays(), gaps);
    let names: Vec<&str> = apps.iter().map(|(app, _)| app.name.as_str()).collect();
    let names = names.join(", ");
    if let Err(err) = workspace::open_spots(&names, spots, cx) {
        failed(format!("Could not place {names}"), &err);
    }
}

fn run_one(step: &Step, cx: &mut App) {
    log::info!("step: {}", step.title());
    match step {
        Step::Quit(app) => crate::app_control::quit((**app).clone(), Then::Nothing, cx),
        Step::Restart(app) => crate::app_control::quit((**app).clone(), Then::Launch, cx),
        Step::Run(item, _) => run_item(item, cx),
        Step::Change(_) | Step::Arrange(..) => {}
    }
}

fn run_item(item: &Item, cx: &mut App) {
    let result = match &item.action {
        Action::Run(Command::Place(placement)) => {
            move_windows::run(move_windows::order(*placement, false, cx));
            Ok(())
        }
        Action::Run(Command::ClearClipboard) => {
            crate::clipboard_watch::clear(cx);
            Ok(())
        }
        _ => launcher::run_item(item, cx),
    };
    match result {
        Ok(()) if shortcuts::allowed(item) => {
            catalog::get(cx).update(cx, |catalog, _| catalog.record_launch(&item.id))
        }
        Ok(()) => {}
        Err(err) => failed(
            format!("Could not {} {}", item.action.verb(), item.title),
            &err,
        ),
    }
}
