pub mod attach;
mod claude_code;
pub mod sign_in;
pub mod wire;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, AppContext as _, AsyncApp, Global, Task};
use lamhix_core::ai::sign_in::Account;
use lamhix_core::ai::{Access, Ask, Choice, Event, Model, Provider, Turn, model_name, smallest};

use crate::secrets;

const ACCOUNT: &str = "ai-chatgpt";

#[derive(Default)]
struct Ai {
    keys: HashMap<Provider, Option<String>>,
    models: HashMap<Provider, Vec<Model>>,
    claude_code_uses: Option<String>,
}
impl Global for Ai {}

pub fn claude_code_uses(model: String, cx: &mut App) {
    cx.default_global::<Ai>().claude_code_uses = Some(model);
}

pub fn chosen_model(choice: &Choice, cx: &App) -> String {
    let (provider, picked) = (choice.provider, choice.model.as_deref());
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
        Provider::ClaudeCode => "ai-claude-code",
        Provider::Ollama => "ai-ollama",
    }
}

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

#[derive(Debug, Clone, PartialEq)]
pub enum Ready {
    Yes(Option<String>),
    No,
    Missing,
    Installing,
}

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

pub struct SigningIn(Arc<AtomicBool>);

impl Drop for SigningIn {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub fn install_claude_code(cx: &mut App) -> Task<Result<(), String>> {
    cx.set_global(Installing(true));
    let (sender, done) = async_channel::bounded(1);
    std::thread::spawn(move || {
        let _ = sender.send_blocking(claude_code::install());
    });
    let (tell, told) = async_channel::bounded(1);
    cx.spawn(async move |cx| {
        let done = done.recv().await.unwrap_or_else(|err| Err(err.to_string()));
        cx.update(|cx| cx.set_global(Installing(false)));
        let _ = tell.send(done).await;
    })
    .detach();
    cx.spawn(async move |_| told.recv().await.unwrap_or(Ok(())))
}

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
    if provider != Provider::Ollama && !models.is_empty() {
        cx.update(|cx| {
            let ai = cx.default_global::<Ai>();
            ai.models.insert(provider, models.clone())
        });
    }
    Ok(models)
}

pub fn all_models(cx: &App) -> Task<Vec<(Provider, Vec<Model>)>> {
    let now = crate::config::get(cx).ai_provider();
    let mut providers = crate::config::get(cx).ais();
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

pub fn efforts(provider: Provider, model: &str, cx: &App) -> Vec<String> {
    let known = cx
        .try_global::<Ai>()
        .and_then(|ai| ai.models.get(&provider));
    let known = known.and_then(|models| models.iter().find(|one| one.id == model));
    known.map_or_else(Vec::new, |model| model.efforts.clone())
}

pub fn usual(cx: &App) -> Option<Choice> {
    let settings = crate::config::get(cx);
    let provider = settings.ai_provider()?;
    Some(Choice {
        provider,
        model: settings.ai_models.get(provider.id()).cloned(),
        effort: settings.ai_efforts.get(provider.id()).cloned(),
    })
}

pub fn set_usual(choice: &Choice, cx: &mut App) -> anyhow::Result<()> {
    use lamhix_core::preferences as prefs;
    let id = choice.provider.id();
    crate::config::change(cx, |doc| {
        prefs::choose_model(doc, choice);
        match &choice.effort {
            Some(effort) => prefs::set_entry(doc, "ai_efforts", None, id, effort),
            None => prefs::remove_entry(doc, "ai_efforts", id),
        }
    })
}

pub fn for_steps(listed: &[Model], cx: &App) -> Option<Choice> {
    let settings = crate::config::get(cx);
    if let Some(theirs) = settings.ai_for_steps() {
        return Some(theirs);
    }
    let provider = settings.ai_provider()?;
    let small = provider.small_model().map(String::from);
    let model = small
        .or_else(|| smallest(listed).map(|model| model.id.clone()))
        .or_else(|| settings.ai_models.get(provider.id()).cloned());
    Some(Choice {
        provider,
        model,
        effort: None,
    })
}

const ONLY_JSON: &str = "Answer with the JSON object that is asked for and nothing else.";

pub fn answer(instructions: String, question: String, cx: &App) -> Task<Result<String, String>> {
    let settings = crate::config::get(cx);
    let theirs = settings.ai_for_steps();
    let provider = theirs.as_ref().map(|choice| choice.provider);
    let provider = provider.or(settings.ai_provider());
    cx.spawn(async move |cx| {
        let provider = provider.ok_or("Choose an AI first, in Settings › AI.")?;
        let (instructions, question) = match provider {
            Provider::ClaudeCode => (ONLY_JSON.into(), format!("{instructions}\n\n{question}")),
            _ => (instructions, question),
        };
        let listed = match provider.small_model().is_some() || theirs.is_some() {
            true => Vec::new(),
            false => list_models(provider, cx).await?,
        };
        let answer = cx.update(|cx| {
            let turns = vec![Turn::mine(question)];
            ask(instructions, turns, for_steps(&listed, cx), false, cx)
        });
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
