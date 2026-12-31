use serde::Deserialize;

use crate::adjust::{self, Change, Here, Wanted as WantedChange};
use crate::apps::AppEntry;
use crate::commands::{self, Command, Target};
use crate::items::{Action, Glyph, Item};
use crate::lang::fold;
use crate::placement::{self, Area, Gaps, Placement, Rect};
use crate::preferences::{self as prefs, Document};
use crate::script_commands::Output;
use crate::workspaces::{Display, Spot, percent};

pub const PREFIX: &str = "do ";
pub const COMMAND: &str = "mode:do";

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Change(Change),
    Run(Box<Item>, usize),
    Arrange(Box<AppEntry>, String, Placement),
    Quit(Box<AppEntry>),
    Restart(Box<AppEntry>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Plan {
    Waiting,
    Understood(Vec<Step>, Vec<String>),
    Asks(String),
    Problem(String),
    Done(Vec<Change>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub said: String,
    pub question: String,
}

impl Asked {
    pub fn answered(&self, answer: &str) -> String {
        let Self { said, question } = self;
        format!("{said}\n\nYou asked:\n{question}\n\nThey answered:\n{answer}")
    }

    fn rows(&self) -> Vec<Item> {
        let (first, rest) = in_two_lines(&self.question);
        let said = self.said.lines().next().unwrap_or_default();
        let mut question = row("do:asks", first, Action::SetQuery(PREFIX.into()));
        question.glyph = Glyph::Text("?".into());
        question.subtitle = Some(rest).filter(|rest| !rest.is_empty());
        let how = row(
            "do:answer",
            "Type your answer above, then press Enter",
            Action::SetQuery(PREFIX.into()),
        );
        vec![question, how.subtitle(format!("You said: {said}"))]
    }
}

const LINE: usize = 72;

fn in_two_lines(text: &str) -> (String, String) {
    if text.chars().count() <= LINE {
        return (text.into(), String::new());
    }
    let end = text
        .char_indices()
        .nth(LINE)
        .map_or(text.len(), |(at, _)| at);
    let at = text[..end].rfind(char::is_whitespace).unwrap_or(end);
    (text[..at].trim_end().into(), text[at..].trim_start().into())
}

pub fn asked(query: &str) -> Option<&str> {
    Some(query.trim_start().strip_prefix(PREFIX)?.trim())
}

const MOST_APPS: usize = 250;

pub fn app_names(mut used_most_first: Vec<&AppEntry>) -> Vec<&str> {
    used_most_first.truncate(MOST_APPS);
    used_most_first
        .into_iter()
        .map(|app| app.name.as_str())
        .collect()
}

fn offered() -> impl Iterator<Item = &'static commands::Spec> {
    commands::all()
        .filter(|spec| spec.id != COMMAND && !matches!(spec.target, Target::Run(Command::Place(_))))
}

fn volume(level: f64) -> Item {
    let level = level.clamp(0., 100.).round() as u8;
    let set = Action::Run(Command::SetVolume(level));
    Item::new("cmd:setvolume", format!("Volume: {level}%"), set)
        .subtitle("The sound of the computer")
        .glyph(Glyph::Text("♪".into()))
}

fn holds_apps(placement: Placement) -> bool {
    matches!(
        placement,
        Placement::Area(_)
            | Placement::Center
            | Placement::Maximize
            | Placement::AlmostMaximize
            | Placement::Reasonable
    )
}

pub fn instructions(doc: &Document, starts_at_login: bool, apps: &[&str]) -> String {
    let places = placement::all().filter(|place| placement::is_possible(place.placement));
    let (for_apps, only_in_front): (Vec<_>, Vec<_>) =
        places.partition(|place| holds_apps(place.placement));
    let listed = |places: &[&placement::Position]| {
        let places = places.iter();
        let places = places.map(|place| format!("{:?} ({})", place.id, place.title));
        places.collect::<Vec<_>>().join(", ")
    };
    let commands: Vec<String> = offered()
        .map(|spec| format!("  - {:?}: {}", spec.title, spec.subtitle))
        .collect();
    format!(
        r#"You turn what somebody typed into steps for Lamhix, a launcher app on their computer. They write in any language, in any order and with typing mistakes: work out what they mean. Answer with one JSON object and nothing else: {{"steps": [...]}}, with one object for each step, in the order they said. Each step is one of these:

- {{"open": "..."}}: open or switch to an app by its name in the list of apps below, or a website by its address, or a folder of theirs, or something else they have by the name they wrote. With "at" the window of the app also goes to a place: {{"open": "...", "at": "left"}}. This also moves an app that is open already. The usual folders are always "Downloads", "Documents", "Pictures", "Videos" and "Desktop", in English, however they are called
- {{"window": "left"}}: put the window they are in now at a place. Only when they name no app: with an app it is "open" and "at"
- {{"quit": "an app"}}: close an app
- {{"timer": "25m tea"}}: start a timer that long, with its name if they gave one, in their words. Only for a length of time, not for an hour of the day. {{"timer": ""}} shows the timers that run now, to stop one
- {{"save_windows": "the name they gave"}}: keep the windows open now under that name, to open them together again
- {{"volume": 50}}: the sound at that level, from 0 to 100. Only when they say where it should end: half is 50, the loudest is 100
- {{"run": "..."}}: one of the commands below, by its name in English. "Volume Up" and "Volume Down" change it by a tenth, and take "times": 1 for a bit or when they don't say, 3 for a lot, up to 10
{guide}

Places for "at" and "window": {for_apps}, or "x y width height" in percent of the screen. Only for "window": {only_in_front}. On the left is "left" and on the right is "right", the halves. A corner or a third is only for those who say so: "عاليسار" and "عاليمين" are only "left" and "right", never "topleft" and "topright", which are "فوق عاليسار" and "فوق عاليمين".

Commands for "run":
{commands}

Apps, those they use most first: {apps}

"The browser", "my mail" and the like mean the first app in the list that is one. "theme" is only how Lamhix looks, and dark mode of the computer is only the command "Toggle Dark Mode": one of the two, never both. A command does its work by itself, so open no page for it first. You don't know which hotkeys they have: who asks what one is gets {{"run": "Lamhix Settings"}}.

A name or a text they give to something new stays as they wrote it, letter by letter: never translate it. Do only what they ask for and never make up a step or a value. Where they ask for something that none of these can do, add "cannot" beside "steps" with one short sentence, in their language, that says so: {{"steps": [...], "cannot": "..."}}. Where you need to know more, add "ask" with a question of at most twelve words, in their language: {{"steps": [...], "ask": "..."}}. If nothing can be done, "steps" is empty. Say only what matters for what they want: no advice and nothing about steps you did take. When they answer a question of yours, the answer completes what they typed first.

Examples:
put my browser on the left and turn it down a bit
{{"steps": [{{"open": "the name of their browser in the list", "at": "left"}}, {{"run": "Volume Down", "times": 1}}]}}
dark theme pls and lock teh screen
{{"steps": [{{"setting": "theme", "to": "dark"}}, {{"run": "Lock Screen"}}]}}
open the clipboard with ctrl shift h
{{"steps": [{{"hotkey": "Clipboard History", "to": "Ctrl+Shift+H"}}]}}
حط هاي الشباك عاليسار
{{"steps": [{{"window": "left"}}]}}
افتح الملاحظات عاليمين والايميل عاليسار
{{"steps": [{{"open": "the name of their notes app in the list", "at": "right"}}, {{"open": "the name of their mail app in the list", "at": "left"}}]}}
علي الصوت شوي
{{"steps": [{{"run": "Volume Up", "times": 1}}]}}
make this window full size
{{"steps": [{{"window": "max"}}]}}
mute and cook dinner
{{"steps": [{{"run": "Toggle Mute"}}], "cannot": "Cooking is something I can't do here."}}
change the hotkey
{{"steps": [], "ask": "Which hotkey, and to which keys?"}}"#,
        guide = adjust::guide(doc, starts_at_login),
        for_apps = listed(&for_apps),
        only_in_front = listed(&only_in_front),
        commands = commands.join("\n"),
        apps = apps.join(", "),
    )
}

pub fn question(typed: &str) -> String {
    format!("They typed:\n{typed}")
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Wanted {
    open: Option<String>,
    at: Option<String>,
    window: Option<String>,
    quit: Option<String>,
    run: Option<String>,
    times: Option<f64>,
    timer: Option<String>,
    save_windows: Option<String>,
    volume: Option<f64>,
    #[serde(flatten)]
    change: WantedChange,
}

#[derive(Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Answer {
    pub steps: Vec<Wanted>,
    ask: Option<String>,
    cannot: Option<String>,
}

const MOST_STEPS: usize = 20;

pub fn read(answer: &str) -> Result<Answer, String> {
    let not_understood = || "The AI didn't make a step of it. Say it another way.".to_string();
    let json = answer.find('{').zip(answer.rfind('}'));
    let json = json.and_then(|(from, to)| answer.get(from..=to));
    let mut answer: Answer = json
        .and_then(|json| serde_json::from_str(json).ok())
        .ok_or_else(not_understood)?;
    for said in [&mut answer.ask, &mut answer.cannot] {
        *said = said
            .take()
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty());
    }
    match answer.steps.len() {
        0 if answer.ask.is_none() => Err(answer.cannot.unwrap_or_else(not_understood)),
        0..=MOST_STEPS => Ok(answer),
        _ => Err("That is too much at once. Say it in parts.".into()),
    }
}

