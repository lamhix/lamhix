//! Scheduled tasks: something Lamhix does by itself at a time. They are written in one's own
//! words: the AI works out when, and whether it is an app, a script, a command, a question or
//! something to be reminded of, and it is shown before it is kept. Without an AI chosen there
//! is none of it. `tasks ` lists them. The app does them while it runs (see its `tasks.rs`).

use std::path::Path;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};

use crate::commands::{self, Command, Target};
use crate::items::{Action, Glyph, Item};
use crate::lang::fold;
use crate::search::Searcher;

pub const PREFIX: &str = "schedule ";
/// Id of the command that lists them.
pub const LIST: &str = "mode:tasks";
/// Seconds after its time from which a task is late: the computer was asleep or off.
pub const LATE: i64 = 120;
/// Seconds between saying that the computer will shut down and doing it.
pub const NOTICE: i64 = 60;
/// Seconds for which one that is over stays in the list.
const KEPT: i64 = 24 * 60 * 60;
/// The time of day where only the day was said.
const MORNING: Time = Time::constant(9, 0, 0, 0);

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    /// Seconds since the Unix epoch.
    Once(i64),
    /// On these days of the week (Monday is the first), at this time.
    Days { days: [bool; 7], at: Time },
    /// Every month on this day, or on its last one where it is shorter.
    Month { day: i8, at: Time },
    /// Every so many seconds, counted from `from`.
    Every { seconds: i64, from: i64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// The result with this id: an app, a script, a command, a workspace…
    Item(String),
    /// A script with what was typed after its name.
    Script {
        id: String,
        argument: String,
    },
    /// An address or a file.
    Open(String),
    /// A question for the AI.
    Ask(String),
    Remind(String),
}

/// How it went the last time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Last {
    /// Seconds since the Unix epoch.
    pub at: i64,
    pub went: Went,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Went {
    Well,
    /// Why it didn't.
    Wrong(String),
    /// The computer was asleep or off, and it wasn't done afterwards.
    Missed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Task {
    pub id: u64,
    pub title: String,
    pub when: When,
    pub what: What,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// Not done afterwards when its time went by with the computer off.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_late: bool,
    /// When it is due; `None` once there is no next time.
    pub next: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last: Option<Last>,
}

// ---- times ---------------------------------------------------------------------------------

impl When {
    /// The first time after `after`.
    pub fn next(&self, after: i64, zone: &TimeZone) -> Option<i64> {
        match self {
            Self::Once(at) => (*at > after).then_some(*at),
            Self::Every { seconds, from } => {
                let passed = (after - from).max(0) / seconds;
                Some(from + (passed + 1) * seconds)
            }
            Self::Days { days, at } => {
                let today = local(after, zone)?.date();
                (0..=7).find_map(|ahead| {
                    let date = today.checked_add(ahead.days()).ok()?;
                    if !days[date.weekday().to_monday_zero_offset() as usize] {
                        return None;
                    }
                    at_on(date, *at, zone).filter(|time| *time > after)
                })
            }
            Self::Month { day, at } => {
                let this = local(after, zone)?.date().first_of_month();
                (0..=2).find_map(|ahead| {
                    let month = this.checked_add(ahead.months()).ok()?;
                    let day = (*day).clamp(1, month.days_in_month());
                    let date = Date::new(month.year(), month.month(), day).ok()?;
                    at_on(date, *at, zone).filter(|time| *time > after)
                })
            }
        }
    }

    /// "every weekday at 09:00", as it can be typed.
    pub fn words(&self, now: i64, zone: &TimeZone) -> String {
        match self {
            Self::Once(at) => day_and_time(*at, now, zone),
            Self::Every { .. } => self.how_often(),
            Self::Days { at, .. } | Self::Month { at, .. } => {
                format!("{} at {}", self.how_often(), clock(*at))
            }
        }
    }

    /// "every weekday", without the time of day.
    fn how_often(&self) -> String {
        match self {
            Self::Once(_) => "once".into(),
            Self::Every { seconds, .. } => {
                let (count, unit) = match seconds {
                    s if s % 3600 == 0 => (s / 3600, "hour"),
                    s => (s / 60, "minute"),
                };
                match count {
                    1 => format!("every {unit}"),
                    _ => format!("every {count} {unit}s"),
                }
            }
            Self::Days { days, .. } => format!("every {}", days_text(days)),
            Self::Month { day, .. } => format!("every month on the {}", nth(*day)),
        }
    }
}

fn local(seconds: i64, zone: &TimeZone) -> Option<Zoned> {
    let time = Timestamp::from_second(seconds).ok()?;
    Some(time.to_zoned(zone.clone()))
}

/// Seconds since the Unix epoch. An hour that is skipped in spring comes an hour later.
fn at_on(date: Date, at: Time, zone: &TimeZone) -> Option<i64> {
    let time = date.to_datetime(at).to_zoned(zone.clone()).ok()?;
    Some(time.timestamp().as_second())
}

/// The last day of any month, see [`When::Month`].
const LAST_DAY: i8 = 31;

/// "1st", "22nd", "last day".
fn nth(day: i8) -> String {
    let ending = match day {
        LAST_DAY => return "last day".into(),
        1 | 21 => "st",
        2 | 22 => "nd",
        3 | 23 => "rd",
        _ => "th",
    };
    format!("{day}{ending}")
}

fn clock(at: Time) -> String {
    format!("{:02}:{:02}", at.hour(), at.minute())
}

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const WEEKDAYS: [bool; 7] = [true, true, true, true, true, false, false];

fn days_text(days: &[bool; 7]) -> String {
    if *days == [true; 7] {
        return "day".into();
    }
    if *days == WEEKDAYS {
        return "weekday".into();
    }
    let named = DAYS.iter().zip(days).filter(|(_, on)| **on);
    let named: Vec<&str> = named.map(|(name, _)| *name).collect();
    named.join(" and ")
}

/// "today at 18:30", "Friday at 09:00", "3 January at 09:00".
pub fn day_and_time(at: i64, now: i64, zone: &TimeZone) -> String {
    let (Some(at), Some(now)) = (local(at, zone), local(now, zone)) else {
        return String::new();
    };
    let days = (at.date() - now.date()).get_days();
    let day = match days {
        -1 => "yesterday".into(),
        0 => "today".into(),
        1 => "tomorrow".into(),
        2..=6 => DAYS[at.date().weekday().to_monday_zero_offset() as usize].into(),
        // The same day comes sooner without the year.
        365.. => at.strftime("%-d %B %Y").to_string(),
        _ => at.strftime("%-d %B").to_string(),
    };
    format!("{day} at {}", clock(at.time()))
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    let first = chars.next().map(|c| c.to_uppercase().to_string());
    first.unwrap_or_default() + chars.as_str()
}

// ---- what the AI makes of it ---------------------------------------------------------------

/// What is typed, as the AI understood it.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub when: When,
    pub to: To,
    pub what: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// An app, a script, a command, an address…
    Open,
    Ask,
    Remind,
}

