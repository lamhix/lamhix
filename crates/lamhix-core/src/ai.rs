//! Asking an AI: what to send to each provider and how to read what comes back.
//!
//! Nothing here goes on the network. The app sends a [`Request`], or runs the program of
//! [`program`], and gives every line of the reply to [`read`].

pub mod changes;
pub mod chats;
pub mod commands;
pub mod files;
pub mod markdown;
pub mod sign_in;

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::items::{Action, Item};

/// Whose AI answers, and how it is paid for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    /// A ChatGPT plan, signed in to in the browser.
    ChatGpt,
    /// OpenAI by key.
    OpenAi,
    /// Claude by key.
    Claude,
    /// Claude Code, when it is installed: it is signed in by itself.
    ClaudeCode,
    /// Gemini by key.
    Gemini,
    /// Models on this computer.
    Ollama,
}

/// What the user has to do before a provider answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    SignIn,
    /// Paste a key made on this page.
    Key(&'static str),
    /// Have this program installed.
    Program(&'static str),
}

impl Provider {
    pub const ALL: [Self; 6] = [
        Self::ChatGpt,
        Self::OpenAi,
        Self::Claude,
        Self::ClaudeCode,
        Self::Gemini,
        Self::Ollama,
    ];

    /// Its name in settings.toml.
    pub fn id(self) -> &'static str {
        match self {
            Self::ChatGpt => "chatgpt",
            Self::OpenAi => "openai",
            Self::Claude => "claude",
            Self::ClaudeCode => "claude-code",
            Self::Gemini => "gemini",
            Self::Ollama => "ollama",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|provider| provider.id() == id)
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::ChatGpt => "ChatGPT",
            Self::OpenAi => "OpenAI",
            Self::Claude => "Claude",
            Self::ClaudeCode => "Claude Code",
            Self::Gemini => "Gemini",
            Self::Ollama => "Ollama",
        }
    }

    pub fn access(self) -> Access {
        match self {
            Self::ChatGpt => Access::SignIn,
            Self::OpenAi => Access::Key("https://platform.openai.com/api-keys"),
            Self::Claude => Access::Key("https://platform.claude.com/settings/keys"),
            Self::Gemini => Access::Key("https://aistudio.google.com/apikey"),
            Self::ClaudeCode => Access::Program("claude"),
            Self::Ollama => Access::Program("ollama"),
        }
    }

    /// The model until the user picks one; `None` where the first of [`models`] is taken.
    pub fn default_model(self) -> Option<&'static str> {
        match self {
            Self::OpenAi => Some("gpt-6.2-sol"),
            Self::Claude => Some("claude-opus-5-6"),
            Self::Gemini => Some("gemini-4-neon"),
            // Whichever Claude Code is set to.
            Self::ClaudeCode => Some(""),
            Self::ChatGpt | Self::Ollama => None,
        }
    }
}

/// Starts a question, "ai why is the sky blue".
pub const PREFIX: &str = "ai ";

fn ask_item(provider: Provider, question: &str) -> Item {
    Item::new(
        "ai-ask",
        format!("Ask {}: {question}", provider.title()),
        Action::Ask(question.into()),
    )
    .kind("AI")
    .glyph(commands::icon(""))
}

/// The only row for a question that starts with [`PREFIX`].
pub fn asked(typed: &str, provider: Option<Provider>) -> Option<Vec<Item>> {
    let question = after_prefix(typed)?;
    let provider = provider?;
    if question.is_empty() {
        let hint = format!("Your chats. Or type a question for {}", provider.title());
        return Some(vec![commands::chats().subtitle(hint)]);
    }
    // Rows whose own names begin with "ai ", once enough of one is typed.
    let typed = typed.trim().to_lowercase();
    let named = [commands::on_screen(), commands::on_selected()];
    let named = named.into_iter().filter(|row| {
        question.chars().nth(1).is_some() && row.title.to_lowercase().starts_with(&typed)
    });
    Some(named.chain([ask_item(provider, question)]).collect())
}