impl Answer {
    pub fn needs_models(&self) -> bool {
        self.steps.iter().any(|step| step.change.needs_models())
    }

    pub fn plan(&self, doc: &Document, here: &mut Here) -> Plan {
        if let (true, Some(question)) = (self.steps.is_empty(), &self.ask) {
            return Plan::Asks(question.clone());
        }
        let mut doc = doc.clone();
        let (mut steps, mut problems) = (Vec::new(), Vec::new());
        for (at, one) in self.steps.iter().enumerate() {
            if self.steps[..at].contains(one) {
                continue;
            }
            match one
                .step(&mut doc, here, &mut problems)
                .map(|step| step.after(&mut steps))
            {
                Ok(step) if step.opens_page() && steps.iter().any(Step::opens_page) => {
                    problems.push(format!("{} has to wait: one page at a time.", step.title()));
                }
                Ok(step) => steps.push(step),
                Err(problem) => problems.push(problem),
            }
        }
        steps.sort_by_key(|step| (step.ends_it(), step.opens_page()));
        problems.extend(self.cannot.clone());
        problems.extend(self.ask.clone());
        Plan::Understood(steps, problems)
    }
}

fn folder(name: &str, here: &mut Here) -> Option<Item> {
    let found = (here.find)(&format!("{}{name}", crate::files::FOLDERS_PREFIX));
    let mut found = found.into_iter();
    found.find(|item| matches!(item.action, Action::Open(_)) && fold(&item.title) == fold(name))
}