/// How far the AI is with what is typed.
#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Waiting,
    Understood(Asked),
    /// Why there is nothing to schedule, for the user.
    Problem(String),
}

/// What the AI is told before what was typed.
pub fn instructions() -> String {
    let commands = commands::all().filter_map(|spec| match spec.target {
        Target::Run(command) if is_unattended(command) => Some(spec.title),
        _ => None,
    });
    let commands: Vec<&str> = commands.collect();
    format!(
        r#"You turn what somebody typed into one scheduled task of a launcher app. They write in any language, in any order and with typing mistakes: work out what they mean. Answer with one JSON object and nothing else.

"do" is one of:
- "open": an app, a website, a file or folder, a script, or a command of the computer
- "ask": a question or a piece of work for an AI, which answers it at that time
- "remind": something the person does themselves, and whatever is neither of the others

"what":
- to open: only its name, as they wrote it, with what a script is given after it. A command of the computer has one of these names: {}
- to ask: the whole question, without the time
- to remind: what to be reminded of, short, without the time, in their language

"repeat" is one of:
- "once", with "date" (YYYY-MM-DD) and "time" (HH:MM), or with only "minutes" for so long from now
- "days", with "days", a list of "mon", "tue", "wed", "thu", "fri", "sat" and "sun", and "time"
- "month", with "day" (1 to 31, where 31 is the last day of any month) and "time"
- "minutes", for "every so many minutes or hours", all day long: with "minutes" from one time to the next

Times have 24 hours. Without a time it is 09:00, in the evening 18:00 and at night 21:00. Weekdays are Monday to Friday unless they say which. A time that is over for today is meant for the next day.

Never make up a time or a thing to do. Where one is missing, or it can't be said like this, answer {{"unclear": "..."}} with one short sentence, in their language, that says what is missing.

Examples:
evry weekday at 9 open mail
{{"do": "open", "what": "mail", "repeat": "days", "days": ["mon", "tue", "wed", "thu", "fri"], "time": "09:00"}}
remind me on the first of the month to pay the rent
{{"do": "remind", "what": "Pay the rent", "repeat": "month", "day": 1, "time": "09:00"}}
in half an hour shut down
{{"do": "open", "what": "Shut Down", "repeat": "once", "minutes": 30}}
remind me to stretch every 2 hours
{{"do": "remind", "what": "Stretch", "repeat": "minutes", "minutes": 120}}"#,
        commands.join(", ")
    )
}

