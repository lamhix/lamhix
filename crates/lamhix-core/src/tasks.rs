//! Scheduled tasks: something Lamhix does by itself at a time. `every weekday at 9:00` and
//! then an app, a script, a command, a question to the AI or something to be reminded of.
//! `tasks ` lists them. The app does them while it runs (see its `tasks.rs`).

use std::path::Path;

use jiff::civil::{Date, Time};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _, Zoned};
use serde::{Deserialize, Serialize};

use crate::commands::Command;
use crate::items::{Action, Glyph, Item};
use crate::lang::fold;
use crate::search::Searcher;
use crate::{commands, timers};

pub const PREFIX: &str = "tasks ";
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
            Self::Days { days, at } => format!("every {} at {}", days_text(days), clock(*at)),
            Self::Month { day, at } => {
                format!("every month on the {} at {}", nth(*day), clock(*at))
            }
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

// ---- what is typed -------------------------------------------------------------------------

/// A time and what comes after it, as typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub when: When,
    pub what: String,
    /// "remind me" was said.
    pub remind: bool,
}

/// The words of a query, folded and as they were typed.
struct Words<'a> {
    typed: Vec<&'a str>,
    folded: Vec<String>,
    at: usize,
}

impl<'a> Words<'a> {
    fn new(text: &'a str) -> Self {
        let typed: Vec<&str> = text.split_whitespace().collect();
        let folded = typed
            .iter()
            .map(|word| fold(&crate::calc::normalize(word)))
            .map(|word| word.trim_end_matches(',').to_string())
            .collect();
        Self {
            typed,
            folded,
            at: 0,
        }
    }

    fn peek(&self) -> &str {
        self.folded.get(self.at).map_or("", |word| word)
    }

    fn rest(&self) -> String {
        self.typed[self.at..].join(" ")
    }

    /// Go past one of these words, or of those of other languages, which may be several.
    fn take(&mut self, english: &[&str], others: &[String]) -> bool {
        let left = &self.folded[self.at..];
        let matches = |phrase: &str| {
            let count = phrase.split(' ').count();
            let same = count <= left.len() && phrase.split(' ').eq(left[..count].iter());
            same.then_some(count)
        };
        let english = english.iter().filter_map(|phrase| matches(phrase));
        let others = others.iter().filter_map(|phrase| matches(phrase));
        let Some(count) = english.chain(others).max() else {
            return false;
        };
        self.at += count;
        true
    }

    /// A day of the week.
    fn day(&mut self) -> Option<usize> {
        const ENGLISH: [&[&str]; 7] = [
            &["monday", "mondays", "mon"],
            &["tuesday", "tuesdays", "tue"],
            &["wednesday", "wednesdays", "wed"],
            &["thursday", "thursdays", "thu"],
            &["friday", "fridays", "fri"],
            &["saturday", "saturdays", "sat"],
            &["sunday", "sundays", "sun"],
        ];
        let others = &crate::lang::get().words;
        let others = [
            &others.monday,
            &others.tuesday,
            &others.wednesday,
            &others.thursday,
            &others.friday,
            &others.saturday,
            &others.sunday,
        ];
        (0..7).find(|day| self.take(ENGLISH[*day], others[*day]))
    }

    /// "9:00", "9:30 pm", "9am", "noon"; a number alone only where `sure` that it is a time.
    fn time(&mut self, sure: bool) -> Option<Time> {
        let word = self.peek().to_string();
        match word.as_str() {
            "noon" => {
                self.at += 1;
                return Time::new(12, 0, 0, 0).ok();
            }
            "midnight" => {
                self.at += 1;
                return Some(Time::midnight());
            }
            _ => {}
        }
        let digits = word
            .find(|c: char| !(c.is_ascii_digit() || c == ':'))
            .unwrap_or(word.len());
        let (number, mut half) = (&word[..digits], word[digits..].to_string());
        let mut count = 1;
        if half.is_empty() {
            let next = self.folded.get(self.at + 1).map_or("", |word| word);
            if matches!(next, "am" | "pm" | "a.m." | "p.m." | "ص" | "م") {
                half = next.to_string();
                count = 2;
            }
        }
        let (hour, minute) = match number.split_once(':') {
            Some((hour, minute)) if minute.len() == 2 => (hour, minute.parse().ok()?),
            Some(_) => return None,
            None => {
                let last = self.at + 1 == self.folded.len();
                if half.is_empty() && !sure && !last {
                    return None;
                }
                (number, 0)
            }
        };
        let hour: i8 = hour.parse().ok()?;
        let hour = match half.as_str() {
            "" => hour,
            "am" | "a.m." | "ص" if (1..=12).contains(&hour) => hour % 12,
            "pm" | "p.m." | "م" if (1..=12).contains(&hour) => hour % 12 + 12,
            // "9h", as French writes it.
            "h" => hour,
            _ => return None,
        };
        let time = Time::new(hour, minute, 0, 0).ok()?;
        self.at += count;
        Some(time)
    }

