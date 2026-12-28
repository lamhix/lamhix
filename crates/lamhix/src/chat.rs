//! Conversations with the AI. They go on while the launcher is hidden, several at once if
//! you like, and can be come back to.

use std::path::PathBuf;

use gpui::{App, AppContext as _, Context, Entity, Global, ScrollHandle, Task};
use lamhix_core::ai::changes::{self, Changes};
use lamhix_core::ai::chats::{self, Saved};
use lamhix_core::ai::commands::{self, AiCommand};
use lamhix_core::ai::markdown::{self, Block};
use lamhix_core::ai::{self, Choice, Event, Provider, Turn};
use lamhix_core::undo::Kind;

use crate::ai::attach;

pub struct Chat {
    instructions: String,
    pub turns: Vec<Turn>,
    /// What each turn looks like, in step with `turns` once it is shown (see `draw`).
    pub drawn: Vec<Vec<Block>>,
    /// The command this is, and the selected text it is about.
    pub command: Option<(AiCommand, String)>,
    /// The text is still selected in the app in front, as far as we know: its place can be
    /// taken. Not once the conversation was left.
    pub in_place: bool,
    /// Files that go with the next thing said.
    pub files: Vec<PathBuf>,
    /// The name the user gave it.
    pub name: Option<String>,
    pub pinned: bool,
    /// Who answers here, where that isn't the usual one.
    pub choice: Option<Choice>,
    /// What the last answer changed in the text it is about.
    pub changes: Option<Changes>,
    /// Whether they are shown, or just the answer.
    pub show_changes: bool,
    /// Who was asked last.
    pub provider: Option<Provider>,
    /// The model that answers, and how hard it thinks, as shown.
    pub model: Option<String>,
    effort: Option<String>,
    pub state: State,
    pub scroll: ScrollHandle,
    asking: Option<Task<()>>,
    /// The scheduled task that asks in it.
    task: Option<u64>,
    /// What is said next has nothing to do with what was said before.
    alone: bool,
    /// Told the answer, or what went wrong, once.
    when_done: Option<WhenDone>,
}

type WhenDone = Box<dyn FnOnce(Result<String, String>, &mut App)>;

/// So many questions and answers of a scheduled task stay in its conversation.
const OF_A_TASK: usize = 40;

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Asked, and nothing came yet.
    Waiting,
    /// It looks something up on the web first.
    Searching,
    Answering,
    Done,
    /// The answer got too long and ends in the middle.
    Cut,
    Problem(String),
}

/// All conversations: the pinned ones, then the one something was said in last.
#[derive(Default)]
struct Chats {
    all: Vec<Entity<Chat>>,
    /// The kept ones were read: before that, saving would lose them.
    read: bool,
    saving: Option<Task<()>>,
}
impl Global for Chats {}

pub fn all(cx: &App) -> &[Entity<Chat>] {
    cx.try_global::<Chats>().map_or(&[], |chats| &chats.all)
}

/// The one something was said in last, or a new one.
pub fn latest(cx: &mut App) -> Entity<Chat> {
    let latest = all(cx).first().cloned();
    latest.unwrap_or_else(|| new(cx))
}

fn path() -> Option<std::path::PathBuf> {
    lamhix_core::data_dir().map(|dir| dir.join("chats.json"))
}

fn are_kept(cx: &App) -> bool {
    crate::config::get(cx).keep_chats.unwrap_or(true)
}

/// Read the conversations that were kept.
pub fn init(cx: &mut App) {
    cx.set_global(Chats::default());
    if !are_kept(cx) {
        cx.global_mut::<Chats>().read = true;
        save(cx);
        cx.background_spawn(async { attach::tidy(&[]) }).detach();
        return;
    }
    let Some(path) = path() else { return };
    let read = cx.background_spawn(async move {
        let kept = chats::load(&path);
        attach::tidy(&kept);
        kept
    });
    cx.spawn(async move |cx| {
        let kept = read.await;
        cx.update(|cx| {
            let kept: Vec<_> = kept
                .into_iter()
                .map(|saved| cx.new(|_| Chat::kept(saved)))
                .collect();
            let chats = cx.global_mut::<Chats>();
            let early = !chats.all.is_empty();
            chats.all.extend(kept);
            sort(cx);
            let chats = cx.global_mut::<Chats>();
            chats.read = true;
            if early {
                save(cx);
            }
        });
    })
    .detach();
}