/// What the AI is asked.
pub fn question(typed: &str, now: i64, zone: &TimeZone) -> String {
    let now = local(now, zone).map(|now| now.strftime("%A %Y-%m-%d %H:%M").to_string());
    format!(
        "It is {} now. They typed:\n{typed}",
        now.unwrap_or_default()
    )
}

/// The answer as it is written.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Answer {
    unclear: Option<String>,
    r#do: Option<To>,
    what: String,
    repeat: String,
    date: Option<Date>,
    time: Option<Time>,
    days: Vec<String>,
    day: Option<i8>,
    minutes: Option<f64>,
}

/// Read what the AI answered. It is only taken where it makes sense; if not, the error says
/// why, for the user.
pub fn read(answer: &str, now: i64, zone: &TimeZone) -> Result<Asked, String> {
    let not_understood = || "The AI didn't make a time of it. Say it another way.".to_string();
    // Some put it in a code block or say something before it.
    let json = answer.find('{').zip(answer.rfind('}'));
    let json = json.and_then(|(from, to)| answer.get(from..=to));
    let answer: Answer = json
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(not_understood)?;
    if let Some(unclear) = answer.unclear.filter(|text| !text.trim().is_empty()) {
        return Err(unclear.trim().into());
    }
    let what = answer.what.trim().to_string();
    let to = answer.r#do.filter(|_| !what.is_empty());
    let to = to.ok_or_else(not_understood)?;
    let at = answer.time.unwrap_or(MORNING);
    // A year at the most.
    let minutes = answer.minutes.filter(|m| *m > 0. && *m <= 366. * 24. * 60.);
    let when = match answer.repeat.as_str() {
        "once" => {
            let time = match (answer.date, minutes) {
                (Some(date), _) => at_on(date, at, zone),
                (None, Some(minutes)) => Some(now + (minutes * 60.).round() as i64),
                (None, None) => None,
            };
            let time = time.ok_or_else(not_understood)?;
            if time <= now && answer.date.is_some() {
                let time = capital(&day_and_time(time, now, zone));
                return Err(format!("{time} is over already."));
            }
            When::Once(time)
        }
        "days" => {
            let mut days = [false; 7];
            for name in &answer.days {
                let day = DAYS.iter().position(|day| {
                    let start = day.get(..3).unwrap_or(day);
                    let named = name.trim().get(..3);
                    named.is_some_and(|name| name.eq_ignore_ascii_case(start))
                });
                days[day.ok_or_else(not_understood)?] = true;
            }
            if days == [false; 7] {
                return Err(not_understood());
            }
            When::Days { days, at }
        }
        "month" => {
            let day = answer.day.filter(|day| (1..=LAST_DAY).contains(day));
            let day = day.ok_or_else(not_understood)?;
            When::Month { day, at }
        }
        "minutes" => {
            let minutes = minutes.ok_or_else(not_understood)?;
            // The first at a whole minute.
            When::Every {
                seconds: (minutes.max(1.) as i64) * 60,
                from: now / 60 * 60,
            }
        }
        _ => return Err(not_understood()),
    };
    Ok(Asked { when, to, what })
}

// ---- rows ----------------------------------------------------------------------------------

/// Whether a command can be done with nobody there.
pub fn is_unattended(command: Command) -> bool {
    command.is_system() || command == Command::ClearClipboard
}

/// What it takes to do `item` later, for one that can be done by itself.
fn later(item: &Item) -> Option<What> {
    Some(match &item.action {
        Action::Launch(_) | Action::OpenWorkspace(_) => What::Item(item.id.clone()),
        Action::Run(command) if is_unattended(*command) => What::Item(item.id.clone()),
        Action::Script(run) => match &run.argument {
            Some(argument) => What::Script {
                id: item.id.clone(),
                argument: argument.clone(),
            },
            None => What::Item(item.id.clone()),
        },
        // Not a search on the web for want of anything else.
        Action::Open(target) if !item.id.starts_with("web:") || item.id == "web:address" => {
            What::Open(target.clone())
        }
        _ => return None,
    })
}

/// Whether `item` can be scheduled from its actions.
pub fn allowed(item: &Item) -> bool {
    later(item).is_some()
}

/// What is typed after "schedule ", with nothing around it.
pub fn asked(query: &str) -> Option<&str> {
    Some(query.trim_start().strip_prefix(PREFIX)?.trim())
}

/// The row that has the AI make a task of what is typed.
fn plan_item(typed: &str) -> Item {
    Item::new(
        "task:plan",
        format!("Schedule: {typed}"),
        Action::Plan(typed.into()),
    )
    .kind("Schedule")
    .glyph(Glyph::Text("◷".into()))
    .subtitle("The AI works out when and what. You see it before it is kept")
}