    /// "3 January", "January 3 2028" or "2027-01-03": the next one, where no year is said.
    fn date(&mut self, today: Date) -> Option<Date> {
        const MONTHS: [&str; 12] = [
            "january",
            "february",
            "march",
            "april",
            "may",
            "june",
            "july",
            "august",
            "september",
            "october",
            "november",
            "december",
        ];
        if let Ok(date) = self.peek().parse::<Date>() {
            self.at += 1;
            return Some(date);
        }
        let word = |ahead: usize| self.folded.get(self.at + ahead).map_or("", |word| word);
        let month = |word: &str| {
            let is = |name: &&str| *name == word || word.len() == 3 && name.starts_with(word);
            MONTHS.iter().position(is).map(|at| at as i8 + 1)
        };
        let day = |word: &str| -> Option<i8> {
            let number = word.trim_end_matches(|c: char| c.is_ascii_alphabetic());
            let rest = &word[number.len()..];
            let fits = matches!(rest, "" | "st" | "nd" | "rd" | "th");
            fits.then(|| number.parse().ok())?
        };
        let (month, day) = match (month(word(0)), day(word(0))) {
            (Some(month), _) => (month, day(word(1))?),
            (None, Some(day)) => (month(word(1))?, day),
            (None, None) => return None,
        };
        if let Some(year) = word(2).parse().ok().filter(|_| word(2).len() == 4) {
            self.at += 3;
            return Date::new(year, month, day).ok();
        }
        // The 29th of February is there in some years only.
        let mut years =
            (0..=4).filter_map(|ahead| Date::new(today.year() + ahead, month, day).ok());
        let date = years.find(|date| *date >= today)?;
        self.at += 2;
        Some(date)
    }

    /// "on the 15th", "on day 15", "on the last day".
    fn day_of_month(&mut self) -> Option<i8> {
        const NTH: [&str; 11] = [
            "st", "nd", "rd", "th", ".", "er", "º", "-го", "日", "号", "일",
        ];
        let before = self.at;
        let others = &crate::lang::get().words.day_of_month;
        let sure = self.take(&["on", "on the", "on day"], others);
        if !sure {
            self.take(&["the"], &[]);
        }
        if self.take(&["last day"], &[]) {
            return Some(LAST_DAY);
        }
        let word = self.peek();
        let digits = word.bytes().take_while(u8::is_ascii_digit).count();
        let (number, rest) = word.split_at(digits);
        let day = number.parse().ok().filter(|day| (1..=31).contains(day));
        let day = day.filter(|_| NTH.contains(&rest) || sure && rest.is_empty());
        match day {
            Some(_) => self.at += 1,
            None => self.at = before,
        }
        day
    }

    /// "the 15th of every month", where `month` is what comes after the day.
    fn day_of(&mut self, month: &[&str]) -> Option<i8> {
        let before = self.at;
        let day = self.day_of_month().filter(|_| self.take(month, &[]));
        if day.is_none() {
            self.at = before;
        }
        day
    }

    fn at_time(&mut self) -> Option<Time> {
        let before = self.at;
        let sure = self.take(&["at", "@"], &crate::lang::get().words.at);
        let time = self.time(sure);
        if time.is_none() {
            self.at = before;
        }
        time
    }
}

/// The time at the start of `text`, and what comes after it.
pub fn parse(text: &str, now: i64, zone: &TimeZone) -> Option<Asked> {
    let mut words = Words::new(text);
    let others = &crate::lang::get().words;
    if words.take(&["remind me", "remind me to"], &others.remind) {
        let rest = words.rest();
        let (when, what) = match start(&rest, now, zone, Some(MORNING)) {
            Some(found) => found,
            None => end(&rest, now, zone)?,
        };
        let what = what.strip_prefix("to ").unwrap_or(&what).to_string();
        return Some(Asked {
            when,
            what,
            remind: true,
        });
    }
    let (when, what) = start(text, now, zone, None)?;
    Some(Asked {
        when,
        what,
        remind: false,
    })
}