/// The row that asks what is typed, among the results.
pub fn offer(typed: &str, provider: Option<Provider>) -> Option<Item> {
    let question = typed.trim();
    // One letter is the start of something else.
    question.chars().nth(1)?;
    Some(ask_item(provider?, question))
}

/// What follows [`PREFIX`], however that is written: "AI " too.
fn after_prefix(typed: &str) -> Option<&str> {
    let typed = typed.trim_start();
    let start = typed.get(..PREFIX.len())?;
    start
        .eq_ignore_ascii_case(PREFIX)
        .then(|| typed[PREFIX.len()..].trim())
}

/// Whether it ends the way questions do.
pub fn is_question(query: &str) -> bool {
    let query = query.trim_end();
    query.contains(char::is_whitespace) && query.ends_with(['?', '؟', '？'])
}

/// One side's part of the conversation.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Turn {
    pub mine: bool,
    pub text: String,
    /// Files that go with what was said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<PathBuf>,
    /// Pages of the web that the answer is from.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
}

impl Turn {
    fn new(mine: bool, text: String) -> Self {
        Self {
            mine,
            text,
            files: Vec::new(),
            sources: Vec::new(),
        }
    }

    pub fn mine(text: impl Into<String>) -> Self {
        Self::new(true, text.into())
    }

    pub fn theirs(text: impl Into<String>) -> Self {
        Self::new(false, text.into())
    }
}

/// A page of the web.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Source {
    pub title: String,
    pub url: String,
}

impl Source {
    fn read(value: &Value, url: &str) -> Option<Self> {
        let url = text_of(&value[url]).filter(|url| url.starts_with("http"))?;
        let title = text_of(&value["title"]).unwrap_or_else(|| self::site(&url).into());
        Some(Self { title, url })
    }

    /// Where it is, in short: "example.com".
    pub fn site(&self) -> &str {
        site(&self.url)
    }
}

fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.trim_start_matches("www.")
}

/// In the place of a model in a [`Choice`]: the one the provider answers with by itself.
const ITS_OWN: &str = "default";

/// Who answers: a provider, one of its models and an effort. What is left out is as in the
/// settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub provider: Provider,
    pub model: Option<String>,
    pub effort: Option<String>,
}

impl Choice {
    /// As written in settings.toml: "claude-code haiku low", "ollama qwen3:8b".
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        Some(Self {
            provider: Provider::by_id(words.next()?)?,
            model: words.next().filter(|word| *word != ITS_OWN).map(Into::into),
            effort: words.next().map(Into::into),
        })
    }

    pub fn to_text(&self) -> String {
        let model = self.model.as_deref().filter(|model| !model.is_empty());
        let effort = self.effort.as_deref();
        let model = model.or(effort.map(|_| ITS_OWN));
        let words = [Some(self.provider.id()), model, effort];
        words.into_iter().flatten().collect::<Vec<_>>().join(" ")
    }
}

/// A question with all that was said before it.
#[derive(Debug, Clone)]
pub struct Ask {
    pub provider: Provider,
    pub model: String,
    /// How hard it thinks (see [`Model::efforts`]); `None` leaves it to the model.
    pub effort: Option<String>,
    /// How to answer; the user doesn't see it.
    pub instructions: String,
    pub turns: Vec<Turn>,
    /// The files of `turns`.
    pub files: files::Files,
    /// It may look things up on the web.
    pub web: bool,
}

/// How to answer a question typed in Lamhix.
pub const ANSWER: &str = "You answer inside a small launcher window. Be brief and direct: the \
    answer first, then only what is needed to use it. Answer in the language of the question. \
    Use Markdown sparingly, and no tables.";

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    /// `None` for a GET.
    pub body: Option<String>,
}

const OPENAI: &str = "https://api.openai.com/v1";
const CLAUDE: &str = "https://api.anthropic.com/v1";
const GEMINI: &str = "https://generativelanguage.googleapis.com/v1beta";

