//! Does the scheduled tasks at their times (see `lamhix_core::tasks`), and those that were
//! missed while the computer was off or asleep once it is on again.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Global, Task as Work};
use jiff::tz::TimeZone;
use lamhix_core::ai::{Choice, Event, Turn};
use lamhix_core::commands::{self, Command};
use lamhix_core::items::Action;
use lamhix_core::now_secs;
use lamhix_core::script_commands::Output;
use lamhix_core::tasks::{self, Asked, LATE, Last, NOTICE, Task, Went, What};
use lamhix_core::undo::{self, Kind};

use crate::{chat, native};

/// Seconds between two looks at the clock: the time asleep doesn't count for a timer.
const LOOK: i64 = 30;
/// Seconds to let the computer find its network after a start or a sleep.
const SETTLE: Duration = Duration::from_secs(20);

#[derive(Default)]
struct Tasks {
    list: Vec<Task>,
    next_id: u64,
    /// The scripts and questions that aren't finished.
    running: HashSet<u64>,
    /// Those that were announced, and when they are done.
    announced: HashMap<u64, i64>,
    /// Nothing is done for [`SETTLE`] after this. The clock may be set right in that time,
    /// so it doesn't go by it.
    back: Option<Instant>,
    watching: Option<Work<()>>,
    saving: Option<Work<()>>,
}
impl Global for Tasks {}

fn path() -> Option<PathBuf> {
    lamhix_core::data_dir().map(|dir| dir.join("tasks.json"))
}

fn now() -> i64 {
    now_secs() as i64
}

pub fn list(cx: &App) -> &[Task] {
    cx.try_global::<Tasks>().map_or(&[], |tasks| &tasks.list)
}

pub fn init(cx: &mut App) {
    let Some(path) = path() else { return };
    let read = cx.background_spawn(async move { tasks::load(&path) });
    cx.spawn(async move |cx| {
        let kept = read.await;
        cx.update(|cx| {
            let tasks = cx.default_global::<Tasks>();
            // One that was made in the meantime.
            let early = std::mem::take(&mut tasks.list);
            tasks.list = kept;
            tasks.next_id = tasks.list.iter().map(|task| task.id).max().unwrap_or(0);
            tasks.back = Some(Instant::now());
            for task in &mut tasks.list {
                if task.next.is_none() && task.last.is_none() {
                    task.last = Some(Last {
                        at: now(),
                        went: Went::Wrong("Lamhix was closed before it was finished".into()),
                    });
                }
            }
            if !tasks.list.is_empty() {
                log::info!("{} scheduled tasks", tasks.list.len());
            }
            for task in early {
                add(task, None, cx);
            }
            watch(cx);
        });
    })
    .detach();
}

/// Keep them on the disk as they are now, and look when the next one is due.
fn changed(cx: &mut App) {
    let list = list(cx).to_vec();
    let Some(path) = path() else { return };
    let before = cx.default_global::<Tasks>().saving.take();
    let saving = cx.background_spawn(async move {
        if let Some(before) = before {
            before.await;
        }
        if let Err(err) = tasks::save(&path, &list) {
            log::error!("could not keep the scheduled tasks: {err:#}");
        }
    });
    cx.default_global::<Tasks>().saving = Some(saving);
    watch(cx);
}

// ---- the user's ----------------------------------------------------------------------------

/// Have the AI work out when and what somebody typed. The error is for the user.
pub fn work_out(typed: &str, cx: &App) -> Work<Result<Asked, String>> {
    let zone = TimeZone::system();
    let question = tasks::question(typed, now(), &zone);
    // It is a small thing: no need to think as hard as about a question.
    let choice = crate::ai::usual(cx).map(|usual| Choice {
        effort: None,
        ..usual
    });
    let turns = vec![Turn::mine(question)];
    let answer = crate::ai::ask(tasks::instructions(), turns, choice, false, cx);
    cx.spawn(async move |_| {
        let answer = answer.await?;
        let mut text = String::new();
        loop {
            match answer.events.recv().await {
                Ok(Event::Text(more)) => text.push_str(&more),
                Ok(Event::Problem(problem)) => return Err(problem),
                Ok(Event::Done | Event::Cut) | Err(_) => break,
                Ok(_) => {}
            }
        }
        let asked = tasks::read(&text, now(), &zone);
        // The test runners in scripts/test read this line (RUST_LOG=lamhix=debug).
        log::debug!("the AI made this of it: {asked:?}");
        asked
    })
}

/// Add a task, in the place of the one with the id `instead`.
pub fn add(mut task: Task, instead: Option<u64>, cx: &mut App) {
    let tasks = cx.default_global::<Tasks>();
    let place = instead.and_then(|id| tasks.list.iter().position(|task| task.id == id));
    // The test scripts read this line.
    log::info!("scheduled: {}", task.title);
    match place {
        Some(place) => {
            let old = &tasks.list[place];
            (task.id, task.skip_late) = (old.id, old.skip_late);
            tasks.announced.remove(&task.id);
            tasks.list[place] = task;
        }
        None => {
            // Never one that was used before: the answers to a question are kept by it.
            tasks.next_id = now_secs().max(tasks.next_id + 1);
            task.id = tasks.next_id;
            tasks.list.push(task);
        }
    }
    changed(cx);
}