fn place_named(name: &str, doc: &Document) -> Result<(String, Placement), String> {
    let words = fold(name);
    let known = placement::all().find(|place| place.id == words || fold(place.title) == words);
    if let Some(place) = known.filter(|place| placement::is_possible(place.placement)) {
        return Ok((place.title.into(), place.placement));
    }
    let mut own = prefs::entries(doc, "places").into_iter();
    let own = own.find(|(theirs, _)| fold(theirs) == words);
    let (title, area) = own.unwrap_or_else(|| (format!("{name} %"), name.to_string()));
    let area = Area::parse(&area).ok_or_else(|| format!("There is no place “{name}”."))?;
    Ok((title, Placement::Area(area)))
}

impl Wanted {
    fn step(
        &self,
        doc: &mut Document,
        here: &mut Here,
        left_out: &mut Vec<String>,
    ) -> Result<Step, String> {
        if let Some(name) = &self.open {
            return self.open(name.trim(), doc, here, left_out);
        }
        if let Some(level) = self.volume {
            return Ok(Step::Run(Box::new(volume(level)), 1));
        }
        if let Some(name) = &self.window {
            let (title, placement) = place_named(name.trim(), doc)?;
            let id = placement::all()
                .find(|place| place.placement == placement)
                .map_or_else(|| "window".to_string(), |place| place.command.into());
            let item = Item::new(id, title, Action::Run(Command::Place(placement)))
                .subtitle(placement::subtitle(placement))
                .glyph(placement::icon(placement));
            return Ok(Step::Run(Box::new(item), 1));
        }
        if let Some(name) = &self.quit {
            let item = adjust::find_item(name.trim(), here)?;
            return match item.action {
                Action::Launch(app) => Ok(Step::Quit(app)),
                _ => Err(format!("{} isn't an app to close.", item.title)),
            };
        }
        if let Some(name) = &self.run {
            return self.run(name.trim(), here);
        }
        if self
            .timer
            .as_deref()
            .is_some_and(|length| length.trim().is_empty())
        {
            let all = Action::SetQuery("timer ".into());
            let item = Item::new("timer:all", "Timers", all)
                .subtitle("Those that run now. Enter on one cancels it")
                .glyph(Glyph::Text("⏱".into()));
            return Ok(Step::Run(Box::new(item), 1));
        }
        if let Some(length) = &self.timer {
            let started = crate::timers::answers(&format!("timer {length}"), &[], 0);
            let started = started.into_iter().next();
            let item = started.ok_or_else(|| format!("“{length}” isn't a length of time."))?;
            return Ok(Step::Run(Box::new(item), 1));
        }
        if let Some(name) = self.save_windows.as_deref().map(str::trim) {
            if name.is_empty() {
                return Err("The windows need a name to be saved.".into());
            }
            let title = format!("Save the open windows as “{name}”");
            let item = Item::new("workspace:save", title, Action::SaveWorkspace(name.into()))
                .subtitle("Type the name later to open them together")
                .glyph(Glyph::Text("▦".into()));
            return Ok(Step::Run(Box::new(item), 1));
        }
        if self.change.is_empty() {
            return Err("The AI wants to do something that Lamhix can't.".into());
        }
        adjust::apply(&self.change, doc, here).map(Step::Change)
    }