/// Where Ollama answers: this computer, or what `OLLAMA_HOST` says, as for its own program.
fn ollama(host: Option<&str>) -> String {
    let host = host
        .map(str::trim)
        .unwrap_or_default()
        .trim_end_matches('/');
    let (scheme, rest) = host.split_once("://").unwrap_or(("http", host));
    // The address it listens on may stand for all of this computer's.
    let rest = rest.replacen("0.0.0.0", "127.0.0.1", 1);
    match rest.as_str() {
        "" => "http://127.0.0.1:11434/api".into(),
        port if port.starts_with(':') => format!("{scheme}://127.0.0.1{port}/api"),
        place if place.contains(':') || host.contains("://") => format!("{scheme}://{place}/api"),
        name => format!("{scheme}://{name}:11434/api"),
    }
}

fn ollama_here() -> String {
    ollama(std::env::var("OLLAMA_HOST").ok().as_deref())
}

/// The headers that say who asks; `secret` is a key, or the token of a sign-in.
fn headers(provider: Provider, secret: &str) -> Vec<(&'static str, String)> {
    match provider {
        Provider::ChatGpt | Provider::OpenAi => {
            vec![("authorization", format!("Bearer {secret}"))]
        }
        Provider::Claude => vec![
            ("x-api-key", secret.into()),
            ("anthropic-version", "2026-10-21".into()),
        ],
        Provider::Gemini => vec![("x-goog-api-key", secret.into())],
        Provider::ClaudeCode | Provider::Ollama => Vec::new(),
    }
}

/// Models that can hand a question they turn down to another one.
const FALLBACKS: [&str; 7] = [
    "claude-opus-5-6",
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-6",
    "claude-sonnet-5-5",
    "claude-fable-5-2",
    "claude-fable-5-1",
];

/// The request that asks; `None` for Claude Code, which is a program (see [`program`]).
pub fn request(ask: &Ask, secret: &str) -> Option<Request> {
    let mut headers = headers(ask.provider, secret);
    let role = |turn: &Turn, theirs: &'static str| if turn.mine { "user" } else { theirs };
    let messages = || -> Vec<Value> {
        let message = |turn: &Turn| {
            let content = files::content(ask.provider, turn, &ask.files);
            json!({ "role": role(turn, "assistant"), "content": content })
        };
        ask.turns.iter().map(message).collect()
    };
    let (url, body) = match ask.provider {
        Provider::ChatGpt | Provider::OpenAi => {
            let mut body = json!({
                "model": ask.model,
                "instructions": ask.instructions,
                "input": messages(),
                "store": false,
                "stream": true,
            });
            if let Some(effort) = &ask.effort {
                body["reasoning"] = json!({ "effort": effort });
            }
            if ask.web {
                body["tools"] = json!([{ "type": "web_search" }]);
            }
            (format!("{OPENAI}/responses"), body)
        }
        Provider::Claude => {
            let mut body = json!({
                "model": ask.model,
                "max_tokens": 32000,
                "system": ask.instructions,
                "messages": messages(),
                "stream": true,
            });
            if ask.web {
                // This version of it works with every model.
                let tool = json!({
                    "type": "web_search_20250305",
                    "name": "web_search",
                    "max_uses": 5,
                });
                body["tools"] = json!([tool]);
            }
            if FALLBACKS.contains(&ask.model.as_str()) {
                body["fallbacks"] = "default".into();
                headers.push(("anthropic-beta", "server-side-fallback-2026-07-01".into()));
            }
            if let Some(effort) = &ask.effort {
                body["output_config"] = json!({ "effort": effort });
            }
            (format!("{CLAUDE}/messages"), body)
        }
        Provider::Gemini => {
            let contents: Vec<Value> = ask
                .turns
                .iter()
                .map(|turn| {
                    let parts = files::content(ask.provider, turn, &ask.files);
                    json!({ "role": role(turn, "model"), "parts": parts })
                })
                .collect();
            let model = crate::web::encode(&ask.model);
            let mut body = json!({
                "systemInstruction": { "parts": [{ "text": ask.instructions }] },
                "contents": contents,
            });
            if let Some(effort) = &ask.effort {
                let level = effort.to_uppercase();
                body["generationConfig"] = json!({ "thinkingConfig": { "thinkingLevel": level } });
            }
            if ask.web {
                body["tools"] = json!([{ "google_search": {} }]);
            }
            (
                format!("{GEMINI}/models/{model}:streamGenerateContent?alt=sse"),
                body,
            )
        }
        Provider::Ollama => {
            let mut all = vec![json!({ "role": "system", "content": ask.instructions })];
            let message =
                |turn: &Turn| files::ollama_message(role(turn, "assistant"), turn, &ask.files);
            all.extend(ask.turns.iter().map(message));
            let mut body = json!({ "model": ask.model, "messages": all, "stream": true });
            if let Some(effort) = &ask.effort {
                body["think"] = effort.as_str().into();
            }
            (format!("{}/chat", ollama_here()), body)
        }
        Provider::ClaudeCode => return None,
    };
    headers.push(("content-type", "application/json".into()));
    Some(Request {
        url,
        headers,
        body: Some(body.to_string()),
    })
}