/// Rows for how far the AI is with `typed`. `find` gives the results for the name of what to
/// open.
pub fn planned(
    plan: &Plan,
    typed: &str,
    now: u64,
    find: impl FnOnce(&str) -> Vec<Item>,
) -> Vec<Item> {
    let zone = TimeZone::system();
    let now = now as i64;
    let asked = match plan {
        Plan::Understood(asked) => asked,
        Plan::Waiting => {
            let mut row = plan_item(typed);
            row.title = "Working out when and what…".into();
            return vec![row.subtitle(typed)];
        }
        Plan::Problem(problem) => {
            let mut row = plan_item(typed);
            row.title = problem.clone();
            return vec![row.subtitle("Go on typing, or press Enter to try again")];
        }
    };
    let when = asked.when.words(now, &zone);
    let time = |item: Item| {
        let first = asked.when.next(now, &zone);
        let first = first.map(|at| day_and_time(at, now, &zone));
        item.kind("Schedule").subtitle(match (&asked.when, first) {
            (When::Once(_), _) | (_, None) => capital(&when),
            (_, Some(first)) => format!("{} · first {first}", capital(&when)),
        })
    };
    let new = |title: &str, what: What| {
        let task = Task {
            id: 0,
            title: title.to_string(),
            next: asked.when.next(now, &zone),
            when: asked.when.clone(),
            what,
            paused: false,
            skip_late: false,
            last: None,
        };
        Item::new("task:new", title, Action::Schedule(Box::new(task)))
    };
    let what = asked.what.as_str();
    let remind = || {
        let remind = new(what, What::Remind(what.into()));
        let mut remind = time(remind.glyph(Glyph::Text("◔".into())));
        remind.title = format!("Remind me: {what}");
        remind
    };
    match asked.to {
        To::Remind => vec![remind()],
        To::Ask => {
            let ask = new(what, What::Ask(what.into()));
            let mut ask = time(ask.glyph(Glyph::Text("✦".into())));
            ask.title = format!("Ask the AI: {what}");
            vec![ask]
        }
        To::Open => {
            let mut found: Vec<(bool, Item)> = find(what)
                .into_iter()
                .filter_map(|item| {
                    let plan = later(&item)?;
                    let row = time(new(&item.title, plan).glyph(item.glyph.clone()));
                    Some((is_meant(&item, what), row))
                })
                .take(6)
                .collect();
            found.sort_by_key(|(meant, _)| !meant);
            // Nothing here has that name: at least be reminded of it.
            let at = found.iter().take_while(|(meant, _)| *meant).count();
            let mut rows: Vec<Item> = found.into_iter().map(|(_, item)| item).collect();
            rows.insert(at, remind());
            rows
        }
    }
}

/// Whether every word that was typed begins one of the title, or the name of a command in
/// another language: "call Sam" isn't Calculator.
pub(crate) fn is_meant(item: &Item, what: &str) -> bool {
    if matches!(item.action, Action::Run(_)) && !what.is_ascii() {
        return true;
    }
    if matches!(item.action, Action::Script(ref run) if run.argument.is_some()) {
        return true;
    }
    let title = fold(&item.title);
    fold(what)
        .split_whitespace()
        .all(|typed| title.split_whitespace().any(|word| word.starts_with(typed)))
}

/// A new task of what is typed after "schedule", and the tasks there are. Without an AI there
/// are none to make, but those that are there can still be seen and deleted.
pub fn search(
    searcher: &mut Searcher,
    query: &str,
    tasks: &[Task],
    has_ai: bool,
    now: u64,
) -> Option<Vec<Item>> {
    let rest = asked(query)?;
    if tasks.is_empty() && !has_ai {
        return None;
    }
    let zone = TimeZone::system();
    if tasks.is_empty() && rest.is_empty() {
        let examples = [
            (
                "every weekday at 9 open ",
                "Then an app, a script or a command. In your own words, in any language",
            ),
            ("every morning ask the AI ", "Then a question"),
            ("tomorrow at 5 pm remind me to ", "Then what to remember"),
        ];
        let example = |(typed, then): (&str, &str)| {
            Item::new(
                format!("task:{typed}"),
                capital(typed.trim()),
                Action::SetQuery(format!("{PREFIX}{typed}")),
            )
            .kind("Example")
            .glyph(Glyph::Text("◷".into()))
            .subtitle(then)
        };
        return Some(examples.into_iter().map(example).collect());
    }
    let mut sorted: Vec<&Task> = tasks.iter().collect();
    sorted.sort_by_key(|task| (task.paused, task.next.is_none(), task.next));
    let rows = sorted.into_iter().map(|task| task.item(now as i64, &zone));
    let mut rows: Vec<Item> = rows.collect();
    if !rest.is_empty() {
        let none = crate::frecency::Frecency::default();
        rows.retain(|item| {
            let title = [item.title.as_str()];
            searcher.score(rest, title, &item.id, &none, now).is_some()
        });
        if has_ai {
            rows.insert(0, plan_item(rest));
        }
    }
    Some(rows)
}