/// The pinned ones first, and no more than are kept.
fn sort(cx: &mut App) {
    let mut all = std::mem::take(&mut cx.default_global::<Chats>().all);
    all.sort_by_key(|chat| !chat.read(cx).pinned);
    all.truncate(chats::MOST);
    cx.default_global::<Chats>().all = all;
}

pub fn pin(chat: &Entity<Chat>, pinned: bool, cx: &mut App) {
    chat.update(cx, |chat, _| chat.pinned = pinned);
    sort(cx);
    save(cx);
}

/// An empty name gives it back the one it had by itself.
pub fn rename(chat: &Entity<Chat>, name: &str, cx: &mut App) {
    let name = name.trim();
    let name = (!name.is_empty()).then(|| name.to_string());
    chat.update(cx, |chat, cx| {
        chat.name = name;
        cx.notify();
    });
    save(cx);
}

/// Keep the conversations on the disk as they are now, or nothing where that is turned off.
pub fn save(cx: &mut App) {
    let Some(path) = path().filter(|_| cx.default_global::<Chats>().read) else {
        return;
    };
    let kept: Vec<Saved> = if are_kept(cx) {
        let all = all(cx).iter().take(chats::MOST);
        all.map(|chat| chat.read(cx).to_keep()).collect()
    } else {
        Vec::new()
    };
    let before = cx.default_global::<Chats>().saving.take();
    let task = cx.background_spawn(async move {
        // One after the other, so that the latest is what stays.
        if let Some(before) = before {
            before.await;
        }
        if let Err(err) = chats::save(&path, &kept) {
            log::error!("could not keep the conversations: {err:#}");
        }
    });
    cx.default_global::<Chats>().saving = Some(task);
}

/// A conversation in which nothing was said yet. It is one of [`all`] once something is.
pub fn new(cx: &mut App) -> Entity<Chat> {
    cx.new(|_| Chat::new(ai::ANSWER.into(), None))
}

pub fn delete(chat: &Entity<Chat>, cx: &mut App) {
    let all = &mut cx.default_global::<Chats>().all;
    let place = all.iter().position(|one| one == chat);
    all.retain(|one| one != chat);
    let saved = chat.update(cx, |chat, cx| {
        chat.asking = None;
        chat.is_done(Err("Its chat was deleted.".into()), cx);
        chat.to_keep()
    });
    save(cx);
    // Nothing was said in the others.
    if let Some(place) = place {
        let title = format!(
            "Deleted the chat “{}”",
            lamhix_core::undo::short(chat.read(cx).title())
        );
        crate::undo::add(title, Kind::Chat(Box::new(saved), place), cx);
    }
}

/// Bring a deleted one back to its place.
pub fn put_back(saved: Saved, place: usize, cx: &mut App) {
    let chat = cx.new(|_| Chat::kept(saved));
    let all = &mut cx.default_global::<Chats>().all;
    all.insert(place.min(all.len()), chat);
    sort(cx);
    save(cx);
}

/// A conversation about `files`, in which nothing was said yet.
pub fn with_files(files: Vec<PathBuf>, cx: &mut App) -> Entity<Chat> {
    let chat = new(cx);
    chat.update(cx, |chat, _| chat.files = files);
    chat
}

/// Write something where the cursor is, in the app in front.
pub fn write(cx: &mut App) -> Entity<Chat> {
    let command = commands::writing();
    let to = lamhix_core::translate::yours_or(&crate::config::get(cx).translate_to);
    let instructions = commands::instructions(&command, to);
    cx.new(|cx| {
        let mut chat = Chat::new(instructions, Some((command, String::new())));
        chat.choice = choice_of("write", cx);
        chat
    })
}

/// Who answers the AI command `name`, where the user picked one for it.
fn choice_of(name: &str, cx: &App) -> Option<Choice> {
    let choices = &crate::config::get(cx).ai_command_models;
    choices.get(name).and_then(|text| Choice::parse(text))
}

/// Start a conversation with a question typed in Lamhix.
pub fn ask(question: String, cx: &mut App) -> Entity<Chat> {
    start(ai::ANSWER.into(), None, question, cx)
}