impl Provider {
    /// Whether it can look things up on the web.
    pub fn has_web(self) -> bool {
        self != Self::Ollama
    }
}

/// How to run Claude Code: its arguments, and what to write to it. It gets no tools but the
/// web search, so it can only answer, and none of the user's own set-up, which is for their
/// projects.
pub fn program(ask: &Ask) -> (Vec<String>, String) {
    let mut args: Vec<String> = [
        "--print",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--safe-mode",
        "--strict-mcp-config",
        "--no-session-persistence",
        "--tools",
        if ask.web { "WebSearch" } else { "" },
        "--system-prompt",
    ]
    .map(String::from)
    .to_vec();
    args.push(ask.instructions.clone());
    if !ask.model.is_empty() {
        args.extend(["--model".into(), ask.model.clone()]);
    }
    if let Some(effort) = &ask.effort {
        args.extend(["--effort".into(), effort.clone()]);
    }
    if ask.web {
        args.extend(["--allowedTools".into(), "WebSearch".into()]);
    }
    // It takes one text: what was said before is told in it.
    let input = match ask.turns.as_slice() {
        [only] => files::said(only, &ask.files),
        turns => {
            let said: Vec<String> = turns
                .iter()
                .map(|turn| {
                    let who = if turn.mine { "User" } else { "You" };
                    format!("{who}: {}", files::said(turn, &ask.files))
                })
                .collect();
            format!(
                "The conversation so far. Answer the last message.\n\n{}",
                said.join("\n\n")
            )
        }
    };
    match files::claude_code_message(&ask.turns, &ask.files, &input) {
        Some(message) => {
            args.extend(["--input-format".into(), "stream-json".into()]);
            (args, message)
        }
        None => (args, input),
    }
}

/// What a line of the reply says.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The model that answers, by its id.
    Model(String),
    /// More of the answer.
    Text(String),
    /// It looks something up on the web.
    Searching,
    /// Pages that the answer is from.
    Sources(Vec<Source>),
    Done,
    /// It ended here because it got too long.
    Cut,
    /// It won't come; why, for the user.
    Problem(String),
}

const REFUSED: &str = "It won't answer that.";

