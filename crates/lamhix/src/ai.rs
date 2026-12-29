//! The AI the user chose: its key or sign-in, its models, and asking it.
//!
//! What to say to each provider is in `lamhix_core::ai`; nothing is sent until the user
//! asks something.

pub mod attach;
mod claude_code;
pub mod sign_in;
pub mod wire;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, AppContext as _, AsyncApp, Global, Task};
use lamhix_core::ai::sign_in::Account;
use lamhix_core::ai::{Access, Ask, Choice, Event, Model, Provider, Turn, model_name};

use crate::secrets;

const ACCOUNT: &str = "ai-chatgpt";

#[derive(Default)]
struct Ai {
    /// Keys read so far; `None` for a provider that has none.
    keys: HashMap<Provider, Option<String>>,
    models: HashMap<Provider, Vec<Model>>,
    /// What Claude Code answers with while no model is picked, once it said so.
    claude_code_uses: Option<String>,
}
impl Global for Ai {}

/// Claude Code told which model it is set to.
pub fn claude_code_uses(model: String, cx: &mut App) {
    cx.default_global::<Ai>().claude_code_uses = Some(model);
}

/// The model that answers for `provider`, as shown; empty where it isn't known yet.
pub fn model_shown(provider: Provider, cx: &App) -> String {
    let picked = crate::config::get(cx).ai_models.get(provider.id());
    shown(provider, picked.map(String::as_str), cx)
}

/// The model of `choice`, as shown.
pub fn chosen_model(choice: &Choice, cx: &App) -> String {
    shown(choice.provider, choice.model.as_deref(), cx)
}

fn shown(provider: Provider, picked: Option<&str>, cx: &App) -> String {
    let ai = cx.try_global::<Ai>();
    let known = ai.and_then(|ai| ai.models.get(&provider));
    let id = match picked.or(provider.default_model()) {
        Some("") => match ai.and_then(|ai| ai.claude_code_uses.as_deref()) {
            Some(id) => id,
            None => return String::new(),
        },
        Some(id) => id,
        None => match known.and_then(|models| models.first()) {
            Some(model) => &model.id,
            None => return String::new(),
        },
    };
    let title = known.and_then(|models| models.iter().find(|model| model.id == id));
    title.map_or_else(|| model_name(id), |model| model.title.clone())
}

fn entry(provider: Provider) -> &'static str {
    match provider {
        Provider::OpenAi => "ai-openai",
        Provider::Claude => "ai-claude",
        Provider::Gemini => "ai-gemini",
        Provider::ChatGpt => ACCOUNT,
        // They need none.
        Provider::ClaudeCode => "ai-claude-code",
        Provider::Ollama => "ai-ollama",
    }
}

/// The key of `provider`, from the system's store the first time.
async fn key(provider: Provider, cx: &mut AsyncApp) -> Option<String> {
    let known = cx.update(|cx| cx.default_global::<Ai>().keys.get(&provider).cloned());
    if let Some(key) = known {
        return key;
    }
    let read = cx.update(|cx| secrets::read(entry(provider), cx));
    let key = read.await.filter(|key| !key.is_empty());
    cx.update(|cx| cx.default_global::<Ai>().keys.insert(provider, key.clone()));
    key
}

/// The ChatGPT account, from the system's store the first time.
async fn account(cx: &mut AsyncApp) -> Account {
    if let Some(account) = sign_in::current() {
        return account;
    }
    let read = cx.update(|cx| secrets::read(ACCOUNT, cx));
    let kept = read.await.and_then(|text| Account::from_text(&text));
    let account = kept.unwrap_or_default();
    sign_in::set(account.clone());
    account
}

