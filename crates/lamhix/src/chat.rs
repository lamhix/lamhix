//! A conversation with the AI. It goes on while the launcher is hidden, and the last one
//! can be come back to until Lamhix is closed.

use gpui::{App, AppContext as _, Context, Entity, Global, ScrollHandle, Task};
use lamhix_core::ai::commands::{self, AiCommand};
use lamhix_core::ai::markdown::{self, Block};
use lamhix_core::ai::{self, Event, Provider, Turn};

pub struct Chat {
    instructions: String,
    pub turns: Vec<Turn>,
    /// What each turn looks like, in step with `turns`.
    pub drawn: Vec<Vec<Block>>,
    /// The command this is, and the selected text it is about.
    pub command: Option<(AiCommand, String)>,
    /// Who was asked last.
    pub provider: Option<Provider>,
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

/// The last conversation.
#[derive(Default)]
struct Latest(Option<Entity<Chat>>);
impl Global for Latest {}

pub fn latest(cx: &App) -> Option<Entity<Chat>> {
    cx.try_global::<Latest>()?.0.clone()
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
    let chat = cx.new(|cx| {
        let mut chat = Chat {
            instructions,
            turns: Vec::new(),
            drawn: Vec::new(),
            command,
            provider: None,
            state: State::Done,
            scroll: ScrollHandle::new(),
            asking: None,
        };
        chat.say(question, cx);
        chat
    });
    cx.set_global(Latest(Some(chat.clone())));
    chat
}

impl Chat {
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
        (command.replaces && self.state == State::Done).then(|| commands::replacement(text, answer))
    }

    /// What it is about, in a line.
    pub fn title(&self) -> &str {
        match &self.command {
            Some((command, _)) => &command.title,
            None => self.turns.first().map_or("", |turn| &turn.text),
        }
    }

    /// Say the next thing.
    pub fn say(&mut self, text: String, cx: &mut Context<Self>) {
        self.push(Turn::mine(text));
        self.send(cx);
    }

    fn push(&mut self, turn: Turn) {
        self.drawn.push(match turn.mine {
            true => Vec::new(),
            false => markdown::parse(&turn.text),
        });
        self.turns.push(turn);
    }

    /// Ask for the answer again, without what came of it.
    pub fn again(&mut self, cx: &mut Context<Self>) {
        while self.turns.last().is_some_and(|turn| !turn.mine) {
            self.turns.pop();
            self.drawn.pop();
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
        cx.notify();
    }

    fn send(&mut self, cx: &mut Context<Self>) {
        self.provider = crate::config::get(cx).ai_provider();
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
        cx.notify();
        self.is_busy()
    }
}