pub fn delete(id: u64, cx: &mut App) {
    let tasks = cx.default_global::<Tasks>();
    let Some(place) = tasks.list.iter().position(|task| task.id == id) else {
        return;
    };
    let task = tasks.list.remove(place);
    tasks.announced.remove(&id);
    changed(cx);
    let title = format!("Deleted the task “{}”", undo::short(&task.title));
    crate::undo::add(title, Kind::Task(Box::new(task)), cx);
}

/// Bring a deleted one back.
pub fn put_back(mut task: Task, cx: &mut App) {
    // Its time may have gone by since.
    if task.next.is_some_and(|next| next <= now()) {
        task.go_on(now(), &TimeZone::system());
    }
    cx.default_global::<Tasks>().list.push(task);
    changed(cx);
}

fn change(id: u64, cx: &mut App, f: impl FnOnce(&mut Task)) {
    let list = &mut cx.default_global::<Tasks>().list;
    if let Some(task) = list.iter_mut().find(|task| task.id == id) {
        f(task);
        changed(cx);
    }
}

pub fn pause(id: u64, paused: bool, cx: &mut App) {
    cx.default_global::<Tasks>().announced.remove(&id);
    change(id, cx, |task| {
        task.paused = paused;
        // What went by in the meantime isn't made up for.
        if !paused && task.next.is_some_and(|next| next <= now()) {
            task.go_on(now(), &TimeZone::system());
        }
    });
}

pub fn skip_late(id: u64, skip: bool, cx: &mut App) {
    change(id, cx, |task| task.skip_late = skip);
}

/// Do it now, besides its times.
pub fn run_now(id: u64, cx: &mut App) {
    if let Some(task) = list(cx).iter().find(|task| task.id == id).cloned() {
        run(task, now(), cx);
    }
}

/// Whether one is at work.
pub fn is_busy(cx: &App) -> bool {
    let tasks = cx.try_global::<Tasks>();
    tasks.is_some_and(|tasks| !tasks.running.is_empty())
}

// ---- the clock -----------------------------------------------------------------------------

/// Wait for the next one. Without any there is nothing to wait for.
fn watch(cx: &mut App) {
    let waiting = list(cx)
        .iter()
        .any(|task| !task.paused && task.next.is_some());
    let old = list(cx).iter().any(|task| task.next.is_none());
    if !waiting && !old {
        cx.default_global::<Tasks>().watching = None;
        return;
    }
    let watching = cx.spawn(async move |cx| {
        loop {
            let wait = cx.update(until_next);
            let before = now();
            cx.background_executor()
                .timer(Duration::from_secs(wait as u64))
                .await;
            // Much later than it should be: the computer was asleep.
            let slept = now() - before > wait + LOOK;
            if cx.update(|cx| look(slept, cx)) {
                // What was done changed them: another watch goes on.
                return;
            }
        }
    });
    cx.default_global::<Tasks>().watching = Some(watching);
}

/// Seconds until the next look.
fn until_next(cx: &mut App) -> i64 {
    let tasks = cx.default_global::<Tasks>();
    let due = tasks.list.iter().filter(|task| !task.paused);
    let due = due.filter_map(|task| tasks.announced.get(&task.id).copied().or(task.next));
    let next = due.min().unwrap_or(i64::MAX).saturating_sub(now());
    next.max(settling(tasks).as_secs() as i64).clamp(1, LOOK)
}

/// How much longer nothing is done.
fn settling(tasks: &Tasks) -> Duration {
    let back = tasks.back.map(|back| back.elapsed());
    back.map_or(Duration::ZERO, |since| SETTLE.saturating_sub(since))
}

/// Do what is due. Whether anything was.
fn look(slept: bool, cx: &mut App) -> bool {
    let (now, zone) = (now(), TimeZone::system());
    let tasks = cx.default_global::<Tasks>();
    if slept {
        tasks.back = Some(Instant::now());
        log::info!("back from sleep: scheduled tasks go on in {SETTLE:?}");
    }
    if !settling(tasks).is_zero() {
        return false;
    }
    let count = tasks.list.len();
    tasks.list.retain(|task| !task.is_old(now));
    let mut any = tasks.list.len() != count;
    let mut due = Vec::new();
    let mut soon = Vec::new();
    for task in &mut tasks.list {
        let Some(next) = task.next.filter(|next| *next <= now && !task.paused) else {
            continue;
        };
        let announced = tasks.announced.get(&task.id).copied();
        // Announced for a time that was slept through counts as late too.
        let late = now - announced.unwrap_or(next) > LATE;
        if late && !task.is_done_late() {
            log::info!("missed: {}", task.title);
            task.last = Some(Last {
                at: next,
                went: Went::Missed,
            });
        } else if task.needs_notice() && announced.is_none() {
            tasks.announced.insert(task.id, now + NOTICE);
            soon.push(task.title.clone());
            continue;
        } else if announced.is_some_and(|at| at > now) {
            continue;
        } else {
            due.push((task.clone(), next));
        }
        tasks.announced.remove(&task.id);
        task.go_on(now, &zone);
        any = true;
    }
    for title in soon {
        log::info!("announced: {title}");
        native::notify(
            format!("{title} in a minute"),
            "To stop it, open Lamhix, type tasks and a space, and pause or delete it.".into(),
        );
    }
    if any {
        changed(cx);
    }
    // The last: it may shut the computer down.
    for (task, at) in due {
        run(task, at, cx);
    }
    any
}