/// What to show who is asking: a key, or an access token that works now.
async fn secret(provider: Provider, cx: &mut AsyncApp) -> Result<String, String> {
    match provider.access() {
        Access::Program(_) => Ok(String::new()),
        Access::Key(_) => key(provider, cx).await.ok_or_else(|| {
            let title = provider.title();
            format!("{title} needs a key first: Settings › AI.")
        }),
        Access::SignIn => {
            account(cx).await;
            let token = cx.background_spawn(async { sign_in::token() });
            let (token, renewed) = token.await?;
            if let Some(account) = renewed {
                let kept = cx.update(|cx| secrets::write(ACCOUNT, account.to_text(), cx));
                if let Err(err) = kept.await {
                    log::error!("could not keep the sign-in: {err:#}");
                }
            }
            Ok(token)
        }
    }
}

/// Whether `provider` is ready to be asked, and who with: an account, or nothing to say.
#[derive(Debug, Clone, PartialEq)]
pub enum Ready {
    Yes(Option<String>),
    /// No key yet, or not signed in.
    No,
    /// Its program isn't here.
    Missing,
    /// Its program is being installed.
    Installing,
}

/// Whether Claude Code is being installed, which goes on while the settings are closed.
#[derive(Default)]
pub struct Installing(bool);
impl Global for Installing {}

pub fn ready(provider: Provider, cx: &App) -> Task<Ready> {
    cx.spawn(async move |cx| match provider.access() {
        Access::SignIn => {
            let account = account(cx).await;
            match account.signed_in() {
                true => Ready::Yes(Some(account.email)),
                false => Ready::No,
            }
        }
        Access::Key(_) => match key(provider, cx).await {
            Some(_) => Ready::Yes(None),
            None => Ready::No,
        },
        Access::Program(_) if provider == Provider::ClaudeCode => {
            if cx.update(|cx| cx.try_global::<Installing>().is_some_and(|now| now.0)) {
                return Ready::Installing;
            }
            let account = cx.background_spawn(async {
                claude_code::find().map(|program| claude_code::account(&program))
            });
            match account.await {
                None => Ready::Missing,
                Some(Ok(who)) => Ready::Yes(who),
                Some(Err(())) => Ready::No,
            }
        }
        Access::Program(_) => {
            let models = cx.background_spawn(async move { wire::models(provider, "") });
            match models.await {
                Ok(_) => Ready::Yes(None),
                Err(_) => Ready::Missing,
            }
        }
    })
}

/// Keep `key` for `provider`, once it has shown that it works; an empty one removes it.
pub fn set_key(provider: Provider, new: String, cx: &App) -> Task<Result<(), String>> {
    cx.spawn(async move |cx| {
        if new.is_empty() {
            cx.update(|cx| secrets::remove(entry(provider), cx)).await;
            cx.update(|cx| {
                let ai = cx.default_global::<Ai>();
                ai.keys.insert(provider, None);
                ai.models.remove(&provider);
            });
            return Ok(());
        }
        let tried = new.clone();
        let models = cx.background_spawn(async move { wire::models(provider, &tried) });
        let models = models.await?;
        let kept = cx.update(|cx| secrets::write(entry(provider), new.clone(), cx));
        kept.await
            .map_err(|err| format!("Could not keep it: {err:#}"))?;
        cx.update(|cx| {
            let ai = cx.default_global::<Ai>();
            ai.keys.insert(provider, Some(new));
            ai.models.insert(provider, models);
        });
        log::info!("{} has a key", provider.id());
        Ok(())
    })
}

/// A sign-in under way; dropping it ends the wait.
pub struct SigningIn(Arc<AtomicBool>);

impl Drop for SigningIn {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Install the program of Claude Code. `Installing` tells when it begins and ends.
pub fn install_claude_code(cx: &mut App) -> Task<Result<(), String>> {
    cx.set_global(Installing(true));
    let (sender, done) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.send_blocking(claude_code::install());
    });
    let (tell, told) = async_channel::bounded(1);
    // On its own, so that it is known to be over whoever still waits.
    cx.spawn(async move |cx| {
        let done = done.recv().await.unwrap_or_else(|err| Err(err.to_string()));
        cx.update(|cx| cx.set_global(Installing(false)));
        let _ = tell.send(done).await;
    })
    .detach();
    cx.spawn(async move |_| told.recv().await.unwrap_or(Ok(())))
}