/// Read one line of a reply. `None` for a line that says nothing of interest.
pub fn read(provider: Provider, line: &str) -> Option<Event> {
    let line = line.trim();
    let data = match provider {
        Provider::Ollama | Provider::ClaudeCode => line,
        _ => line.strip_prefix("data:")?.trim_start(),
    };
    let value: Value = serde_json::from_str(data).ok()?;
    match provider {
        Provider::ChatGpt | Provider::OpenAi => read_openai(provider, &value),
        Provider::Claude => read_claude(&value),
        Provider::ClaudeCode => match value["type"].as_str()? {
            "stream_event" => match read_claude(&value["event"])? {
                // More may follow; "result" is the end.
                Event::Done => None,
                event => Some(event),
            },
            "result" if value["is_error"] == true => {
                Some(Event::Problem(match text_of(&value["result"]) {
                    // "Not logged in · Please run /login", which can't be done here.
                    Some(said) if said.contains("/login") => {
                        "Sign in to Claude first, in Settings › AI.".into()
                    }
                    said => said.unwrap_or_else(|| "Claude Code stopped.".into()),
                }))
            }
            "result" => Some(Event::Done),
            // Which one is behind "opus", or what Claude Code is set to.
            "system" if value["subtype"] == "init" => text_of(&value["model"]).map(Event::Model),
            _ => None,
        },
        Provider::Gemini => read_gemini(&value),
        Provider::Ollama => {
            if let Some(error) = text_of(&value["error"]) {
                return Some(Event::Problem(error));
            }
            match text_of(&value["message"]["content"]) {
                Some(text) => Some(Event::Text(text)),
                None if value["done_reason"] == "length" => Some(Event::Cut),
                None => (value["done"] == true).then_some(Event::Done),
            }
        }
    }
}

fn text_of(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(Into::into)
}

fn read_openai(provider: Provider, value: &Value) -> Option<Event> {
    match value["type"].as_str()? {
        "response.output_text.delta" | "response.refusal.delta" => {
            text_of(&value["delta"]).map(Event::Text)
        }
        "response.web_search_call.in_progress" => Some(Event::Searching),
        "response.output_text.annotation.added" => {
            let source = Source::read(&value["annotation"], "url")?;
            Some(Event::Sources(vec![source]))
        }
        "response.completed" => Some(Event::Done),
        "response.incomplete" => Some(
            match value["response"]["incomplete_details"]["reason"].as_str() {
                Some("content_filter") => Event::Problem(REFUSED.into()),
                _ => Event::Cut,
            },
        ),
        "response.failed" => Some(Event::Problem(explain(
            provider,
            0,
            &json!({ "error": value["response"]["error"] }).to_string(),
        ))),
        "error" => {
            let error = if value["error"].is_object() {
                &value["error"]
            } else {
                value
            };
            let error = json!({ "error": error });
            Some(Event::Problem(explain(provider, 0, &error.to_string())))
        }
        _ => None,
    }
}

fn read_claude(value: &Value) -> Option<Event> {
    match value["type"].as_str()? {
        "content_block_delta" if value["delta"]["type"] == "text_delta" => {
            text_of(&value["delta"]["text"]).map(Event::Text)
        }
        "content_block_start" => match value["content_block"]["type"].as_str()? {
            "server_tool_use" => Some(Event::Searching),
            // Claude Code has a search of its own.
            "tool_use" if value["content_block"]["name"] == "WebSearch" => Some(Event::Searching),
            _ => None,
        },
        "content_block_delta" if value["delta"]["type"] == "citations_delta" => {
            let source = Source::read(&value["delta"]["citation"], "url")?;
            Some(Event::Sources(vec![source]))
        }
        "message_delta" => match value["delta"]["stop_reason"].as_str()? {
            "refusal" => Some(Event::Problem(REFUSED.into())),
            "max_tokens" | "model_context_window_exceeded" | "pause_turn" => Some(Event::Cut),
            _ => None,
        },
        "message_stop" => Some(Event::Done),
        "error" => Some(Event::Problem(explain(
            Provider::Claude,
            0,
            &value.to_string(),
        ))),
        _ => None,
    }
}