// ---- doing it ------------------------------------------------------------------------------

/// `due` is when it should have been done.
fn run(task: Task, due: i64, cx: &mut App) {
    // The one before isn't finished.
    if cx.default_global::<Tasks>().running.contains(&task.id) {
        log::info!("still at it: {}", task.title);
        return;
    }
    log::info!("scheduled task: {}", task.title);
    let id = task.id;
    let result = match &task.what {
        What::Remind(what) => {
            let body = if now() - due > LATE {
                let time = tasks::day_and_time(due, now(), &TimeZone::system());
                format!("This was for {time}, when the computer was off.")
            } else {
                "You asked to be reminded of this now.".into()
            };
            native::notify(what.clone(), body);
            Ok(())
        }
        What::Open(target) => lamhix_core::open_target(target),
        What::Ask(question) => {
            cx.default_global::<Tasks>().running.insert(id);
            let title = task.title.clone();
            chat::ask_for_task(id, question.clone(), cx, move |answer, cx| {
                cx.default_global::<Tasks>().running.remove(&id);
                match answer {
                    Ok(answer) => {
                        native::notify(title, start_of(&answer));
                        finished(id, Went::Well, cx);
                    }
                    Err(problem) => wrong(id, &title, problem, cx),
                }
            });
            return;
        }
        What::Item(item) => match do_item(&task, item, None, cx) {
            Some(result) => result,
            None => return,
        },
        What::Script { id: item, argument } => {
            match do_item(&task, item, Some(argument.clone()), cx) {
                Some(result) => result,
                None => return,
            }
        }
    };
    match result {
        Ok(()) => finished(id, Went::Well, cx),
        Err(err) => wrong(id, &task.title, format!("{err:#}"), cx),
    }
}

/// `None` for one that goes on by itself.
fn do_item(
    task: &Task,
    item: &str,
    argument: Option<String>,
    cx: &mut App,
) -> Option<anyhow::Result<()>> {
    let gone = || anyhow::anyhow!("It is gone. Change or delete the task.");
    let Some(item) = crate::launcher::find_item(item, cx) else {
        return Some(Err(gone()));
    };
    Some(match item.action {
        Action::Launch(app) => lamhix_core::launch(&app),
        Action::OpenWorkspace(name) => crate::workspace::open(&name, cx),
        Action::Run(Command::ClearClipboard) => {
            crate::clipboard_watch::clear(cx);
            Ok(())
        }
        Action::Run(command) => commands::run_system(command),
        // One that takes an argument waits for it in the launcher.
        Action::Script(_) | Action::SetQuery(_) => {
            let scripts = crate::script_runner::list(cx).iter();
            let mut found = scripts.filter(|script| script.id() == item.id);
            let Some(Action::Script(run)) = found.next().map(|script| script.run(argument)) else {
                return Some(Err(gone()));
            };
            let (id, title) = (task.id, task.title.clone());
            cx.default_global::<Tasks>().running.insert(id);
            let work = crate::script_runner::run(&run, cx);
            cx.spawn(async move |cx| {
                let done = work.await;
                cx.update(|cx| {
                    cx.default_global::<Tasks>().running.remove(&id);
                    if !done.ok {
                        return wrong(id, &title, done.error(), cx);
                    }
                    // Nobody is there to paste it for or to show it to.
                    let said = done.stdout.trim();
                    if run.output != Output::Silent && !said.is_empty() {
                        native::notify(title, start_of(said));
                    }
                    finished(id, Went::Well, cx);
                });
            })
            .detach();
            return None;
        }
        _ => Err(gone()),
    })
}

fn finished(id: u64, went: Went, cx: &mut App) {
    // The test scripts read this line.
    log::info!("task {id} finished: {went:?}");
    change(id, cx, |task| task.last = Some(Last { at: now(), went }));
}

fn wrong(id: u64, title: &str, problem: String, cx: &mut App) {
    native::notify(format!("Task went wrong: {title}"), problem.clone());
    finished(id, Went::Wrong(undo::short(&problem)), cx);
}

/// As much as a notification shows, without the marks of the formatting.
fn start_of(text: &str) -> String {
    let plain: String = text
        .chars()
        .filter(|c| !matches!(c, '*' | '`' | '#'))
        .collect();
    let plain = plain.trim();
    if plain.chars().count() <= 220 {
        return plain.into();
    }
    let start: String = plain.chars().take(220).collect();
    format!("{}…", start.trim_end())
}