/// "call Sam at 17:00".
fn end(text: &str, now: i64, zone: &TimeZone) -> Option<(When, String)> {
    let starts: Vec<usize> = text
        .char_indices()
        .filter(|(at, _)| *at > 0 && text[..*at].ends_with(' '))
        .map(|(at, _)| at)
        .collect();
    starts.into_iter().find_map(|at| {
        let (when, rest) = start(&text[at..], now, zone, Some(MORNING))?;
        rest.is_empty().then(|| (when, text[..at].trim().into()))
    })
}

/// `usual`: the time of a day that was said without one.
fn start(text: &str, now: i64, zone: &TimeZone, usual: Option<Time>) -> Option<(When, String)> {
    let mut words = Words::new(text);
    let others = &crate::lang::get().words;
    if words.take(&["every", "each"], &others.every) {
        return every(words, now, zone);
    }
    if words.take(&["daily"], &others.daily) {
        let at = words.at_time().unwrap_or(MORNING);
        return Some((
            When::Days {
                days: [true; 7],
                at,
            },
            words.rest(),
        ));
    }
    if words.take(&["monthly"], &others.monthly) {
        return Some(every_month(words, None));
    }
    if let Some(day) = words.day_of(&["of every month", "of each month"]) {
        return Some(every_month(words, Some(day)));
    }
    if words.take(&["in", "after"], &others.after) {
        let (seconds, what) = duration(&words)?;
        return Some((When::Once(now + seconds), what));
    }
    // "9:00" alone is looked for, or worked out.
    let today = local(now, zone)?.date();
    if words.peek().starts_with(|c: char| c.is_ascii_digit()) && words.date(today).is_none() {
        return None;
    }
    words.at = 0;
    let once = |date: Date, at: Time| {
        let time = date.to_datetime(at).to_zoned(zone.clone()).ok()?;
        Some(time.timestamp().as_second())
    };
    // The day before the time or after it.
    let mut time = words.at_time();
    words.take(&["on"], &[]);
    let is_today = words.take(&["today"], &others.today);
    let days = if is_today {
        Some(0)
    } else if words.take(&["tomorrow"], &others.tomorrow) {
        Some(1)
    } else {
        let current = i64::from(today.weekday().to_monday_zero_offset());
        words.day().map(|day| (day as i64 - current).rem_euclid(7))
    };
    let date = days.is_none().then(|| words.date(today)).flatten();
    let has_day = days.is_some() || date.is_some();
    time = time.or_else(|| words.at_time());
    let time = time.or(usual.filter(|_| has_day))?;
    if let Some(date) = date {
        let at = once(date, time).filter(|at| *at > now)?;
        return Some((When::Once(at), words.rest()));
    }
    let at = match days {
        Some(days) => {
            let at = once(today.checked_add(days.days()).ok()?, time)?;
            if at <= now && is_today {
                return None;
            }
            // This day of the week is over for today: the next one.
            if at <= now && days == 0 {
                once(today.checked_add(7.days()).ok()?, time)?
            } else {
                at
            }
        }
        None => Some(once(today, time)?)
            .filter(|at| *at > now)
            .or_else(|| once(today.tomorrow().ok()?, time))?,
    };
    Some((When::Once(at), words.rest()))
}

fn every(mut words: Words, now: i64, zone: &TimeZone) -> Option<(When, String)> {
    let others = &crate::lang::get().words;
    if words.take(&["month"], &others.month) {
        return Some(every_month(words, None));
    }
    if let Some(day) = words.day_of(&["of the month"]) {
        return Some(every_month(words, Some(day)));
    }
    let mut days = [false; 7];
    let mut usual = MORNING;
    if words.take(&["day", "single day"], &others.day) {
        days = [true; 7];
    } else if words.take(&["weekday", "workday"], &others.weekday) {
        days = WEEKDAYS;
    } else if words.take(&["morning"], &[]) {
        days = [true; 7];
    } else if words.take(&["evening"], &[]) {
        days = [true; 7];
        usual = Time::constant(18, 0, 0, 0);
    } else if words.take(&["night"], &[]) {
        days = [true; 7];
        usual = Time::constant(21, 0, 0, 0);
    } else {
        while let Some(day) = words.day() {
            days[day] = true;
            words.take(&["and", "&"], &others.and);
        }
    }
    if days != [false; 7] {
        let at = words.at_time().unwrap_or(usual);
        return Some((When::Days { days, at }, words.rest()));
    }
    let (seconds, what) = match timers::unit_seconds(words.peek()) {
        Some(unit) => {
            words.at += 1;
            (unit as i64, words.rest())
        }
        None => duration(&words)?,
    };
    // The first at a whole minute.
    let from = local(now, zone)?.timestamp().as_second() / 60 * 60;
    let seconds = seconds.max(60) / 60 * 60;
    Some((When::Every { seconds, from }, what))
}