    fn open(
        &self,
        name: &str,
        doc: &Document,
        here: &mut Here,
        left_out: &mut Vec<String>,
    ) -> Result<Step, String> {
        let is_app = here.apps.iter().any(|app| fold(&app.name) == fold(name));
        let address = crate::web::address(name).filter(|_| !is_app);
        let item = match address {
            Some(address) => address,
            None => adjust::find_item(name, here)
                .or_else(|problem| folder(name, here).ok_or(problem))?,
        };
        let at = self.at.as_deref().map(str::trim);
        let Some(at) = at.filter(|at| !at.is_empty()) else {
            return Ok(Step::Run(Box::new(item), 1));
        };
        let (title, placement) = place_named(at, doc)?;
        match item.action {
            Action::Launch(app) if holds_apps(placement) => {
                Ok(Step::Arrange(app, title, placement))
            }
            Action::Launch(app) => Err(format!("{} can't be opened at {title}.", app.name)),
            _ => {
                let title = &item.title;
                left_out.push(format!("Only apps have a place. {title} opens as usual."));
                Ok(Step::Run(Box::new(item), 1))
            }
        }
    }

    fn run(&self, name: &str, here: &mut Here) -> Result<Step, String> {
        let known = offered().find(|spec| fold(spec.title) == fold(name));
        let item = match known {
            Some(spec) => commands::item(spec),
            None => adjust::find_item(name, here)?,
        };
        let again = matches!(
            item.action,
            Action::Run(Command::VolumeUp | Command::VolumeDown)
        );
        let times = self.times.filter(|_| again).unwrap_or(1.);
        Ok(Step::Run(Box::new(item), times.clamp(1., 10.) as usize))
    }
}

impl Step {
    fn after(self, before: &mut Vec<Step>) -> Step {
        let Self::Run(item, _) = &self else {
            return self;
        };
        let Action::Launch(app) = &item.action else {
            return self;
        };
        let closed = |step: &Step| matches!(step, Self::Quit(closed) if closed.id == app.id);
        match before.iter().position(closed) {
            Some(at) => {
                before.remove(at);
                Self::Restart(app.clone())
            }
            None => self,
        }
    }

    pub fn title(&self) -> String {
        match self {
            Self::Change(change) => change.title.clone(),
            Self::Arrange(app, place, _) => format!("Open {}: {place}", app.name),
            Self::Quit(app) => format!("Close {}", app.name),
            Self::Restart(app) => format!("Restart {}", app.name),
            Self::Run(item, times) => {
                let title = &item.title;
                match (&item.action, times) {
                    (Action::Run(_), 1) => title.clone(),
                    (Action::Run(_), times) => format!("{title}, {times} times"),
                    (Action::Open(_), _) if item.id == "web:address" => title.clone(),
                    (Action::Script(_) | Action::AskAbout(_), _) => format!("Run {title}"),
                    (Action::Paste(_), _) => format!("Paste {title}"),
                    (Action::StartTimer(..) | Action::SaveWorkspace(_), _) => title.clone(),
                    _ => format!("Open {title}"),
                }
            }
        }
    }

    fn note(&self) -> String {
        match self {
            Self::Change(change) => change.note.clone(),
            Self::Arrange(..) => "Its window goes there, also when it is open already".into(),
            Self::Quit(_) | Self::Restart(_) => "It can still ask you to save".into(),
            Self::Run(item, _) => match &item.action {
                Action::Launch(_) => "Or go to it, when it is open already".into(),
                _ => item.subtitle.clone().unwrap_or_default(),
            },
        }
    }

    fn glyph(&self) -> Glyph {
        match self {
            Self::Change(_) => Glyph::Text("⚙".into()),
            Self::Run(item, _) => item.glyph.clone(),
            Self::Arrange(app, ..) | Self::Quit(app) | Self::Restart(app) => {
                Glyph::App(app.id.clone())
            }
        }
    }

    fn needs_care(&self) -> bool {
        matches!(self, Self::Run(item, _) if item.confirm)
    }

    pub fn opens_page(&self) -> bool {
        let Self::Run(item, _) = self else {
            return false;
        };
        match &item.action {
            Action::SetQuery(_) | Action::Ask(_) | Action::AskAbout(_) => true,
            Action::SaveWorkspace(_) => true,
            Action::Script(run) => run.output == Output::Show,
            Action::Run(command) => command.opens_page(),
            _ => false,
        }
    }

    fn ends_it(&self) -> bool {
        use Command::*;
        let Self::Run(item, _) = self else {
            return false;
        };
        matches!(
            item.action,
            Action::Run(Lock | Sleep | Restart | ShutDown | SignOut | Quit)
        )
    }
}

pub fn spots(arranged: &[(&AppEntry, Placement)], displays: &[Display], gaps: Gaps) -> Vec<Spot> {
    let main = |display: &Display| (display.whole.x, display.whole.y) == (0, 0);
    let at = displays.iter().position(main).unwrap_or(0);
    let Some(work) = displays.get(at).map(|display| display.work) else {
        return Vec::new();
    };
    let spot = |(app, placement): &(&AppEntry, Placement)| {
        let size = match placement {
            Placement::Center => Placement::Reasonable,
            other => *other,
        };
        let place: Rect = placement::place(size, work, work, gaps);
        Spot {
            app: app.name.clone(),
            display: at + 1,
            at: percent(place, work),
            maximized: *placement == Placement::Maximize && gaps.screen == 0,
            ..Spot::default()
        }
    };
    arranged.iter().map(spot).collect()
}

