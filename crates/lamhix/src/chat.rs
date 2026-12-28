//! Conversations with the AI. They go on while the launcher is hidden, several at once if
//! you like, and can be come back to.

use gpui::{App, AppContext as _, Context, Entity, Global, ScrollHandle, Task};
use lamhix_core::ai::chats::{self, Saved};
use lamhix_core::ai::commands::{self, AiCommand};
use lamhix_core::ai::markdown::{self, Block};
use lamhix_core::ai::{self, Event, Provider, Turn};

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
    /// Who was asked last.
    pub provider: Option<Provider>,
    /// The model that answers, and how hard it thinks, as shown.
    pub model: Option<String>,
    effort: Option<String>,
    pub state: State,
    pub scroll: ScrollHandle,
    asking: Option<Task<()>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum State {
    /// Asked, and nothing came yet.
    Waiting,
    Answering,
    Done,
    /// The answer got too long and ends in the middle.
    Cut,
    Problem(String),
}

/// All conversations, the one something was said in last first.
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
        return;
    }
    let Some(path) = path() else { return };
    let read = cx.background_spawn(async move { chats::load(&path) });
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
            chats.read = true;
            if early {
                save(cx);
            }
        });
    })
    .detach();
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
    cx.default_global::<Chats>().all.retain(|one| one != chat);
    chat.update(cx, |chat, _| chat.asking = None);
    save(cx);
}

/// Start a conversation with a question typed in Lamhix.
pub fn ask(question: String, cx: &mut App) -> Entity<Chat> {
    start(ai::ANSWER.into(), None, question, cx)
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
    let chat = cx.new(|_| Chat::new(instructions, command));
    chat.update(cx, |chat, cx| chat.say(question, cx));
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
            provider: None,
            model: None,
            effort: None,
            state: State::Done,
            scroll: ScrollHandle::new(),
            asking: None,
        }
    }

    fn kept(saved: Saved) -> Self {
        let mut chat = Self::new(saved.instructions, saved.command);
        chat.in_place = false;
        chat.provider = saved.provider.as_deref().and_then(Provider::by_id);
        chat.model = saved.model;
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
        }
    }

    /// Before it is shown: a kept one has not been read yet.
    pub fn draw(&mut self) {
        for turn in &self.turns[self.drawn.len()..] {
            self.drawn.push(draw(turn));
        }
    }

    pub fn is_busy(&self) -> bool {
        matches!(self.state, State::Waiting | State::Answering)
    }

    /// The last answer, once it is whole. One that was cut off isn't put in a text.
    pub fn answer(&self) -> Option<&str> {
        let last = self.turns.last().filter(|turn| !turn.mine)?;
        matches!(self.state, State::Done | State::Cut).then_some(last.text.as_str())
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
        chats::title(self.command.as_ref(), &self.turns)
    }

    /// Say the next thing.
    pub fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.push(Turn::mine(text));
        self.send(cx);
        let this = cx.entity();
        cx.defer(move |cx| {
            let all = &mut cx.default_global::<Chats>().all;
            all.retain(|one| *one != this);
            all.insert(0, this);
            all.truncate(chats::MOST);
            save(cx);
        });
    }

    fn push(&mut self, turn: Turn) {
        self.draw();
        self.drawn.push(draw(&turn));
        self.turns.push(turn);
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
        cx.defer(save);
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        self.provider = crate::config::get(cx).ai_provider();
        self.model = None;
        self.state = State::Waiting;
        self.scroll.scroll_to_bottom();
        let answer = crate::ai::ask(self.instructions.clone(), self.turns.clone(), cx);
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
            *drawn = markdown::parse(&turn.text);
        }
        if self.state == State::Done {
            // The test runners in scripts/test read this line (RUST_LOG=lamhix=debug).
            log::debug!("the AI answered: {}", self.answer().unwrap_or_default());
        }
        if !self.is_busy() {
            cx.defer(save);
        }
        cx.notify();
        self.is_busy()
    }
}

/// What it looks like. What you said is shown as you typed it.
fn draw(turn: &Turn) -> Vec<Block> {
    match turn.mine {
        true => Vec::new(),
        false => markdown::parse(&turn.text),
    }
}