/// The day and the time in either order; the first where no day is said.
fn every_month(mut words: Words, day: Option<i8>) -> (When, String) {
    let time = words.at_time();
    let day = day.or_else(|| words.day_of_month()).unwrap_or(1);
    let at = time.or_else(|| words.at_time()).unwrap_or(MORNING);
    (When::Month { day, at }, words.rest())
}

/// "30 minutes", and what comes after it. A number alone could be anything.
fn duration(words: &Words) -> Option<(i64, String)> {
    let number = words.peek();
    let has_unit = number.ends_with(|c: char| !c.is_ascii_digit());
    let next = words.folded.get(words.at + 1);
    let next_is_unit = next.is_some_and(|next| timers::unit_seconds(next).is_some());
    if !number.starts_with(|c: char| c.is_ascii_digit()) || !(has_unit || next_is_unit) {
        return None;
    }
    let (seconds, what) = timers::parse_duration(&words.rest())?;
    Some((i64::try_from(seconds).ok()?, what))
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

/// Rows for a time and what to do then. `find` gives the results for what was typed.
pub fn asked(
    typed: &str,
    now: u64,
    has_ai: bool,
    find: impl FnOnce(&str) -> Vec<Item>,
) -> Vec<Item> {
    let zone = TimeZone::system();
    let now = now as i64;
    let Some(asked) = parse(typed, now, &zone) else {
        return Vec::new();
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
    let what = asked.what.trim();
    if what.is_empty() {
        let hint = Item::new(
            "task:hint",
            format!("{}: what should happen?", capital(&when)),
            Action::SetQuery(format!("{} ", typed.trim())),
        );
        let hint = hint.kind("Schedule").glyph(Glyph::Text("◷".into()));
        return vec![hint.subtitle(
            "Go on typing: an app, a script, a command, a question, or something to remember",
        )];
    }
    let remind = new(what, What::Remind(what.into()));
    let mut remind = time(remind.glyph(Glyph::Text("◔".into())));
    remind.title = format!("Remind me: {what}");
    if asked.remind {
        return vec![remind];
    }
    let question = what.strip_prefix("ask ").unwrap_or(what);
    let ask = has_ai.then(|| {
        let ask = new(question, What::Ask(question.into()));
        let mut ask = time(ask.glyph(Glyph::Text("✦".into())));
        ask.title = format!("Ask the AI: {question}");
        ask
    });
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
    let sure = found.iter().take_while(|(meant, _)| *meant).count();
    let mut rows: Vec<Item> = found.into_iter().map(|(_, item)| item).collect();
    let asks = question != what || crate::ai::is_question(what);
    let mut at = if asks { 0 } else { sure };
    if let Some(ask) = ask {
        if asks {
            rows.insert(0, ask);
            at = 1;
        } else {
            rows.insert(at, ask);
        }
    }
    rows.insert(at, remind);
    rows
}

/// Whether every word that was typed begins one of the title, or the name of a command in
/// another language: "call Sam" isn't Calculator.
fn is_meant(item: &Item, what: &str) -> bool {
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

/// The tasks, for "tasks" and what is typed after it.
pub fn search(searcher: &mut Searcher, query: &str, tasks: &[Task], now: u64) -> Option<Vec<Item>> {
    let rest = query.trim_start().to_lowercase();
    let rest = rest.strip_prefix(PREFIX)?.trim().to_string();
    let zone = TimeZone::system();
    if tasks.is_empty() {
        let examples = [
            (
                "every weekday at 9:00 ",
                "Then an app, a script or a command",
            ),
            ("every day at 8:00 ask ", "Then a question for the AI"),
            ("remind me tomorrow at 17:00 to ", "Then what to remember"),
        ];
        let example = |(typed, then): (&str, &str)| {
            Item::new(
                format!("task:{typed}"),
                capital(typed.trim()),
                Action::SetQuery(typed.into()),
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
            searcher.score(&rest, title, &item.id, &none, now).is_some()
        });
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
            What::Ask(question) => format!("{when} ask {question}"),
            What::Remind(what) => format!("remind me {when} to {what}"),
            _ => format!("{when} {}", self.title),
        }
    }

    pub fn item(&self, now: i64, zone: &TimeZone) -> Item {
        let mut parts = Vec::new();
        match (&self.when, self.next) {
            (When::Once(at), _) => parts.push(capital(&day_and_time(*at, now, zone))),
            (when, Some(next)) if !self.paused => {
                parts.push(capital(&when.words(now, zone)));
                parts.push(format!("next {}", day_and_time(next, now, zone)));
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
        .kind(if self.paused { "Paused" } else { "Task" })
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

    /// When it is first, and what is left.
    fn first(text: &str) -> Option<(String, String)> {
        let (now, zone) = noon();
        let asked = parse(text, now, &zone)?;
        let next = asked.when.next(now, &zone)?;
        Some((day_and_time(next, now, &zone), asked.what))
    }

    #[test]
    fn times_are_read() {
        for (text, when, what) in [
            ("at 18:30 lock", "today at 18:30", "lock"),
            ("at 9 lock", "tomorrow at 09:00", "lock"),
            ("at 9pm lock", "today at 21:00", "lock"),
            ("at 12 am lock", "tomorrow at 00:00", "lock"),
            ("tomorrow at 7:15 mail", "tomorrow at 07:15", "mail"),
            ("tomorrow 7:15 mail", "tomorrow at 07:15", "mail"),
            ("at 7:15 tomorrow mail", "tomorrow at 07:15", "mail"),
            ("friday at noon mail", "Friday at 12:00", "mail"),
            ("on monday at 9 mail", "11 January at 09:00", "mail"),
            ("on 15 January at 9 mail", "15 January at 09:00", "mail"),
            ("jan 15th at 9 mail", "15 January at 09:00", "mail"),
            ("at 9 on 2027-02-03 mail", "3 February at 09:00", "mail"),
            ("3 january at 9 mail", "3 January at 09:00", "mail"),
            ("3 january 2028 at 9 mail", "3 January at 09:00", "mail"),
            ("5 march 2028 at 9 mail", "5 March 2028 at 09:00", "mail"),
            ("in 30m lock", "today at 12:30", "lock"),
            ("in 2 hours lock", "today at 14:00", "lock"),
            ("every day at 9 lock", "tomorrow at 09:00", "lock"),
            ("every day 13:00 lock", "today at 13:00", "lock"),
            ("daily at 9:00 lock", "tomorrow at 09:00", "lock"),
            ("every weekday 9am mail", "tomorrow at 09:00", "mail"),
            ("every sat and sun at 10 mail", "Saturday at 10:00", "mail"),
            ("every hour mail", "today at 13:00", "mail"),
            ("every 90 minutes mail", "today at 13:30", "mail"),
            ("every evening mail", "today at 18:00", "mail"),
            (
                "every month on the 15th at 8 mail",
                "15 January at 08:00",
                "mail",
            ),
            (
                "every month at 8 on the 4th mail",
                "4 February at 08:00",
                "mail",
            ),
            ("every month on 5 mail", "tomorrow at 09:00", "mail"),
            ("every month mail", "1 February at 09:00", "mail"),
            ("every month 3 reports", "1 February at 09:00", "3 reports"),
            (
                "every month the report",
                "1 February at 09:00",
                "the report",
            ),
            ("monthly on the 1st mail", "1 February at 09:00", "mail"),
            (
                "on the 20th of every month mail",
                "20 January at 09:00",
                "mail",
            ),
            (
                "every 20th of the month at 10 mail",
                "20 January at 10:00",
                "mail",
            ),
            (
                "every last day of the month mail",
                "31 January at 09:00",
                "mail",
            ),
            ("كل شهر يوم ٥ الساعة ١٠ بريد", "tomorrow at 10:00", "بريد"),
            ("كل شهر بريد", "1 February at 09:00", "بريد"),
            ("cada mes el día 5 correo", "tomorrow at 09:00", "correo"),
            ("jeden monat am 5. mail", "tomorrow at 09:00", "mail"),
            ("chaque mois le 5 courrier", "tomorrow at 09:00", "courrier"),
            ("每月 5号 9:00 锁屏", "tomorrow at 09:00", "锁屏"),
            (
                "every day 3 cups of tea",
                "tomorrow at 09:00",
                "3 cups of tea",
            ),
            ("كل يوم الساعة ٩ قفل", "tomorrow at 09:00", "قفل"),
            ("بكرا الساعة 7:30 قفل", "tomorrow at 07:30", "قفل"),
            ("بعد 10 دقائق قفل", "today at 12:10", "قفل"),
            ("cada día a las 18:00 apagar", "today at 18:00", "apagar"),
            (
                "jeden montag um 9 sperren",
                "11 January at 09:00",
                "sperren",
            ),
            (
                "chaque jour à 9h verrouiller",
                "tomorrow at 09:00",
                "verrouiller",
            ),
            (
                "каждый день в 9 блокировать",
                "tomorrow at 09:00",
                "блокировать",
            ),
            ("每天 9:00 锁屏", "tomorrow at 09:00", "锁屏"),
        ] {
            let found = first(text);
            assert_eq!(found, Some((when.into(), what.into())), "{text}");
        }
        for text in [
            "every",
            "everything",
            "at",
            "at home",
            "9:00",
            "in amman",
            "in 5 km",
            "monday",
            "tomorrow",
            "today",
            "every 5 guys",
            "every 2nd day mail",
            "every 1st monday of the month mail",
            "at 25:00 lock",
            "atom",
            "5pm in tokyo",
            "today at 9:00 lock",
            "5 january",
            "may 5 cinemas",
            "30 february at 9 mail",
        ] {
            assert_eq!(first(text), None, "{text}");
        }
    }

    #[test]
    fn reminders_take_the_time_on_either_side() {
        let (now, zone) = noon();
        for text in [
            "remind me at 17:00 to call Sam",
            "remind me to call Sam at 17:00",
            "remind me today at 17:00 to call Sam",
        ] {
            let asked = parse(text, now, &zone).unwrap();
            assert!(asked.remind);
            assert_eq!(asked.what, "call Sam", "{text}");
            assert_eq!(asked.when.words(now, &zone), "today at 17:00");
        }
        for (text, when) in [
            ("remind me tomorrow to call Sam", "tomorrow at 09:00"),
            ("remind me to call Sam on friday", "Friday at 09:00"),
            (
                "remind me every month on the 1st to call Sam",
                "every month on the 1st at 09:00",
            ),
            (
                "remind me to call Sam on the 1st of every month",
                "every month on the 1st at 09:00",
            ),
            ("remind me to call Sam on 15 january", "15 January at 09:00"),
            (
                "remind me 15 january at 8 to call Sam",
                "15 January at 08:00",
            ),
            ("ذكرني بكرا call Sam", "tomorrow at 09:00"),
        ] {
            let asked = parse(text, now, &zone).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(asked.what, "call Sam", "{text}");
            assert_eq!(asked.when.words(now, &zone), when, "{text}");
        }
        assert_eq!(parse("remind me to call Sam", now, &zone), None);
    }

    #[test]
    fn they_come_again() {
        let (now, zone) = noon();
        let day = 24 * 60 * 60;
        let daily = parse("every day at 9:00 lock", now, &zone).unwrap().when;
        let next = daily.next(now, &zone).unwrap();
        assert_eq!(daily.next(next, &zone), Some(next + day));
        // Asleep for days: once, not once for each.
        assert_eq!(daily.next(next + 5 * day + 60, &zone), Some(next + 6 * day));
        let hourly = parse("every 2 hours lock", now, &zone).unwrap().when;
        assert_eq!(hourly.next(now, &zone), Some(now + 7200));
        assert_eq!(
            hourly.next(now + 7200 * 9 + 1, &zone),
            Some(now + 7200 * 10)
        );
        // A month without a 31st has its last day.
        let last = parse("every month on the 31st at 9 lock", now, &zone);
        let last = last.unwrap().when;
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
        let night = When::Days {
            days: [true; 7],
            at: Time::constant(2, 30, 0, 0),
        };
        let next = night.next(before.timestamp().as_second(), &zone).unwrap();
        assert_eq!(clock(local(next, &zone).unwrap().time()), "03:30");
    }

    fn rows(query: &str, ai: bool) -> Vec<Item> {
        let frecency = crate::frecency::Frecency::default();
        let apps = [app("Calculator"), app("Mail")];
        let mut sources = Sources::new(&apps, &frecency, 1_800_000_000);
        sources.ai = ai.then_some(crate::ai::Provider::Ollama);
        build(&mut Searcher::default(), query, &sources)
    }

    #[test]
    fn what_to_do_is_found() {
        let first = |query: &str| rows(query, true)[0].title.clone();
        assert_eq!(first("every day at 9:00 mail"), "Mail");
        assert_eq!(first("at 23:00 shut down"), "Shut Down");
        assert_eq!(first("كل يوم 23:00 قفل"), "Lock Screen");
        assert_eq!(first("at 17:00 call Sam"), "Remind me: call Sam");
        assert_eq!(
            first("remind me at 17:00 to call Sam"),
            "Remind me: call Sam"
        );
        assert_eq!(
            first("every day at 9:00 ask three facts about space"),
            "Ask the AI: three facts about space"
        );
        assert_eq!(
            first("every day at 9:00 what happened today?"),
            "Ask the AI: what happened today?"
        );
        assert!(first("every day at 9:00").ends_with("what should happen?"));
        let without = rows("every day at 9:00 what happened today?", false);
        assert_eq!(without[0].title, "Remind me: what happened today?");
        // Commands that need someone there aren't offered.
        let titles = rows("at 17:00 undo last change", false);
        assert!(titles.iter().all(|item| item.title != "Undo Last Change"));
        assert!(!first("everest").contains("Remind"));
    }

    fn task(query: &str) -> Task {
        match rows(query, true).remove(0).action {
            Action::Schedule(task) => *task,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn some_are_not_done_late() {
        let off = task("at 23:00 shut down");
        assert!(off.needs_notice() && !off.is_done_late());
        let lock = task("at 23:00 lock screen");
        assert!(!lock.needs_notice() && !lock.is_done_late());
        assert!(task("at 23:00 mail").is_done_late());
        assert!(task("at 23:00 call Sam").is_done_late());
    }

    #[test]
    fn can_be_typed_again() {
        for query in [
            "every weekday at 09:00 Mail",
            "every Monday and Friday at 09:00 Mail",
            "every 2 hours Mail",
            "every month on the 22nd at 09:00 Mail",
            "every month on the last day at 09:00 Mail",
            "every day at 09:00 ask three facts about space",
            "25 December at 09:00 Mail",
            "25 December 2028 at 09:00 Mail",
        ] {
            let task = task(query);
            assert_eq!(task.query(1_800_000_000), query);
        }
        let reminder = task("remind me tomorrow at 17:00 to call Sam");
        assert_eq!(
            reminder.query(1_800_000_000),
            "remind me tomorrow at 17:00 to call Sam"
        );
    }

    #[test]
    fn listed_and_kept() {
        let mut searcher = Searcher::default();
        let examples = search(&mut searcher, "tasks ", &[], 0).unwrap();
        assert_eq!(examples.len(), 3);
        for example in &examples {
            let Action::SetQuery(query) = &example.action else {
                panic!()
            };
            let (now, zone) = noon();
            assert!(parse(query, now, &zone).is_some(), "{query}");
        }
        let mut mail = task("every day at 9:00 mail");
        mail.id = 3;
        mail.next = Some(1_800_005_000);
        let mut lock = task("every hour lock screen");
        lock.id = 4;
        lock.next = Some(1_800_003_600);
        lock.last = Some(Last {
            at: 1_800_000_000 - 60,
            went: Went::Wrong("no screen".into()),
        });
        let tasks = [mail, lock];
        let listed = search(&mut searcher, "tasks ", &tasks, 1_800_000_000).unwrap();
        assert_eq!(listed[0].title, "Lock Screen");
        let subtitle = listed[0].subtitle.as_deref().unwrap();
        assert!(subtitle.starts_with("Every hour · next "), "{subtitle}");
        assert!(subtitle.ends_with(": no screen"), "{subtitle}");
        let found = search(&mut searcher, "tasks mai", &tasks, 1_800_000_000).unwrap();
        assert_eq!(found.len(), 1);

        let folder = std::env::temp_dir().join(format!("lamhix-tasks-{}", std::process::id()));
        let path = folder.join("tasks.json");
        save(&path, &tasks).unwrap();
        assert_eq!(load(&path), tasks);
        save(&path, &[]).unwrap();
        assert!(!path.exists() && load(&path).is_empty());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