fn read_gemini(value: &Value) -> Option<Event> {
    if value["error"].is_object() {
        return Some(Event::Problem(explain(
            Provider::Gemini,
            0,
            &value.to_string(),
        )));
    }
    if value["promptFeedback"]["blockReason"].is_string() {
        return Some(Event::Problem(REFUSED.into()));
    }
    let candidate = &value["candidates"][0];
    let text: String = candidate["content"]["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["thought"] != true)
        .filter_map(|part| part["text"].as_str())
        .collect();
    if !text.is_empty() {
        // The last piece says why it ended too: see [`ends`].
        return Some(Event::Text(text));
    }
    gemini_end(candidate)
}

/// The pages Gemini's answer is from, which come beside its text.
fn gemini_sources(candidate: &Value) -> Vec<Source> {
    let chunks = candidate["groundingMetadata"]["groundingChunks"].as_array();
    let pages = chunks.into_iter().flatten();
    pages
        .filter_map(|chunk| Source::read(&chunk["web"], "uri"))
        .collect()
}

fn gemini_end(candidate: &Value) -> Option<Event> {
    Some(match candidate["finishReason"].as_str()? {
        "STOP" => Event::Done,
        "MAX_TOKENS" => Event::Cut,
        _ => Event::Problem(REFUSED.into()),
    })
}

/// The pages named in a line that [`read`] took something else from.
pub fn sources(provider: Provider, line: &str) -> Vec<Source> {
    if provider != Provider::Gemini || !line.contains("groundingChunks") {
        return Vec::new();
    }
    let data = line.trim().strip_prefix("data:").unwrap_or_default();
    let value: Value = serde_json::from_str(data).unwrap_or_default();
    gemini_sources(&value["candidates"][0])
}

/// Take the list of pages off the end of an answer, as Claude Code writes one.
pub fn take_sources(answer: &str) -> (&str, Vec<Source>) {
    let none = || (answer, Vec::new());
    let is_title = |line: &str| {
        let bare = line.trim_matches(|c: char| !c.is_alphanumeric());
        bare.eq_ignore_ascii_case("sources")
    };
    let Some(at) = answer.lines().rev().position(is_title) else {
        return none();
    };
    let count = answer.lines().count();
    let mut sources: Vec<Source> = Vec::new();
    for line in answer.lines().skip(count - at) {
        let line = line.trim().trim_start_matches(['-', '*', '•', ' ']);
        if line.is_empty() {
            continue;
        }
        let link = line
            .strip_prefix('[')
            .and_then(|link| link.split_once("]("))
            .and_then(|(title, url)| Some((title, url.strip_suffix(')')?)));
        match link {
            Some((title, url)) if url.starts_with("http") => sources.push(Source {
                title: title.into(),
                url: url.into(),
            }),
            // More than a list of links: it stays.
            _ => return none(),
        }
    }
    if sources.is_empty() {
        return none();
    }
    let title = answer.lines().nth(count - at - 1).expect("the title");
    let start = title.as_ptr() as usize - answer.as_ptr() as usize;
    (answer[..start].trim_end(), sources)
}

/// How the reply ends, when the line that [`read`] took text from says that too.
pub fn ends(provider: Provider, line: &str) -> Option<Event> {
    let value = |text: &str| serde_json::from_str::<Value>(text).ok();
    match provider {
        Provider::Gemini => {
            let value = value(line.trim().strip_prefix("data:")?)?;
            gemini_end(&value["candidates"][0])
        }
        Provider::Ollama => {
            let value = value(line)?;
            (value["done"] == true).then_some(Event::Done)
        }
        _ => None,
    }
}

/// Why a request was turned down, in words for the user. `status` is 0 when the problem
/// came in the middle of a reply.
pub fn explain(provider: Provider, status: u16, body: &str) -> String {
    let title = provider.title();
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    // Gemini may put it in a list; ChatGPT may say only {"detail": …}; Ollama a plain text.
    let body = body.get(0).unwrap_or(&body);
    let error = &body["error"];
    let code = [&error["code"], &error["type"], &error["status"]]
        .into_iter()
        .find_map(Value::as_str)
        .unwrap_or_default();
    match code {
        "subscription_sharing_usage_limit_exceeded" => {
            return "Your ChatGPT plan has no more for Lamhix now. See ChatGPT › Settings › Usage."
                .into();
        }
        "subscription_sharing_user_not_eligible" => {
            return "This ChatGPT account can't be used here. It takes Plus or Pro.".into();
        }
        _ => {}
    }
    let said = [&error["message"], &body["detail"], error]
        .into_iter()
        .find_map(text_of);
    let bad_key = status == 401
        || code == "authentication_error"
        || said
            .as_deref()
            .is_some_and(|said| said.contains("API key not valid"));
    if bad_key {
        return match provider {
            Provider::ChatGpt => "Sign in to ChatGPT again, in Settings › AI.".into(),
            _ => format!("{title} doesn't take this key. Put another in Settings › AI."),
        };
    }
    match (status, said) {
        (429, _) => format!("{title} says it's too much for now. Try again in a while."),
        (500.., _) => format!("{title} has a problem now. Try again in a while."),
        (_, Some(said)) => said,
        (0, None) => format!("{title} stopped answering."),
        (_, None) => format!("{title} answered with error {status}."),
    }
}

/// A model to pick in the settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Model {
    pub id: String,
    pub title: String,
    /// How hard it can be told to think, the least first. Empty where it can't be told.
    pub efforts: Vec<String>,
}