fn row(id: impl Into<String>, title: impl Into<String>, action: Action) -> Item {
    Item::new(id, title, action)
        .kind("Do")
        .glyph(Glyph::Text("→".into()))
}

const EXAMPLES: [&str; 3] = [
    "turn the volume down and lock the screen",
    "dark theme and a blue accent",
    "put this window on the left",
];

const REQUESTS: [&str; 31] = [
    "open", "close", "quit", "start", "stop", "restart", "put", "move", "place", "set", "make",
    "turn", "change", "switch", "use", "lower", "raise", "increase", "decrease", "mute", "unmute",
    "save", "add", "remove", "delete", "clear", "show", "hide", "remind", "maximize", "center",
];
const POLITE: [&str; 12] = [
    "please", "pls", "can", "could", "you", "i", "want", "to", "ممكن", "بدي", "لو", "سمحت",
];

pub fn is_request(typed: &str) -> bool {
    let typed = fold(typed.trim_end_matches(['.', '!', '。']));
    let words = typed.split_whitespace();
    let words: Vec<&str> = words.skip_while(|word| POLITE.contains(word)).collect();
    let (Some(first), Some(last)) = (words.first(), words.last()) else {
        return false;
    };
    let whole = words.join(" ");
    let theirs = &crate::lang::get().words.requests;
    let said = |word: &String| match word.is_ascii() {
        true => first == word || last == word,
        false => whole != *word && (whole.starts_with(word) || whole.ends_with(word)),
    };
    let one = words.len() == 1;
    match one && whole.is_ascii() || crate::ai::is_question(&typed) {
        true => false,
        false => REQUESTS.contains(first) || theirs.iter().any(said),
    }
}

pub fn offer(typed: &str) -> Option<Item> {
    let typed = typed.trim();
    let sentence = typed.contains(char::is_whitespace) || is_request(typed);
    (sentence && !crate::ai::is_question(typed)).then(|| to_ask(typed))
}

fn to_ask(typed: &str) -> Item {
    row(
        "do:ask",
        format!("Do: {typed}"),
        Action::WorkOut(typed.into()),
    )
    .subtitle("The AI works out the steps. You see them before anything is done")
}

pub fn page(query: &str, has_ai: bool, question: Option<&Asked>) -> Option<Vec<Item>> {
    let rest = asked(query).filter(|_| has_ai)?;
    if let Some(question) = question {
        if rest.is_empty() {
            return Some(question.rows());
        }
        let title = format!("Answer: {rest}");
        let answer = row("do:ask", title, Action::WorkOut(rest.into()));
        return Some(vec![answer.subtitle(question.question.clone())]);
    }
    if !rest.is_empty() {
        return Some(vec![to_ask(rest)]);
    }
    let example = |typed: &str| {
        let (first, others) = typed.split_at(1);
        let title = format!("{}{others}", first.to_uppercase());
        let action = Action::SetQuery(format!("{PREFIX}{typed}"));
        row(format!("do:{typed}"), title, action)
            .kind("Example")
            .subtitle("In your own words, in any language")
    };
    Some(EXAMPLES.map(example).into())
}

pub fn planned(plan: &Plan, typed: &str) -> Vec<Item> {
    let again = |title: &str| row("do:ask", title, Action::WorkOut(typed.into()));
    match plan {
        Plan::Waiting => vec![again("Working out the steps…").subtitle(typed)],
        Plan::Asks(problem) | Plan::Problem(problem) => {
            let (first, rest) = in_two_lines(problem);
            let more = match rest.is_empty() {
                true => "Go on typing, or press Enter to try again".into(),
                false => rest,
            };
            vec![again(&first).subtitle(more)]
        }
        Plan::Done(done) => {
            let back = if cfg!(target_os = "macos") {
                "Done. Cmd+Z takes it back"
            } else {
                "Done. Ctrl+Z takes it back"
            };
            let rows = done.iter().enumerate().map(|(at, change)| {
                let next = Action::SetQuery(PREFIX.into());
                row(format!("do:done{at}"), &change.title, next)
                    .glyph(Glyph::Text("✓".into()))
                    .subtitle(if change.parts.is_empty() {
                        "Done"
                    } else {
                        back
                    })
            });
            rows.collect()
        }
        Plan::Understood(steps, problems) => {
            let mut rows = Vec::new();
            if steps.len() > 1 {
                let titles: Vec<String> = steps.iter().map(Step::title).collect();
                let title = format!("Do these {} steps", steps.len());
                let mut all = row("do:all", title, Action::Steps(steps.clone()));
                all.confirm = steps.iter().any(Step::needs_care);
                rows.push(all.subtitle(titles.join(" · ")));
            }
            let changes: Vec<Step> = steps
                .iter()
                .filter(|step| matches!(step, Step::Change(_)))
                .cloned()
                .collect();
            let together = depend_on_each_other(&changes);
            rows.extend(steps.iter().enumerate().map(|(at, step)| {
                let these = match step {
                    Step::Change(_) if together => changes.clone(),
                    _ => vec![step.clone()],
                };
                let mut row = row(format!("do:{at}"), step.title(), Action::Steps(these))
                    .subtitle(step.note())
                    .glyph(step.glyph());
                row.confirm = step.needs_care();
                row
            }));
            rows.extend(problems.iter().enumerate().map(|(at, problem)| {
                again(problem)
                    .with_id(format!("do:problem{at}"))
                    .glyph(Glyph::Text("!".into()))
                    .subtitle(match steps.is_empty() {
                        true => "Go on typing, or press Enter to try again",
                        false => "This is left out",
                    })
            }));
            rows
        }
    }
}