/// The conversation in which the scheduled task with this id asks.
pub fn of_task(id: u64, cx: &App) -> Option<Entity<Chat>> {
    let mut all = all(cx).iter();
    all.find(|chat| chat.read(cx).task == Some(id)).cloned()
}

/// Have a scheduled task ask its question, by itself, in the conversation with its other
/// answers. `done` is told the answer, or what went wrong.
pub fn ask_for_task(
    id: u64,
    question: String,
    cx: &mut App,
    done: impl FnOnce(Result<String, String>, &mut App) + 'static,
) {
    let chat = of_task(id, cx).unwrap_or_else(|| new(cx));
    if chat.read(cx).is_busy() {
        done(Err("Its chat is still busy with an answer.".into()), cx);
        return;
    }
    chat.update(cx, |chat, cx| {
        chat.task = Some(id);
        chat.alone = true;
        chat.when_done = Some(Box::new(done));
        let old = chat.turns.len().saturating_sub(OF_A_TASK);
        chat.turns.drain(..old);
        let old = old.min(chat.drawn.len());
        chat.drawn.drain(..old);
        chat.say(question, cx);
    });
}

/// Do `command` with the selected `text`.
pub fn about(command: AiCommand, text: String, cx: &mut App) -> Entity<Chat> {
    let to = lamhix_core::translate::yours_or(&crate::config::get(cx).translate_to);
    let instructions = commands::instructions(&command, to);
    let question = commands::question(&text);
    start(instructions, Some((command, text)), question, cx)
}

fn start(
    instructions: String,
    command: Option<(AiCommand, String)>,
    question: String,
    cx: &mut App,
) -> Entity<Chat> {
    let choice = command.as_ref();
    let choice = choice.and_then(|(command, _)| choice_of(&command.name, cx));
    let chat = cx.new(|_| Chat::new(instructions, command));
    chat.update(cx, |chat, cx| {
        chat.choice = choice;
        chat.say(question, cx)
    });
    chat
}

impl Chat {
    fn new(instructions: String, command: Option<(AiCommand, String)>) -> Self {
        Self {
            instructions,
            turns: Vec::new(),
            drawn: Vec::new(),
            in_place: command.is_some(),
            command,
            files: Vec::new(),
            name: None,
            pinned: false,
            choice: None,
            changes: None,
            show_changes: true,
            provider: None,
            model: None,
            effort: None,
            state: State::Done,
            scroll: ScrollHandle::new(),
            asking: None,
            task: None,
            alone: false,
            when_done: None,
        }
    }

    fn kept(saved: Saved) -> Self {
        let mut chat = Self::new(saved.instructions, saved.command);
        chat.in_place = false;
        chat.provider = saved.provider.as_deref().and_then(Provider::by_id);
        chat.model = saved.model;
        chat.name = saved.name;
        chat.pinned = saved.pinned;
        chat.task = saved.task;
        // Lamhix was closed before the answer came.
        if saved.turns.last().is_some_and(|turn| turn.mine) {
            chat.state = State::Problem("No answer came.".into());
        }
        chat.turns = saved.turns;
        chat
    }

    fn to_keep(&self) -> Saved {
        Saved {
            instructions: self.instructions.clone(),
            turns: self.turns.clone(),
            command: self.command.clone(),
            provider: self.provider.map(|provider| provider.id().into()),
            model: self.model.clone(),
            name: self.name.clone(),
            pinned: self.pinned,
            task: self.task,
        }
    }

    /// Before it is shown: a kept one has not been read yet.
    pub fn draw(&mut self) {
        for turn in &self.turns[self.drawn.len()..] {
            self.drawn.push(draw(turn));
        }
    }

    pub fn is_busy(&self) -> bool {
        use State::*;
        matches!(self.state, Waiting | Searching | Answering)
    }

    /// The last answer, once it is whole. One that was cut off isn't put in a text.
    pub fn answer(&self) -> Option<&str> {
        let last = self.turns.last().filter(|turn| !turn.mine)?;
        matches!(self.state, State::Done | State::Cut).then_some(last.text.as_str())
    }

    /// The text it is about, for a command.
    pub fn selected(&self) -> Option<String> {
        self.command.as_ref().map(|(_, text)| text.clone())
    }