impl Task {
    fn command(&self) -> Option<&'static commands::Spec> {
        let What::Item(id) = &self.what else {
            return None;
        };
        commands::all().find(|spec| spec.id == id)
    }

    /// It is said a minute before, so that it can be stopped: shutting down, for one.
    pub fn needs_notice(&self) -> bool {
        self.command().is_some_and(|spec| spec.confirm)
    }

    /// Whether it is done when its time went by with the computer off. Locking or shutting
    /// it down was meant for that time.
    pub fn is_done_late(&self) -> bool {
        !self.skip_late && self.command().is_none()
    }

    /// Go on to the next time.
    pub fn go_on(&mut self, now: i64, zone: &TimeZone) {
        self.next = self.when.next(now, zone);
    }

    /// Over for more than a day.
    pub fn is_old(&self, now: i64) -> bool {
        self.next.is_none() && self.last.as_ref().is_some_and(|last| now - last.at > KEPT)
    }

    /// What to type to have it again.
    pub fn query(&self, now: i64) -> String {
        let mut when = self.when.words(now, &TimeZone::system());
        // One that is over.
        if when.starts_with("yesterday") || self.next.is_none() {
            when = format!("tomorrow{}", &when[when.find(" at ").unwrap_or(0)..]);
        }
        match &self.what {
            What::Ask(question) => format!("{PREFIX}{when} ask {question}"),
            What::Remind(what) => format!("{PREFIX}{when} remind me to {what}"),
            _ => format!("{PREFIX}{when} open {}", self.title),
        }
    }

    pub fn item(&self, now: i64, zone: &TimeZone) -> Item {
        let mut parts = Vec::new();
        match (&self.when, self.next) {
            (When::Once(at), _) => parts.push(capital(&day_and_time(*at, now, zone))),
            // The next time first, as they are sorted by it.
            (when, Some(next)) if !self.paused => {
                parts.push(capital(&day_and_time(next, now, zone)));
                parts.push(when.how_often());
            }
            (when, _) => parts.push(capital(&when.words(now, zone))),
        }
        if let Some(last) = &self.last {
            let at = day_and_time(last.at, now, zone);
            parts.push(match &last.went {
                Went::Well if self.next.is_none() => "done".into(),
                Went::Well => format!("done {at}"),
                Went::Wrong(why) => format!("went wrong {at}: {why}"),
                Went::Missed => format!("missed {at}: the computer was off"),
            });
        }
        let glyph = match (&self.what, self.command()) {
            (What::Ask(_), _) => Glyph::Text("✦".into()),
            (What::Remind(_), _) => Glyph::Text("◔".into()),
            (_, Some(spec)) => Glyph::Text(spec.glyph.into()),
            (What::Item(id), None) if !id.contains(':') => Glyph::App(id.clone()),
            _ => Glyph::Text("◷".into()),
        };
        let item = Item::new(
            format!("task:{}", self.id),
            self.title.clone(),
            Action::Task(self.id, TaskDo::Run),
        )
        .kind(match self.when {
            _ if self.paused => "Paused",
            When::Once(_) => "Once",
            _ => "Repeats",
        })
        .glyph(glyph)
        .subtitle(parts.join(" · "));
        if self.needs_notice() {
            item.confirmed()
        } else {
            item
        }
    }

    /// What can be done with it besides Enter.
    pub fn actions(&self, now: i64) -> Vec<(String, Action)> {
        let action = |what| Action::Task(self.id, what);
        let mut actions = Vec::new();
        if matches!(self.what, What::Ask(_)) && self.last.is_some() {
            actions.push(("Read the answers".into(), action(TaskDo::Read)));
        }
        if self.next.is_some() {
            let pause = if self.paused { "Go on" } else { "Pause" };
            actions.push((pause.into(), action(TaskDo::Pause(!self.paused))));
        }
        if !matches!(self.when, When::Once(_)) && self.command().is_none() {
            let late = if self.skip_late {
                "Do it later if the computer was off"
            } else {
                "Skip it if the computer was off"
            };
            actions.push((late.into(), action(TaskDo::SkipLate(!self.skip_late))));
        }
        let change = TaskDo::Change(self.query(now));
        actions.push(("Change…".into(), action(change)));
        actions.push(("Delete".into(), action(TaskDo::Delete)));
        actions
    }
}

/// What can be done with a task.
#[derive(Debug, Clone, PartialEq)]
pub enum TaskDo {
    /// Now, besides its times.
    Run,
    /// Open the conversation its answers are in.
    Read,
    Pause(bool),
    SkipLate(bool),
    /// Type this again; what comes of it takes its place.
    Change(String),
    Delete,
}