fn depend_on_each_other(changes: &[Step]) -> bool {
    let parts = changes.iter().flat_map(|step| match step {
        Step::Change(change) => change.parts.as_slice(),
        _ => &[],
    });
    let mut paths: Vec<_> = parts.map(|part| &part.path).collect();
    let count = paths.len();
    paths.sort();
    paths.dedup();
    paths.len() != count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::Provider;
    use crate::frecency::Frecency;
    use crate::results::{self, Sources, tests::app};
    use crate::search::Searcher;

    fn plan(answer: &str) -> (Vec<Step>, Vec<String>) {
        let apps = [app("Firefox"), app("Text Editor"), app("Mail")];
        let frecency = Frecency::default();
        let sources = Sources::new(&apps, &frecency, 0);
        let mut here = Here {
            apps: &apps,
            find: &mut |name| results::build(&mut Searcher::default(), name, &sources),
            title: &|id| id.to_string(),
            check_keys: &|_, _, _| Ok(None),
            models: &[],
            installed: &[],
            starts_at_login: false,
        };
        let doc: Document = "[places]\nReading = \"70 0 30 100\"".parse().unwrap();
        match read(answer).unwrap().plan(&doc, &mut here) {
            Plan::Understood(steps, problems) => (steps, problems),
            other => panic!("{other:?}"),
        }
    }

    fn titles(answer: &str) -> (Vec<String>, Vec<String>) {
        let (steps, problems) = plan(answer);
        (steps.iter().map(Step::title).collect(), problems)
    }

    #[test]
    fn the_ai_is_told_what_there_is_and_nothing_private() {
        let doc: Document = "[snippets]\nsig = \"Zebra\"\n[places]\nOffice = \"0 0 50 50\""
            .parse()
            .unwrap();
        let told = instructions(&doc, false, &["Firefox", "Mail"]);
        for spec in offered() {
            assert!(told.contains(&format!("- {:?}: ", spec.title)));
        }
        for place in placement::all().filter(|place| placement::is_possible(place.placement)) {
            assert!(told.contains(&format!("{:?} (", place.id)), "{}", place.id);
        }
        assert!(told.contains("Firefox, Mail"));
        assert!(!told.contains("Zebra") && !told.contains("Office"));
    }

    #[test]
    fn a_question_waits_for_its_answer() {
        let answer = read(r#"{"steps": [], "ask": "Which hotkey?"}"#).unwrap();
        let mut here = Here {
            apps: &[],
            find: &mut |_| Vec::new(),
            title: &|id| id.to_string(),
            check_keys: &|_, _, _| Ok(None),
            models: &[],
            installed: &[],
            starts_at_login: false,
        };
        let Plan::Asks(question) = answer.plan(&Document::new(), &mut here) else {
            panic!("it asks");
        };
        let said = "change the hotkey".to_string();
        let asked = Asked { said, question };
        let titles = |query: &str| -> Vec<String> {
            let rows = page(query, true, Some(&asked)).unwrap().into_iter();
            rows.map(|row| row.title).collect()
        };
        assert_eq!(titles("do ")[0], "Which hotkey?");
        assert_eq!(titles("do the clipboard"), ["Answer: the clipboard"]);
        let all = asked.answered("the clipboard");
        assert!(all.starts_with("change the hotkey\n") && all.ends_with("\nthe clipboard"));
        assert!(all.contains("Which hotkey?"));
    }

    #[test]
    fn what_no_answer_would_help_with_is_no_question() {
        let cannot = r#"{"steps": [], "cannot": "The brightness can't be set here."}"#;
        assert_eq!(
            read(cannot),
            Err("The brightness can't be set here.".into())
        );
    }

    #[test]
    fn a_long_question_takes_two_lines() {
        assert_eq!(
            in_two_lines("Which one?"),
            ("Which one?".into(), String::new())
        );
        let long = "word ".repeat(20);
        let (first, rest) = in_two_lines(long.trim());
        assert!(first.chars().count() <= LINE && !rest.is_empty());
        assert_eq!(format!("{first} {rest}"), long.trim());
        let (first, rest) = in_two_lines(&"\u{0643}".repeat(100));
        assert_eq!(
            (first.chars().count(), rest.chars().count()),
            (LINE, 100 - LINE)
        );
    }

    #[test]
    fn answers_are_read_and_nothing_else() {
        let fenced = "Here:\n```json\n{\"steps\": [{\"run\": \"Lock Screen\"}]}\n```";
        assert_eq!(read(fenced).unwrap().steps.len(), 1);
        let unclear = r#"{"steps": [], "ask": " Which one? "}"#;
        assert_eq!(read(unclear).unwrap().ask.as_deref(), Some("Which one?"));
        for bad in [
            "",
            "Sure!",
            "{}",
            r#"{"steps": []}"#,
            r#"{"steps": "lock"}"#,
        ] {
            assert!(read(bad).is_err(), "{bad}");
        }
        let many = vec![r#"{"run": "Lock Screen"}"#; MOST_STEPS + 1].join(",");
        assert!(read(&format!(r#"{{"steps": [{many}]}}"#)).is_err());
    }

    #[test]
    fn several_steps_in_one_sentence() {
        let (steps, problems) = titles(
            r#"{"steps": [
                {"run": "Lock Screen"},
                {"open": "firefox", "at": "left"},
                {"open": "Text Editor", "at": "Reading"},
                {"open": "Mail"},
                {"open": "example.com/a"},
                {"run": "Volume Down", "times": 3},
                {"run": "Toggle Mute", "times": 3},
                {"setting": "theme", "to": "dark"},
                {"window": "topright"},
                {"window": "10 10 50 50"},
                {"quit": "Mail"}
            ], "cannot": "Dinner has to wait."}"#,
        );
        assert_eq!(
            steps,
            [
                "Open Firefox: Left Half",
                "Open Text Editor: Reading",
                "Open Mail",
                "Open example.com/a",
                "Volume Down, 3 times",
                "Toggle Mute",
                "Theme: System → Dark",
                "Top Right Quarter",
                "10 10 50 50 %",
                "Close Mail",
                "Lock Screen",
            ]
        );
        assert_eq!(problems, ["Dinner has to wait."]);
    }

    #[test]
    fn timers_saved_windows_and_a_restart() {
        let (steps, problems) = plan(
            r#"{"steps": [
                {"timer": "25m tea"},
                {"save_windows": "work"},
                {"quit": "Mail"},
                {"open": "Mail"},
                {"timer": "soon"}
            ]}"#,
        );
        let titles: Vec<String> = steps.iter().map(Step::title).collect();
        let wanted = [
            "Start a 25:00 timer",
            "Restart Mail",
            "Save the open windows as “work”",
        ];
        assert_eq!(titles, wanted);
        assert_eq!(problems, ["“soon” isn't a length of time."]);
    }

    #[test]
    fn what_cant_be_done_is_said() {
        let (steps, problems) = titles(
            r#"{"steps": [
                {"open": "Nothing like it"},
                {"open": "Mail", "at": "nowhere"},
                {"open": "Mail", "at": "min"},
                {"open": "example.com", "at": "left"},
                {"open": "file:///etc/passwd"},
                {"quit": "Lock Screen"},
                {"run": "format the disk"},
                {"dance": true},
                {"run": "Clipboard History"},
                {"run": "Emoji"},
                {"run": "Toggle Mute"}
            ]}"#,
        );
        assert_eq!(
            steps,
            ["Open example.com", "Toggle Mute", "Open Clipboard History"]
        );
        assert_eq!(problems.len(), 9, "{problems:?}");
    }

    #[test]
    fn the_volume_goes_to_a_level() {
        let (steps, problems) = titles(
            r#"{"steps": [{"volume": 50}, {"volume": 33.0}, {"volume": 400}, {"volume": 0}]}"#,
        );
        assert_eq!(
            steps,
            ["Volume: 50%", "Volume: 33%", "Volume: 100%", "Volume: 0%"]
        );
        assert!(problems.is_empty(), "{problems:?}");
    }

    #[test]
    fn a_timer_without_a_length_shows_them_all() {
        let (steps, _) = plan(r#"{"steps": [{"timer": " "}]}"#);
        assert_eq!(steps[0].title(), "Open Timers");
        assert!(steps[0].opens_page());
    }

    #[test]
    fn dangerous_steps_ask_twice() {
        let (steps, _) = plan(r#"{"steps": [{"run": "Shut Down"}, {"run": "Toggle Mute"}]}"#);
        let rows = planned(&Plan::Understood(steps, Vec::new()), "x");
        let confirmed: Vec<bool> = rows.iter().map(|row| row.confirm).collect();
        assert_eq!(confirmed, [true, false, true]);
        assert_eq!(rows[0].title, "Do these 2 steps");
        assert_eq!(rows[2].title, "Shut Down");
    }

    #[test]
    fn changes_that_belong_together_are_made_together() {
        let swapped = r#"{"steps": [
            {"hotkey": "Lock Screen", "to": "Ctrl+Shift+V"},
            {"hotkey": "Lock Screen", "to": "Ctrl+Shift+L"},
            {"run": "Toggle Mute"}
        ]}"#;
        let (steps, _) = plan(swapped);
        let rows = planned(&Plan::Understood(steps, Vec::new()), "x");
        let counts: Vec<usize> = rows
            .iter()
            .map(|row| match &row.action {
                Action::Steps(steps) => steps.len(),
                _ => 0,
            })
            .collect();
        assert_eq!(counts, [3, 2, 2, 1]);
    }

    #[test]
    fn apps_go_beside_each_other() {
        let screen = |x: i32| Display {
            whole: Rect::new(x, 0, 2000, 1000),
            work: Rect::new(x, 0, 2000, 960),
        };
        let displays = [screen(-2000), screen(0)];
        let (left, right) = (
            placement::find("left").unwrap().placement,
            placement::find("right").unwrap().placement,
        );
        let (a, b) = (app("Firefox"), app("Mail"));
        let placed = spots(&[(&a, left), (&b, right)], &displays, Gaps::default());
        assert_eq!(placed[0].at, [0., 0., 50., 100.]);
        assert_eq!(placed[1].at, [50., 0., 50., 100.]);
        assert_eq!(placed[1].display, 2);
        let whole = spots(&[(&a, Placement::Maximize)], &displays, Gaps::default());
        assert!(whole[0].maximized);
        let gaps = Gaps {
            windows: 10,
            screen: 10,
        };
        let apart = spots(&[(&a, Placement::Maximize)], &displays, gaps);
        assert!(!apart[0].maximized);
        assert_eq!(apart[0].at[0], 0.5);
        assert!(spots(&[(&a, left)], &[], Gaps::default()).is_empty());
    }

    #[test]
    fn the_page_is_there_with_an_ai() {
        let frecency = Frecency::default();
        let mut sources = Sources::new(&[], &frecency, 0);
        let titles = |query: &str, sources: &Sources| -> Vec<String> {
            let rows = results::build(&mut Searcher::default(), query, sources);
            rows.into_iter().map(|row| row.title).collect()
        };
        assert!(!titles("do lock it", &sources).contains(&"Do: lock it".into()));
        assert!(!titles("do anything", &sources).contains(&"Do Anything".into()));
        sources.ai = Some(Provider::Claude);
        assert_eq!(titles("do lock it", &sources)[0], "Do: lock it");
        assert_eq!(titles("do ", &sources).len(), EXAMPLES.len());
        assert_eq!(titles("do anything", &sources)[0], "Do: anything");
        assert!(titles("do", &sources).contains(&"Do Anything".into()));
        let done = ("do x".to_string(), Plan::Problem("Which one?".into()));
        sources.doing = Some(&done);
        assert_eq!(titles("do x", &sources), ["Which one?"]);
    }

    #[test]
    fn requests_are_known_by_their_words() {
        for typed in [
            "open firefox on the left",
            "please close word",
            "افتحلي الكروم",
            "ممكن تفتحلي الكروم وتسكر الوورد",
            "حط الكروم عاليسار",
            "خليه غامق",
            "öffne firefox links",
            "chrome'u sola aç",
            "打开微信",
            "クロームを開いて",
        ] {
            assert!(is_request(typed), "{typed}");
        }
        for typed in [
            "open",
            "firefox",
            "opening hours",
            "best coffee in amman",
            "احسن مطاعم عمان",
            "علي محمد",
            "شغل من البيت",
            "افتح",
            "open or closed?",
            "please",
            "",
        ] {
            assert!(!is_request(typed), "{typed}");
        }
    }

    #[test]
    fn without_the_word_only_when_chosen() {
        let apps = [app("Firefox"), app("Open Broadcaster")];
        let frecency = Frecency::default();
        let mut sources = Sources::new(&apps, &frecency, 0);
        sources.ai = Some(Provider::Claude);
        let titles = |query: &str, sources: &Sources| -> Vec<String> {
            let rows = results::build(&mut Searcher::default(), query, sources);
            rows.into_iter().map(|row| row.title).collect()
        };
        let place = |query: &str, sources: &Sources| {
            let offer = format!("Do: {query}");
            titles(query, sources)
                .iter()
                .position(|title| *title == offer)
        };
        assert_eq!(place("put firefox on the left", &sources), None);
        sources.do_without_word = true;
        assert_eq!(place("put firefox on the left", &sources), Some(0));
        assert_eq!(titles("put firefox on the left", &sources).len(), 3);
        assert!(place("best coffee in amman", &sources) > Some(0));
        assert!(place("open broad", &sources) > Some(0));
        assert!(place("start timer 5m", &sources).is_some());
        for query in ["firefox", "what is open?", "2 + 2 * 3?", ""] {
            assert_eq!(place(query, &sources), None, "{query}");
        }
        sources.ai = None;
        assert_eq!(place("put firefox on the left", &sources), None);
    }
}