    /// What goes in the place of the selected text, for a command that does that.
    pub fn replacement(&self) -> Option<String> {
        let (command, text) = self.command.as_ref()?;
        let answer = self.answer()?;
        let replaces = command.replaces && self.in_place && self.state == State::Done;
        replaces.then(|| commands::replacement(text, answer))
    }

    /// What it is about, in a line.
    pub fn title(&self) -> &str {
        match &self.name {
            Some(name) => name,
            None => chats::title(self.command.as_ref(), &self.turns),
        }
    }

    /// Whether it writes something new, rather than work on a selected text.
    pub fn is_writing(&self) -> bool {
        let command = self.command.as_ref();
        command.is_some_and(|(command, _)| command.is_writing())
    }

    /// Whether the words of `query` were said in it, or are in its name.
    pub fn is_found(&self, query: &str) -> bool {
        let said = self.turns.iter().map(|turn| turn.text.as_str());
        chats::is_found(query, std::iter::once(self.title()).chain(said))
    }

    /// Have `files` go with the next thing said; what is wrong with one that can't.
    pub fn attach(&mut self, files: Vec<PathBuf>, cx: &mut Context<Self>) -> Option<String> {
        let mut problem = None;
        for file in files {
            match attach::problem(&file) {
                Some(why) => problem = Some(why),
                None if self.files.contains(&file) => {}
                None => self.files.push(file),
            }
        }
        cx.notify();
        problem
    }

    /// Say the next thing.
    pub fn say(&mut self, text: String, cx: &mut Context<Self>) {
        let mut turn = Turn::mine(text);
        turn.files = std::mem::take(&mut self.files);
        self.push(turn);
        self.send(cx);
        let this = cx.entity();
        cx.defer(move |cx| {
            let all = &mut cx.default_global::<Chats>().all;
            all.retain(|one| *one != this);
            all.insert(0, this);
            sort(cx);
            save(cx);
        });
    }

    fn push(&mut self, turn: Turn) {
        self.draw();
        self.drawn.push(draw(&turn));
        self.turns.push(turn);
    }

    fn is_done(&mut self, answer: Result<String, String>, cx: &mut Context<Self>) {
        if let Some(when_done) = self.when_done.take() {
            cx.defer(move |cx| when_done(answer, cx));
        }
    }

    /// Ask for the answer again, without what came of it.
    pub fn again(&mut self, cx: &mut Context<Self>) {
        while self.turns.last().is_some_and(|turn| !turn.mine) {
            self.turns.pop();
        }
        self.drawn.truncate(self.turns.len());
        if self.turns.is_empty() {
            return;
        }
        self.send(cx);
    }