const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// What an effort is called.
pub fn effort_name(effort: &str) -> &str {
    match effort {
        "minimal" => "Minimal",
        "low" => "Low",
        "medium" => "Medium",
        "high" => "High",
        "xhigh" => "Extra high",
        "max" => "Max",
        other => other,
    }
}

/// A model's id as people write it: "claude-opus-5-6" is "Opus 5.6".
pub fn model_name(id: &str) -> String {
    let bare = id.split('[').next().unwrap_or(id);
    let known = ["claude-", "gpt-", "gemini-"];
    if !known.iter().any(|start| bare.starts_with(start)) {
        return bare.into();
    }
    let mut name = String::new();
    let mut after_number = false;
    for part in bare.trim_start_matches("claude-").split('-') {
        let number = part.starts_with(|c: char| c.is_ascii_digit());
        // The day it came out.
        if number && part.len() >= 6 {
            continue;
        }
        if !name.is_empty() {
            name.push(match (after_number, number) {
                (true, true) => '.',
                (false, true) if name == "GPT" => '-',
                _ => ' ',
            });
        }
        match part {
            "gpt" => name.push_str("GPT"),
            _ => {
                let mut letters = part.chars();
                name.extend(letters.next().map(|first| first.to_ascii_uppercase()));
                name.push_str(letters.as_str());
            }
        }
        after_number = number;
    }
    name
}

/// The efforts of a model whose maker's list doesn't tell them.
fn usual_efforts(id: &str) -> Vec<String> {
    let version = |rest: &str| -> u32 {
        let digits = rest.split(|c: char| !c.is_ascii_digit()).next();
        digits.and_then(|digits| digits.parse().ok()).unwrap_or(0)
    };
    let some: &[&str] = if id.starts_with("gpt-oss") {
        &EFFORTS[..3]
    } else if let Some(rest) = id.strip_prefix("gpt-") {
        let one = id.contains("chat") || id.contains("-pro");
        if version(rest) >= 5 && !one {
            &EFFORTS[..3]
        } else {
            &[]
        }
    } else if let Some(rest) = id.strip_prefix("gemini-") {
        match rest {
            _ if rest.starts_with("3-pro") => &["low", "high"],
            _ if rest.starts_with(['1', '2']) => &[],
            _ => &EFFORTS[..3],
        }
    } else {
        &[]
    };
    some.iter().map(|effort| effort.to_string()).collect()
}