// ---- on the disk ---------------------------------------------------------------------------

pub fn load(path: &Path) -> Vec<Task> {
    let Ok(json) = std::fs::read(path) else {
        return Vec::new();
    };
    serde_json::from_slice(&json).unwrap_or_else(|err| {
        log::warn!("{} is damaged: {err}", path.display());
        let _ = std::fs::rename(path, path.with_extension("damaged.json"));
        Vec::new()
    })
}

/// Without any, the file goes.
pub fn save(path: &Path, tasks: &[Task]) -> anyhow::Result<()> {
    if tasks.is_empty() {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        crate::make_private(folder)?;
    }
    let json = serde_json::to_vec_pretty(tasks)?;
    Ok(crate::replace_file(path, &json)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::tests::app;
    use crate::results::{Sources, build};

    /// Monday the 4th of January 2027, 12:00 in Amman.
    fn noon() -> (i64, TimeZone) {
        let zone = TimeZone::get("Asia/Amman").unwrap();
        let time = jiff::civil::date(2027, 1, 4).at(12, 0, 0, 0);
        assert_eq!(time.date().weekday(), jiff::civil::Weekday::Monday);
        let time = time.to_zoned(zone.clone()).unwrap();
        (time.timestamp().as_second(), zone)
    }

    #[test]
    fn the_answer_is_read() {
        let (now, zone) = noon();
        let week = r#""days": ["mon", "Tuesday", "wed", "thu", "fri"]"#;
        for (rest, words, first) in [
            (
                r#""repeat": "once", "date": "2027-01-05", "time": "17:00""#,
                "tomorrow at 17:00",
                "tomorrow at 17:00",
            ),
            (
                r#""repeat": "once", "minutes": 90"#,
                "today at 13:30",
                "today at 13:30",
            ),
            (
                &format!(r#""repeat": "days", {week}, "time": "09:00""#),
                "every weekday at 09:00",
                "tomorrow at 09:00",
            ),
            (
                r#""repeat": "days", "days": ["sat", "sun"], "time": "10:00""#,
                "every Saturday and Sunday at 10:00",
                "Saturday at 10:00",
            ),
            (
                r#""repeat": "month", "day": 5"#,
                "every month on the 5th at 09:00",
                "tomorrow at 09:00",
            ),
            (
                r#""repeat": "month", "day": 31, "time": "18:30""#,
                "every month on the last day at 18:30",
                "31 January at 18:30",
            ),
            (
                r#""repeat": "minutes", "minutes": 120, "date": null"#,
                "every 2 hours",
                "today at 14:00",
            ),
        ] {
            let answer =
                format!("```json\n{{\"do\": \"open\", \"what\": \" mail \", {rest}}}\n```");
            let asked = read(&answer, now, &zone).unwrap_or_else(|why| panic!("{rest}: {why}"));
            assert_eq!((asked.to, asked.what.as_str()), (To::Open, "mail"));
            assert_eq!(asked.when.words(now, &zone), words, "{rest}");
            let next = asked.when.next(now, &zone).unwrap();
            assert_eq!(day_and_time(next, now, &zone), first, "{rest}");
        }
    }

    #[test]
    fn what_makes_no_sense_is_not_scheduled() {
        let (now, zone) = noon();
        for answer in [
            "",
            "Sure, I will remind you.",
            "{}",
            "}{",
            r#"{"do": "open", "what": "mail"}"#,
            r#"{"do": "open", "what": "", "repeat": "once", "minutes": 5}"#,
            r#"{"do": "dance", "what": "mail", "repeat": "once", "minutes": 5}"#,
            r#"{"do": "open", "what": "mail", "repeat": "once"}"#,
            r#"{"do": "open", "what": "mail", "repeat": "once", "minutes": -5}"#,
            r#"{"do": "open", "what": "mail", "repeat": "once", "date": "2027-02-30"}"#,
            r#"{"do": "open", "what": "mail", "repeat": "days", "days": []}"#,
            r#"{"do": "open", "what": "mail", "repeat": "days", "days": ["كل"]}"#,
            r#"{"do": "open", "what": "mail", "repeat": "month", "day": 32}"#,
            r#"{"do": "open", "what": "mail", "repeat": "minutes", "minutes": 0}"#,
            r#"{"do": "open", "what": "mail", "repeat": "yearly", "time": "25:00"}"#,
        ] {
            assert!(read(answer, now, &zone).is_err(), "{answer}");
        }
        let over = r#"{"do": "remind", "what": "tea", "repeat": "once", "date": "2027-01-04", "time": "09:00"}"#;
        let over = read(over, now, &zone);
        assert_eq!(over, Err("Today at 09:00 is over already.".into()));
        let unclear = read(r#"{"unclear": "When?"}"#, now, &zone);
        assert_eq!(unclear, Err("When?".into()));
    }

    #[test]
    fn the_ai_is_told_the_time_and_the_commands() {
        let (now, zone) = noon();
        let question = question("evry day mail", now, &zone);
        assert!(question.contains("Monday 2027-01-04 12:00"), "{question}");
        assert!(question.ends_with("\nevry day mail"));
        assert!(instructions().contains("Lock Screen, "));
        assert!(!instructions().contains("Undo Last Change"));
        // What it is shown as an example can be read.
        let instructions = instructions();
        let examples = instructions.split("Examples:").nth(1).unwrap().lines();
        let examples: Vec<&str> = examples.filter(|line| line.starts_with('{')).collect();
        assert_eq!(examples.len(), 4);
        for example in examples {
            assert!(read(example, now, &zone).is_ok(), "{example}");
        }
    }

    #[test]
    fn they_come_again() {
        let (now, zone) = noon();
        let day = 24 * 60 * 60;
        let every_day = |hour, minute| When::Days {
            days: [true; 7],
            at: Time::constant(hour, minute, 0, 0),
        };
        let daily = every_day(9, 0);
        let next = daily.next(now, &zone).unwrap();
        assert_eq!(daily.next(next, &zone), Some(next + day));
        // Asleep for days: once, not once for each.
        assert_eq!(daily.next(next + 5 * day + 60, &zone), Some(next + 6 * day));
        let hourly = When::Every {
            seconds: 7200,
            from: now,
        };
        assert_eq!(hourly.next(now, &zone), Some(now + 7200));
        assert_eq!(
            hourly.next(now + 7200 * 9 + 1, &zone),
            Some(now + 7200 * 10)
        );
        // A month without a 31st has its last day.
        let last = When::Month {
            day: 31,
            at: MORNING,
        };
        let january = last.next(now, &zone).unwrap();
        assert_eq!(day_and_time(january, now, &zone), "31 January at 09:00");
        let february = last.next(january, &zone).unwrap();
        assert_eq!(day_and_time(february, now, &zone), "28 February at 09:00");
        let march = last.next(february, &zone).unwrap();
        assert_eq!(day_and_time(march, now, &zone), "31 March at 09:00");
        // At 2:30 on the night the clocks go forward there is no 2:30.
        let zone = TimeZone::get("Europe/Berlin").unwrap();
        let before = jiff::civil::date(2027, 3, 27).at(12, 0, 0, 0);
        let before = before.to_zoned(zone.clone()).unwrap();
        let next = every_day(2, 30).next(before.timestamp().as_second(), &zone);
        assert_eq!(clock(local(next.unwrap(), &zone).unwrap().time()), "03:30");
    }

    const NOW: u64 = 1_800_000_000;

    fn rows(query: &str, plan: Option<Plan>, ai: bool) -> Vec<Item> {
        let frecency = crate::frecency::Frecency::default();
        let apps = [app("Calculator"), app("Mail")];
        let mut sources = Sources::new(&apps, &frecency, NOW);
        sources.ai = ai.then_some(crate::ai::Provider::Ollama);
        let plan = plan.map(|plan| (query.to_string(), plan));
        sources.plan = plan.as_ref();
        build(&mut Searcher::default(), query, &sources)
    }

    /// The rows once the AI answered this.
    fn after(answer: &str) -> Vec<Item> {
        let asked = read(answer, NOW as i64, &TimeZone::system()).unwrap();
        rows("schedule something", Some(Plan::Understood(asked)), true)
    }

    fn soon(to: &str, what: &str) -> Vec<Item> {
        after(&format!(
            r#"{{"do": "{to}", "what": "{what}", "repeat": "once", "minutes": 5}}"#
        ))
    }

    #[test]
    fn only_with_an_ai() {
        let is_ours = |item: &Item| item.id.starts_with("task:") || item.id == LIST;
        for typed in ["schedule open mail at 3", "schedule افتح البريد كل يوم"] {
            let found = rows(typed, None, true);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].action, Action::Plan(typed[PREFIX.len()..].into()));
        }
        for typed in ["schedule open mail at 3", "schedule ", "schedule"] {
            assert!(!rows(typed, None, false).iter().any(is_ours), "{typed}");
        }
        assert_eq!(rows("schedule", None, true)[0].id, LIST);
        // Never guessed from what is typed elsewhere.
        for typed in ["every weekday at 9:00 mail", "remind me at 5 to call Sam"] {
            assert!(!rows(typed, None, true).iter().any(is_ours), "{typed}");
        }
    }

    #[test]
    fn what_to_do_is_found() {
        let first = |to: &str, what: &str| soon(to, what)[0].title.clone();
        assert_eq!(first("open", "mail"), "Mail");
        assert_eq!(first("open", "Shut Down"), "Shut Down");
        assert_eq!(first("open", "قفل"), "Lock Screen");
        assert_eq!(
            first("open", "the green folder"),
            "Remind me: the green folder"
        );
        assert_eq!(first("remind", "call Sam"), "Remind me: call Sam");
        assert_eq!(first("ask", "a fact"), "Ask the AI: a fact");
        assert_eq!(soon("remind", "mail").len(), 1);
        // Commands that need someone there aren't offered.
        let undo = soon("open", "undo last change");
        assert!(undo.iter().all(|item| item.title != "Undo Last Change"));
    }

    #[test]
    fn it_says_how_far_it_is() {
        let waiting = rows("schedule every day mail", Some(Plan::Waiting), true);
        assert_eq!(waiting.len(), 1);
        assert_eq!(waiting[0].title, "Working out when and what…");
        let problem = Plan::Problem("When?".into());
        let problem = rows("schedule every day mail", Some(problem), true);
        assert_eq!(problem[0].title, "When?");
        assert_eq!(problem[0].action, Action::Plan("every day mail".into()));
    }

    fn task(answer: &str) -> Task {
        match after(answer).remove(0).action {
            Action::Schedule(task) => *task,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn some_are_not_done_late() {
        let task = |to: &str, what: &str| match soon(to, what).remove(0).action {
            Action::Schedule(task) => *task,
            other => panic!("{other:?}"),
        };
        let off = task("open", "Shut Down");
        assert!(off.needs_notice() && !off.is_done_late());
        let lock = task("open", "Lock Screen");
        assert!(!lock.needs_notice() && !lock.is_done_late());
        assert!(task("open", "mail").is_done_late());
        assert!(task("remind", "call Sam").is_done_late());
    }

    #[test]
    fn can_be_typed_again() {
        let weekdays = r#""repeat": "days", "days": ["mon", "tue", "wed", "thu", "fri"]"#;
        for (rest, query) in [
            (
                format!(r#""do": "open", "what": "mail", {weekdays}"#),
                "schedule every weekday at 09:00 open Mail",
            ),
            (
                format!(r#""do": "ask", "what": "a fact", {weekdays}"#),
                "schedule every weekday at 09:00 ask a fact",
            ),
            (
                format!(r#""do": "remind", "what": "call Sam", {weekdays}"#),
                "schedule every weekday at 09:00 remind me to call Sam",
            ),
        ] {
            let task = task(&format!("{{{rest}}}"));
            assert_eq!(task.query(NOW as i64), query);
        }
    }

    #[test]
    fn listed_and_kept() {
        let mut searcher = Searcher::default();
        assert_eq!(search(&mut searcher, PREFIX, &[], false, 0), None);
        let examples = search(&mut searcher, PREFIX, &[], true, 0).unwrap();
        assert_eq!(examples.len(), 3);
        for example in &examples {
            let Action::SetQuery(query) = &example.action else {
                panic!()
            };
            assert!(asked(query).is_some(), "{query}");
        }
        let mut mail = task(
            r#"{"do": "open", "what": "mail", "repeat": "days", "days": ["mon"], "time": "09:00"}"#,
        );
        mail.id = 3;
        mail.next = Some(1_800_005_000);
        let mut lock =
            task(r#"{"do": "open", "what": "Lock Screen", "repeat": "minutes", "minutes": 60}"#);
        lock.id = 4;
        lock.next = Some(1_800_003_600);
        lock.last = Some(Last {
            at: 1_800_000_000 - 60,
            went: Went::Wrong("no screen".into()),
        });
        let tasks = [mail, lock];
        let listed = search(&mut searcher, PREFIX, &tasks, true, 1_800_000_000).unwrap();
        assert_eq!(listed[0].title, "Lock Screen");
        let subtitle = listed[0].subtitle.as_deref().unwrap();
        assert!(subtitle.contains(" · every hour · "), "{subtitle}");
        assert_eq!(listed[0].kind, "Repeats");
        assert!(subtitle.ends_with(": no screen"), "{subtitle}");
        let found = search(&mut searcher, "schedule mai", &tasks, true, NOW).unwrap();
        assert_eq!(found[0].action, Action::Plan("mai".into()));
        assert_eq!((found.len(), found[1].title.as_str()), (2, "Mail"));

        let folder = std::env::temp_dir().join(format!("lamhix-tasks-{}", std::process::id()));
        let path = folder.join("tasks.json");
        save(&path, &tasks).unwrap();
        assert_eq!(load(&path), tasks);
        save(&path, &[]).unwrap();
        assert!(!path.exists() && load(&path).is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