/// Sign in to `provider` in the browser.
pub fn sign_in(provider: Provider, cx: &App) -> (SigningIn, Task<Result<(), String>>) {
    let cancelled = Arc::new(AtomicBool::new(false));
    let ours = cancelled.clone();
    let task = cx.spawn(async move |cx| {
        if provider == Provider::ClaudeCode {
            let (sender, done) = async_channel::bounded(1);
            std::thread::spawn(move || {
                let _ = sender.send_blocking(claude_code::sign_in(&ours));
            });
            return done.recv().await.map_err(|err| err.to_string())?;
        }
        let before = account(cx).await;
        let (sender, done) = async_channel::bounded(1);
        // It waits for the user: on a thread of its own, not one that others need.
        std::thread::spawn(move || {
            let _ = sender.send_blocking(sign_in::sign_in(before, &ours));
        });
        let account = done.recv().await.map_err(|err| err.to_string())?;
        let account = account.map_err(|err| {
            log::warn!("not signed in: {err:#}");
            err.to_string()
        })?;
        let kept = cx.update(|cx| secrets::write(ACCOUNT, account.to_text(), cx));
        kept.await
            .map_err(|err| format!("Could not keep the sign-in: {err:#}"))?;
        sign_in::set(account);
        cx.update(|cx| cx.default_global::<Ai>().models.remove(&Provider::ChatGpt));
        log::info!("signed in to ChatGPT");
        Ok(())
    });
    (SigningIn(cancelled), task)
}

pub fn sign_out(cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        let account = account(cx).await;
        let over = account.clone();
        cx.background_spawn(async move {
            if let Err(err) = sign_in::revoke(&over) {
                log::warn!("ChatGPT was not told of the sign-out: {err:#}");
            }
        })
        .detach();
        let left = account.signed_out();
        let kept = cx.update(|cx| secrets::write(ACCOUNT, left.to_text(), cx));
        if kept.await.is_err() {
            cx.update(|cx| secrets::remove(ACCOUNT, cx)).await;
        }
        sign_in::set(left);
        cx.update(|cx| cx.default_global::<Ai>().models.remove(&Provider::ChatGpt));
    })
}

/// The models of `provider`, asked for once.
pub fn models(provider: Provider, cx: &App) -> Task<Result<Vec<Model>, String>> {
    cx.spawn(async move |cx| list_models(provider, cx).await)
}

async fn list_models(provider: Provider, cx: &mut AsyncApp) -> Result<Vec<Model>, String> {
    let known = cx.update(|cx| cx.default_global::<Ai>().models.get(&provider).cloned());
    if let Some(models) = known {
        return Ok(models);
    }
    let secret = secret(provider, cx).await?;
    let models = cx.background_spawn(async move { wire::models(provider, &secret) });
    let models = models.await?;
    // Ollama's change as they are pulled and removed.
    if provider != Provider::Ollama && !models.is_empty() {
        cx.update(|cx| {
            let ai = cx.default_global::<Ai>();
            ai.models.insert(provider, models.clone())
        });
    }
    Ok(models)
}

/// Every model there is to choose from now: those of the providers that have a key, a
/// sign-in or a program here. The one that answers now comes first.
pub fn all_models(cx: &App) -> Task<Vec<(Provider, Vec<Model>)>> {
    let now = crate::config::get(cx).ai_provider();
    let mut providers = Provider::ALL.to_vec();
    providers.sort_by_key(|provider| Some(*provider) != now);
    let asked: Vec<_> = providers
        .into_iter()
        .map(|provider| {
            cx.spawn(async move |cx| {
                let program = cx.background_spawn(async { claude_code::find().is_some() });
                if provider == Provider::ClaudeCode && !program.await {
                    return None;
                }
                let models = list_models(provider, cx).await.ok()?;
                (!models.is_empty()).then_some((provider, models))
            })
        })
        .collect();
    cx.spawn(async move |_| {
        let mut all = Vec::new();
        for models in asked {
            all.extend(models.await);
        }
        all
    })
}