/// The request that lists the models; `None` when they are known already.
pub fn models_request(provider: Provider, secret: &str) -> Option<Request> {
    let url = match provider {
        Provider::ChatGpt | Provider::OpenAi => format!("{OPENAI}/models"),
        Provider::Claude => format!("{CLAUDE}/models?limit=100"),
        Provider::Gemini => format!("{GEMINI}/models?pageSize=200"),
        Provider::Ollama => format!("{}/tags", ollama_here()),
        Provider::ClaudeCode => return None,
    };
    Some(Request {
        url,
        headers: headers(provider, secret),
        body: None,
    })
}

/// The models in the reply to [`models_request`]: those that answer in text.
pub fn models(provider: Provider, body: &str) -> Vec<Model> {
    let body: Value = serde_json::from_str(body).unwrap_or_default();
    let model = |id: &Value, title: &Value| {
        let id = text_of(id)?;
        let title = text_of(title).unwrap_or_else(|| model_name(&id));
        let efforts = usual_efforts(id.trim_start_matches("models/"));
        Some(Model { id, title, efforts })
    };
    let list = |name: &str| body[name].as_array().cloned().unwrap_or_default();
    // Those that speak, draw or listen say so in their names.
    let writes = |model: &Model| {
        ![
            "audio", "embed", "image", "instruct", "live", "realtime", "robotics", "search",
            "speech",
        ]
        .iter()
        .chain(&["transcribe", "tts", "computer", "banana", "moderation"])
        .any(|other| model.id.contains(other))
    };
    match provider {
        // It knows the newest of each, and lowers an effort that one doesn't have.
        Provider::ClaudeCode => [
            ("", "As in Claude Code"),
            ("fable", "Fable"),
            ("opus", "Opus"),
            ("sonnet", "Sonnet"),
            ("haiku", "Haiku"),
        ]
        .map(|(id, title)| Model {
            id: id.into(),
            title: title.into(),
            efforts: EFFORTS.map(Into::into).to_vec(),
        })
        .into(),
        Provider::ChatGpt => list("models")
            .iter()
            .filter(|entry| entry["visibility"] == "list")
            .filter_map(|entry| {
                let mut model = model(&entry["slug"], &entry["display_name"])?;
                if let Some(levels) = entry["supported_reasoning_levels"].as_array() {
                    let names = levels.iter().filter_map(|level| text_of(&level["effort"]));
                    model.efforts = names.filter(|name| name != "none").collect();
                }
                Some(model)
            })
            .collect(),
        Provider::OpenAi => {
            let mut all = list("data");
            all.sort_by_key(|entry| std::cmp::Reverse(entry["created"].as_i64()));
            all.iter()
                .filter_map(|entry| model(&entry["id"], &Value::Null))
                .filter(|model| model.id.starts_with("gpt-") && writes(model))
                .collect()
        }
        Provider::Claude => list("data")
            .iter()
            .filter_map(|entry| {
                let mut model = model(&entry["id"], &entry["display_name"])?;
                let can = &entry["capabilities"]["effort"];
                let has = |effort: &&&str| can[**effort]["supported"] == true;
                model.efforts = EFFORTS.iter().filter(has).map(|e| e.to_string()).collect();
                Some(model)
            })
            .collect(),
        Provider::Gemini => list("models")
            .iter()
            .filter(|entry| {
                let can = entry["supportedGenerationMethods"].as_array();
                can.is_some_and(|can| can.iter().any(|way| way == "generateContent"))
            })
            .filter_map(|entry| {
                let mut model = model(&entry["name"], &entry["displayName"])?;
                model.id = model.id.trim_start_matches("models/").into();
                Some(model)
            })
            .filter(|model| model.id.starts_with("gemini-") && writes(model))
            .collect(),
        Provider::Ollama => list("models")
            .iter()
            .filter_map(|entry| model(&entry["name"], &Value::Null))
            .filter(writes)
            .collect(),
    }
}

#[cfg(test)]
mod tests;