    /// Stop the answer; what came of it stays.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.asking = None;
        self.state = match self.turns.last() {
            Some(turn) if !turn.mine => State::Cut,
            _ => State::Problem("Stopped.".into()),
        };
        self.is_done(Err("It was stopped.".into()), cx);
        cx.defer(save);
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        let settings = crate::config::get(cx);
        // A command works on the text alone.
        let web = settings.ai_web.unwrap_or(false) && self.command.is_none();
        self.provider = match &self.choice {
            Some(choice) => Some(choice.provider),
            None => settings.ai_provider(),
        };
        self.model = None;
        self.changes = None;
        self.state = State::Waiting;
        self.scroll.scroll_to_bottom();
        let mut turns = self.turns.clone();
        if std::mem::take(&mut self.alone) {
            turns.drain(..turns.len() - 1);
        }
        let instructions = self.instructions.clone();
        let answer = crate::ai::ask(instructions, turns, self.choice.clone(), web, cx);
        self.asking = Some(cx.spawn(async move |this, cx| {
            let answer = match answer.await {
                Ok(answer) => answer,
                Err(problem) => {
                    this.update(cx, |this, cx| this.hear(vec![Event::Problem(problem)], cx))
                        .ok();
                    return;
                }
            };
            this.update(cx, |this, _| this.effort = answer.effort.clone())
                .ok();
            while let Ok(event) = answer.events.recv().await {
                // Drawn once for all that came meanwhile.
                let more = std::iter::from_fn(|| answer.events.try_recv().ok());
                let events = std::iter::once(event).chain(more).collect();
                let more = this.update(cx, |this, cx| this.hear(events, cx));
                if !more.unwrap_or(false) {
                    return;
                }
            }
        }));
        cx.notify();
    }

    /// Take in what came; false once it has ended.
    fn hear(&mut self, events: Vec<Event>, cx: &mut Context<Self>) -> bool {
        // Whoever scrolled up to read is left there.
        let below = self.scroll.max_offset().y + self.scroll.offset().y;
        if below < gpui::px(40.) {
            self.scroll.scroll_to_bottom();
        }
        for event in events {
            match event {
                Event::Model(id) => {
                    let name = ai::model_name(&id);
                    self.model = Some(match &self.effort {
                        Some(effort) => format!("{name} · {}", ai::effort_name(effort)),
                        None => name,
                    });
                    if self.provider == Some(Provider::ClaudeCode)
                        && self.choice.is_none()
                        && !crate::config::get(cx).ai_models.contains_key("claude-code")
                    {
                        cx.defer(move |cx| crate::ai::claude_code_uses(id, cx));
                    }
                }
                Event::Text(text) => {
                    if self.turns.last().is_some_and(|turn| turn.mine) {
                        self.push(Turn::theirs(""));
                    }
                    if let Some(turn) = self.turns.last_mut() {
                        turn.text.push_str(&text);
                    }
                    self.state = State::Answering;
                }
                Event::Searching => {
                    // It may have said that it will: what comes next is not the same line.
                    if let Some(turn) = self.turns.last_mut()
                        && !turn.mine
                        && !turn.text.ends_with('\n')
                    {
                        turn.text.push_str("\n\n");
                    }
                    log::info!("the AI looks something up");
                    self.state = State::Searching;
                }
                Event::Sources(sources) => {
                    if self.turns.last().is_some_and(|turn| turn.mine) {
                        self.push(Turn::theirs(""));
                    }
                    if let Some(turn) = self.turns.last_mut() {
                        add_sources(turn, sources);
                    }
                }
                Event::Done if self.turns.last().is_some_and(|turn| turn.mine) => {
                    self.state = State::Problem("No answer came.".into());
                }
                Event::Done => self.state = State::Done,
                Event::Cut => self.state = State::Cut,
                Event::Problem(problem) => {
                    log::warn!("the AI: {problem}");
                    self.state = State::Problem(problem);
                }
            }
        }
        if let (Some(turn), Some(drawn)) = (self.turns.last_mut(), self.drawn.last_mut())
            && !turn.mine
        {
            if self.command.is_some() && self.state == State::Done {
                turn.text = commands::bare(&turn.text).into();
            }
            if self.state == State::Done && self.provider == Some(Provider::ClaudeCode) {
                let (text, sources) = ai::take_sources(&turn.text);
                if !sources.is_empty() {
                    turn.text = text.into();
                    add_sources(turn, sources);
                }
            }
            *drawn = markdown::parse(&turn.text);
        }
        if self.state == State::Done {
            self.changes = self.what_changed();
            // The test runners in scripts/test read this line (RUST_LOG=lamhix=debug).
            log::debug!("the AI answered: {}", self.answer().unwrap_or_default());
            let changes = self
                .changes
                .as_ref()
                .map_or(0, |changes| changes.marks.len());
            let sources = self.turns.last().map_or(0, |turn| turn.sources.len());
            log::debug!("changes shown: {changes}, sources: {sources}");
        }
        if !self.is_busy() {
            let answer = match &self.state {
                State::Problem(problem) => Err(problem.clone()),
                _ => Ok(self.answer().unwrap_or_default().to_string()),
            };
            self.is_done(answer, cx);
            cx.defer(save);
        }
        cx.notify();
        self.is_busy()
    }
}

impl Chat {
    /// What the answer changes in the selected text, for a command that takes its place.
    fn what_changed(&self) -> Option<Changes> {
        let (command, text) = self.command.as_ref()?;
        if !command.replaces || text.is_empty() {
            return None;
        }
        changes::between(text, &commands::replacement(text, self.answer()?))
    }
}

fn add_sources(turn: &mut Turn, sources: Vec<ai::Source>) {
    for source in sources {
        if !turn.sources.iter().any(|known| known.url == source.url) {
            turn.sources.push(source);
        }
    }
}

/// What it looks like. What you said is shown as you typed it.
fn draw(turn: &Turn) -> Vec<Block> {
    match turn.mine {
        true => Vec::new(),
        false => markdown::parse(&turn.text),
    }
}