/// The efforts of a model that was listed before.
pub fn efforts(provider: Provider, model: &str, cx: &App) -> Vec<String> {
    let known = cx
        .try_global::<Ai>()
        .and_then(|ai| ai.models.get(&provider));
    let known = known.and_then(|models| models.iter().find(|one| one.id == model));
    known.map_or_else(Vec::new, |model| model.efforts.clone())
}

/// Who answers unless told otherwise.
pub fn usual(cx: &App) -> Option<Choice> {
    let settings = crate::config::get(cx);
    let provider = settings.ai_provider()?;
    Some(Choice {
        provider,
        model: settings.ai_models.get(provider.id()).cloned(),
        effort: settings.ai_efforts.get(provider.id()).cloned(),
    })
}

/// From now on `choice` answers.
pub fn set_usual(choice: &Choice, cx: &mut App) -> anyhow::Result<()> {
    use lamhix_core::preferences as prefs;
    let id = choice.provider.id();
    crate::config::change(cx, |doc| {
        prefs::set_str(doc, "ai", id);
        match choice.model.as_deref().filter(|model| !model.is_empty()) {
            Some(model) => prefs::set_entry(doc, "ai_models", None, id, model),
            None => prefs::remove_entry(doc, "ai_models", id),
        }
        match &choice.effort {
            Some(effort) => prefs::set_entry(doc, "ai_efforts", None, id, effort),
            None => prefs::remove_entry(doc, "ai_efforts", id),
        }
    })
}

/// The whole answer to one small question of Lamhix itself.
pub fn answer(instructions: String, question: String, cx: &App) -> Task<Result<String, String>> {
    // No need to think as hard as about a question of the user's.
    let choice = usual(cx).map(|usual| Choice {
        effort: None,
        ..usual
    });
    let answer = ask(instructions, vec![Turn::mine(question)], choice, false, cx);
    cx.spawn(async move |_| {
        let answer = answer.await?;
        let mut text = String::new();
        loop {
            match answer.events.recv().await {
                Ok(Event::Text(more)) => text.push_str(&more),
                Ok(Event::Problem(problem)) => return Err(problem),
                Ok(Event::Done | Event::Cut) | Err(_) => return Ok(text),
                Ok(_) => {}
            }
        }
    })
}

/// Ask `choice`, or the usual one. `turns` ends with what is asked now.
pub fn ask(
    instructions: String,
    turns: Vec<Turn>,
    choice: Option<Choice>,
    web: bool,
    cx: &App,
) -> Task<Result<wire::Answer, String>> {
    let choice = choice.or_else(|| usual(cx));
    cx.spawn(async move |cx| {
        let Choice {
            provider,
            model: chosen,
            effort,
        } = choice.ok_or("Choose an AI first, in Settings › AI.")?;
        let told = turns.clone();
        let files = cx.background_spawn(async move { attach::read(&told) });
        let files = files.await?;
        if let Some(problem) = lamhix_core::ai::files::problem(provider, &files) {
            return Err(problem.into());
        }
        let model = match chosen.or(provider.default_model().map(Into::into)) {
            Some(model) => model,
            None => match list_models(provider, cx).await?.into_iter().next() {
                Some(model) => model.id,
                None if provider == Provider::Ollama => {
                    return Err("Ollama has no models yet. Get one with: ollama pull".into());
                }
                None => return Err(format!("{} offers no models here.", provider.title())),
            },
        };
        let secret = secret(provider, cx).await?;
        // Not every model can be told, and one turns down what it doesn't know.
        let effort = match effort {
            Some(effort) => {
                let models = list_models(provider, cx).await.unwrap_or_default();
                let model = models.into_iter().find(|one| one.id == model);
                model.and_then(|model| model.efforts.into_iter().find(|one| *one == effort))
            }
            None => None,
        };
        let told = effort.as_deref().unwrap_or("its own effort");
        log::info!("asking {} ({model}, {told})", provider.id());
        let ask = Ask {
            provider,
            model,
            effort,
            instructions,
            turns,
            files,
            web: web && provider.has_web(),
        };
        Ok(wire::send(ask, secret))
    })
}
