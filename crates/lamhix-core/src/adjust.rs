use serde::Deserialize;
use serde_json::Value;

use crate::ai::{Choice, Model, Provider};
use crate::apps::AppEntry;
use crate::items::{Action, Item};
use crate::lang::fold;
use crate::placement::OWN;
use crate::plugins::Plugin;
use crate::preferences::{self as prefs, Document, FIELDS, Field, Kind};
use crate::shortcuts::THEN;
use crate::undo::Difference;

#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    pub title: String,
    pub note: String,
    pub parts: Vec<Difference>,
    pub more: Option<More>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum More {
    StartAtLogin(bool),
    Install(String),
    Remove(String),
}

pub fn holds_key(text: &str) -> bool {
    text.split(|c: char| c.is_whitespace() || "\"'=:,".contains(c))
        .any(|word| word.len() >= 20 && ["sk-", "AIza", "AQ."].iter().any(|k| word.starts_with(k)))
}

pub const KEY: &str = "Keys are never sent to an AI. Put it in by hand, in Settings › AI";

const PRIMARY: &str = if cfg!(target_os = "macos") {
    "Cmd, Ctrl, Option and Shift"
} else {
    "Ctrl, Alt, Shift and Super (the Windows key)"
};

fn values(field: &Field) -> String {
    let listed = |options: prefs::Options| {
        let options = options().into_iter();
        let options = options.map(|(value, label)| format!("{value:?} ({label})"));
        options.collect::<Vec<_>>().join(", ")
    };
    match field.kind {
        Kind::Toggle { .. } => "true or false".into(),
        Kind::Choice { options, .. } | Kind::Number { options } => {
            format!("one of {}", listed(options))
        }
        Kind::Several { options } => format!("a list, empty for none, of {}", listed(options)),
        Kind::Held => {
            let keys = crate::gesture::KEYS.map(|(key, _)| key);
            format!(
                "one or more of {} with + between, \"\" for off",
                keys.join(", ")
            )
        }
        Kind::Level => {
            let (least, most) = match field.key {
                "open_across" => ("left", "right"),
                _ => ("bottom", "top"),
            };
            format!(
                "a number from 0 ({least}) over 50 (middle) to 100 ({most}), \"\" for the usual place"
            )
        }
        Kind::Hotkey { .. } => "keys".into(),
    }
}

pub fn guide(doc: &Document, starts_at_login: bool) -> String {
    let settings = FIELDS.iter().map(|field| {
        let now = match field.key {
            START_AT_LOGIN => starts_at_login.to_string(),
            _ => prefs::current(doc, field),
        };
        format!(
            "  - {:?}: {}. {} Now {now:?}. To: {}",
            field.key,
            field.label,
            field.help,
            values(field)
        )
    });
    let settings: Vec<String> = settings.collect();
    format!(
        r#"- {{"setting": "...", "to": ...}}: an option of Lamhix itself, one of
{}
- {{"hotkey": "...", "to": "keys"}}: the hotkey that opens or runs one thing from any app. "hotkey" is the name of an app, a command or a place for windows, or the keys it has now. Two steps are written "Ctrl+Alt+W then S". To take all hotkeys away it is "all"
- {{"short_name_of": "...", "to": "vs"}}: a short word that finds that thing first
- {{"never_send_from": "an app", "to": true or false}}: whether copies made in it are kept from the user's other computers
- {{"snippet": "its name", "to": "the text"}}: text they paste often
- {{"alias": "its name", "to": "a web address, file or folder"}}
- {{"ai_command": "its name", "to": "what the AI does with a selected text"}}
- {{"save_place": "its name", "to": "x y width height"}}: a place for windows to use later, in percent of the screen
- {{"model": "a model of the AI that answers questions"}} or {{"effort": "low, medium, high, xhigh or max"}}: how it answers
- {{"extension": "its name", "to": true or false}}: add or remove an extension. One you don't know may still be in the store: write its name as they did

Where Lamhix opens has two numbers: at the top in the middle is "open_at" 100 and "open_across" 50, two steps.

In these, "to": "" takes the thing away. Keys are written like "Ctrl+Shift+K", with {PRIMARY}, and then a letter, a digit, F1 to F24, Space, Enter, Tab, Backspace, Up, Down, Left or Right. In two steps: "Ctrl+K{THEN}V". People also spell keys by their sound: "الت في" is Alt+V, "كنترول شفت سي" is Ctrl+Shift+C, "الت و تو" is Alt+2. A key for an AI, and connecting another computer, are only done by hand in the settings: say so."#,
        settings.join("\n"),
    )
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Wanted {
    setting: Option<String>,
    hotkey: Option<String>,
    short_name_of: Option<String>,
    never_send_from: Option<String>,
    snippet: Option<String>,
    alias: Option<String>,
    ai_command: Option<String>,
    save_place: Option<String>,
    model: Option<String>,
    effort: Option<String>,
    extension: Option<String>,
    to: Value,
}

type CheckKeys<'a> = dyn Fn(&str, Option<&str>, &Document) -> Result<Option<String>, String> + 'a;

pub struct Here<'a> {
    pub apps: &'a [AppEntry],
    pub find: &'a mut dyn FnMut(&str) -> Vec<Item>,
    pub title: &'a dyn Fn(&str) -> String,
    pub check_keys: &'a CheckKeys<'a>,
    pub models: &'a [(Provider, Vec<Model>)],
    pub installed: &'a [Plugin],
    pub starts_at_login: bool,
}

const START_AT_LOGIN: &str = "@autostart";

pub fn apply(wanted: &Wanted, doc: &mut Document, here: &mut Here) -> Result<Change, String> {
    let before = doc.clone();
    match wanted.apply(doc, here) {
        Ok(mut change) => {
            change.parts = prefs::differences(&before, doc);
            match change.parts.is_empty() && change.more.is_none() {
                true => Err(format!("{} already", change.title)),
                false => Ok(change),
            }
        }
        Err(problem) => {
            *doc = before;
            Err(problem)
        }
    }
}

fn change(title: String, note: impl Into<String>) -> Change {
    Change {
        title,
        note: note.into(),
        parts: Vec::new(),
        more: None,
    }
}

fn arrow(what: &str, before: &str, after: &str) -> String {
    let named = |text: &str| match text {
        "" => "None".to_string(),
        text => crate::undo::short(text),
    };
    let (before, after) = (named(before), named(after));
    match before == after {
        true => format!("{what} is {after}"),
        false => format!("{what}: {before} → {after}"),
    }
}

fn shown(doc: &Document, field: &Field) -> String {
    match (field.kind, prefs::current_label(doc, field).as_str()) {
        (Kind::Toggle { .. }, "true") => "On".into(),
        (Kind::Toggle { .. }, "false") => "Off".into(),
        (_, label) => label.into(),
    }
}

impl Wanted {
    pub fn is_empty(&self) -> bool {
        let nothing = Self {
            to: self.to.clone(),
            ..Self::default()
        };
        *self == nothing
    }

    pub fn needs_models(&self) -> bool {
        self.model.is_some() || self.effort.is_some()
    }

    fn text(&self) -> String {
        match &self.to {
            Value::String(text) => text.trim().into(),
            Value::Number(number) => number.to_string(),
            Value::Bool(on) => on.to_string(),
            _ => String::new(),
        }
    }

    fn on(&self) -> Option<bool> {
        match self.text().to_lowercase().as_str() {
            "true" | "on" | "yes" => Some(true),
            "false" | "off" | "no" => Some(false),
            _ => None,
        }
    }

    fn apply(&self, doc: &mut Document, here: &mut Here) -> Result<Change, String> {
        if let Some(key) = &self.setting {
            return self.setting(key, doc, here);
        }
        if let Some(name) = &self.hotkey {
            return self.hotkey(name, doc, here);
        }
        if let Some(name) = &self.short_name_of {
            return self.short_name(name, doc, here);
        }
        if let Some(app) = &self.never_send_from {
            return self.never_send_from(app.trim(), doc);
        }
        for (name, table, called) in [
            (&self.snippet, "snippets", "Snippet"),
            (&self.alias, "aliases", "Quicklink"),
            (&self.ai_command, "ai_commands", "AI command"),
            (&self.save_place, "places", "Place"),
        ] {
            if let Some(name) = name {
                return self.entry(name, table, called, doc);
            }
        }
        if let Some(name) = &self.model {
            return model(name, doc, here);
        }
        if let Some(effort) = &self.effort {
            return set_effort(effort, doc, here);
        }
        if let Some(name) = &self.extension {
            return self.extension(name, here);
        }
        Err("The AI wants to change something that Lamhix doesn't have.".into())
    }

    fn setting(&self, key: &str, doc: &mut Document, here: &Here) -> Result<Change, String> {
        let field = FIELDS.iter().find(|field| field.key == key);
        let field = field.ok_or_else(|| format!("There is no setting “{key}”."))?;
        let wrong = || {
            let to = crate::undo::short(&self.text());
            format!("{} can't be “{to}”.", field.label)
        };
        if key == START_AT_LOGIN {
            let on = self.on().ok_or_else(wrong)?;
            let word = |on: bool| if on { "On" } else { "Off" };
            let title = arrow(field.label, word(here.starts_at_login), word(on));
            let mut change = change(title, field.help);
            change.more = (on != here.starts_at_login).then_some(More::StartAtLogin(on));
            return Ok(change);
        }
        let before = shown(doc, field);
        let mut note = field.help.to_string();
        let option = |options: prefs::Options, wanted: &str| {
            let is = |text: &str| text.eq_ignore_ascii_case(wanted);
            let mut options = options().into_iter();
            let found = options.find(|(value, label)| is(value) || is(label));
            found.map(|(value, _)| value)
        };
        match field.kind {
            Kind::Toggle { .. } => prefs::set_bool(doc, key, self.on().ok_or_else(wrong)?),
            Kind::Choice { options, default } => {
                let value = option(options, &self.text()).ok_or_else(wrong)?;
                match Provider::by_id(&value).filter(|_| key == "ai") {
                    Some(provider) => prefs::choose_ai(doc, provider),
                    None if prefs::current(doc, field) != value || default != value => {
                        prefs::set_str(doc, key, &value)
                    }
                    None => {}
                }
            }
            Kind::Number { options } => {
                let value = option(options, &self.text()).ok_or_else(wrong)?;
                prefs::set_number(doc, key, value.parse().map_err(|_| wrong())?);
            }
            Kind::Several { options } => {
                let chosen = match &self.to {
                    Value::Array(chosen) => chosen.iter().filter_map(Value::as_str).collect(),
                    _ => match self.text().as_str() {
                        "" => Vec::new(),
                        _ => return Err(wrong()),
                    },
                };
                let mut values = Vec::new();
                for one in chosen {
                    values.push(option(options, one).ok_or_else(wrong)?);
                }
                let all = options();
                for (value, _) in &all {
                    if prefs::get_list(doc, key).contains(value) != values.contains(value) {
                        prefs::toggle_in_list(doc, key, &all, value);
                    }
                }
            }
            Kind::Held => {
                let text = self.text();
                let keys = match self.on() {
                    Some(false) => "",
                    _ => text.as_str(),
                };
                if keys.is_empty() {
                    prefs::set_str(doc, key, "");
                } else {
                    let held = crate::gesture::Held::parse(keys).ok_or_else(wrong)?;
                    prefs::set_str(doc, key, &held.names().join("+"));
                }
            }
            Kind::Level => {
                let level = match self.text().trim_end_matches('%') {
                    "" => None,
                    text => {
                        let level: f64 = text.parse().map_err(|_| wrong())?;
                        Some(level.clamp(0., 100.) as f32)
                    }
                };
                prefs::set_level(doc, key, level);
            }
            Kind::Hotkey { .. } => {
                let keys = keys(&self.text())?;
                if keys.contains(THEN) {
                    return Err("Lamhix itself opens with one step, not two.".into());
                }
                if let Some(taken) = take_keys(&keys, None, doc, here)? {
                    note = taken;
                }
                if prefs::current(doc, field) != keys {
                    prefs::set_str(doc, key, &keys);
                }
            }
        }
        Ok(change(
            arrow(field.label, &before, &shown(doc, field)),
            note,
        ))
    }

    fn hotkey(&self, name: &str, doc: &mut Document, here: &mut Here) -> Result<Change, String> {
        let set = prefs::entries(doc, "hotkeys");
        let wanted = self.text();
        if name.trim().eq_ignore_ascii_case("all") {
            if !wanted.is_empty() {
                return Err("One hotkey can't open everything.".into());
            }
            for (id, _) in &set {
                prefs::remove_entry(doc, "hotkeys", id);
            }
            let title = match set.len() {
                0 => "There are no hotkeys".into(),
                1 => "Take away the one hotkey there is".into(),
                count => format!("Take away all {count} hotkeys"),
            };
            return Ok(change(title, "The one that opens Lamhix stays"));
        }
        let by_keys = keys(name).ok().and_then(|keys| {
            let mut set = set.iter();
            let same = set.find(|(_, theirs)| self::keys(theirs).as_ref() == Ok(&keys));
            same.map(|(id, _)| id.clone())
        });
        let id = match by_keys {
            Some(id) => id,
            None => find(name, doc, here)?,
        };
        let title = title_of(&id, here);
        let before = set.iter().find(|(theirs, _)| *theirs == id);
        let before = before.map(|(_, keys)| keys.clone()).unwrap_or_default();
        let what = format!("Hotkey of {title}");
        if wanted.is_empty() {
            prefs::remove_entry(doc, "hotkeys", &id);
            return Ok(change(
                arrow(&what, &before, ""),
                "It still opens by its name",
            ));
        }
        let keys = keys(&wanted)?;
        let taken = take_keys(&keys, Some(&id), doc, here)?;
        prefs::set_entry(doc, "hotkeys", None, &id, &keys);
        let note = taken.unwrap_or_else(|| "From any app".into());
        Ok(change(arrow(&what, &before, &keys), note))
    }

    fn short_name(
        &self,
        name: &str,
        doc: &mut Document,
        here: &mut Here,
    ) -> Result<Change, String> {
        let id = find(name, doc, here)?;
        let what = format!("Short name of {}", title_of(&id, here));
        let set = prefs::entries(doc, "short_names");
        let before = set.iter().find(|(theirs, _)| *theirs == id);
        let before = before.map(|(_, name)| name.clone()).unwrap_or_default();
        let short = self.text();
        let other = set.iter().find(|(theirs, name)| {
            *theirs != id && !short.is_empty() && fold(name) == fold(&short)
        });
        if let Some((other, _)) = other {
            let other = (here.title)(other);
            return Err(format!("“{short}” is already the short name of {other}."));
        }
        match short.is_empty() {
            true => prefs::remove_entry(doc, "short_names", &id),
            false => prefs::set_entry(doc, "short_names", None, &id, &short),
        }
        Ok(change(
            arrow(&what, &before, &short),
            "It puts it first when you type it",
        ))
    }

    fn never_send_from(&self, app: &str, doc: &mut Document) -> Result<Change, String> {
        const KEY: &str = "share_not_from";
        let listed = prefs::get_str(doc, KEY).unwrap_or_default();
        let mut apps: Vec<&str> = listed.split(',').map(str::trim).collect();
        apps.retain(|name| !name.is_empty() && fold(name) != fold(app));
        let never = self.on().unwrap_or(true);
        if never {
            if app.is_empty() || app.contains(',') {
                return Err("Say one app at a time.".into());
            }
            apps.push(app);
        }
        if apps.len()
            != listed
                .split(',')
                .filter(|name| !name.trim().is_empty())
                .count()
        {
            prefs::set_str(doc, KEY, &apps.join(", "));
        }
        let title = match never {
            true => format!("Never send what you copy in {app}"),
            false => format!("Send what you copy in {app}, too"),
        };
        Ok(change(title, "To your other computers"))
    }

    fn entry(
        &self,
        name: &str,
        table: &str,
        called: &str,
        doc: &mut Document,
    ) -> Result<Change, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("{called}: it needs a name."));
        }
        let set = prefs::entries(doc, table);
        let old = set.iter().find(|(theirs, _)| fold(theirs) == fold(name));
        let name = old.map_or(name, |(theirs, _)| theirs.as_str());
        let before = old.map(|(_, text)| text.as_str()).unwrap_or_default();
        let mut text = self.text();
        if text.is_empty() {
            if old.is_none() {
                return Err(format!("There is no {} “{name}”.", lower(called)));
            }
            prefs::remove_entry(doc, table, name);
            if table == "places" {
                let id = format!("{OWN}{name}");
                prefs::remove_entry(doc, "hotkeys", &id);
                prefs::remove_entry(doc, "short_names", &id);
            }
            let note = crate::undo::short(before);
            return Ok(change(
                format!("Remove the {} “{name}”", lower(called)),
                note,
            ));
        }
        if table == "places" {
            let area = crate::placement::Area::parse(&text);
            let area =
                area.ok_or("A place is x, y, width and height, in percent of the screen.")?;
            text = area.to_text();
        }
        prefs::set_entry(doc, table, None, name, &text);
        let title = match old {
            Some(_) if before == text => format!("{called} “{name}” is so"),
            Some(_) => format!("Change the {} “{name}”", lower(called)),
            None => format!("Add the {} “{name}”", lower(called)),
        };
        Ok(change(title, crate::undo::short(&text)))
    }

    fn extension(&self, name: &str, here: &Here) -> Result<Change, String> {
        let is = |plugin: &Plugin| {
            [&plugin.id, &plugin.name]
                .iter()
                .any(|n| fold(n) == fold(name))
        };
        let has = here.installed.iter().find(|plugin| is(plugin));
        let add = self.on().unwrap_or(!self.text().is_empty());
        if !add {
            let has = has.filter(|plugin| plugin.from_store);
            let has = has.ok_or_else(|| format!("There is no extension “{name}” to remove."))?;
            let mut change = change(
                format!("Remove the extension {}", has.name),
                "From this computer",
            );
            change.more = Some(More::Remove(has.id.clone()));
            return Ok(change);
        }
        if let Some(has) = has {
            return Ok(change(format!("{} is here", has.name), ""));
        }
        let store = crate::store::current();
        let offer = store.offers().iter().find(|offer| is(&offer.plugin));
        let offer = offer.ok_or_else(|| format!("The store has no extension “{name}”."))?;
        let note = offer.plugin.description.clone().unwrap_or_default();
        let mut change = change(format!("Add the extension {}", offer.plugin.name), note);
        change.more = Some(More::Install(offer.plugin.id.clone()));
        Ok(change)
    }
}

fn lower(called: &str) -> String {
    match called {
        "AI command" => called.into(),
        _ => called.to_lowercase(),
    }
}

fn title_of(id: &str, here: &Here) -> String {
    let title = (here.title)(id);
    title.strip_prefix(OWN).map(Into::into).unwrap_or(title)
}

fn find(name: &str, doc: &Document, here: &mut Here) -> Result<String, String> {
    let mut places = prefs::entries(doc, "places").into_iter();
    if let Some((place, _)) = places.find(|(place, _)| fold(place) == fold(name)) {
        return Ok(format!("{OWN}{place}"));
    }
    find_item(name, here).map(|item| item.id)
}

pub fn find_item(name: &str, here: &mut Here) -> Result<Item, String> {
    if let Some(app) = here.apps.iter().find(|app| fold(&app.name) == fold(name)) {
        return Ok(Item::app(app));
    }
    let mut found = (here.find)(name);
    found.retain(|item| {
        crate::shortcuts::allowed(item) && !item.id.starts_with("web:") && is_meant(item, name)
    });
    let same = found
        .iter()
        .position(|item| fold(&item.title) == fold(name));
    match found.is_empty() {
        true => Err(format!("Nothing here is called “{name}”.")),
        false => Ok(found.swap_remove(same.unwrap_or(0))),
    }
}

fn is_meant(item: &Item, name: &str) -> bool {
    if matches!(item.action, Action::Run(_)) && !name.is_ascii() {
        return true;
    }
    let title = fold(&item.title);
    fold(name)
        .split_whitespace()
        .all(|typed| title.split_whitespace().any(|word| word.starts_with(typed)))
}

fn take_keys(
    keys: &str,
    id: Option<&str>,
    doc: &mut Document,
    here: &Here,
) -> Result<Option<String>, String> {
    let mut from = Vec::new();
    while let Some(other) = (here.check_keys)(keys, id, doc)? {
        if !prefs::entries(doc, "hotkeys")
            .iter()
            .any(|(id, _)| *id == other)
        {
            return Err(format!("{keys} is taken."));
        }
        prefs::remove_entry(doc, "hotkeys", &other);
        from.push((here.title)(&other));
    }
    Ok((!from.is_empty()).then(|| format!("Takes {keys} away from {}", from.join(", "))))
}

fn keys(text: &str) -> Result<String, String> {
    let steps = text.split(THEN).map(|step| {
        let mut held = [false; 4];
        let mut last = None;
        for part in step.split('+').map(str::trim) {
            let key = part.to_lowercase();
            match key.as_str() {
                "ctrl" | "control" | "strg" => held[0] = true,
                "alt" | "option" | "opt" => held[1] = true,
                "shift" => held[2] = true,
                "super" | "win" | "windows" | "cmd" | "command" | "meta" => held[3] = true,
                _ if last.is_some() => return None,
                _ => last = Some(main_key(&key)?),
            }
        }
        let names = match cfg!(target_os = "macos") {
            true => ["Ctrl", "Option", "Shift", "Cmd"],
            false => ["Ctrl", "Alt", "Shift", "Super"],
        };
        let last = last?;
        let alone = !(held[0] || held[1] || held[3]);
        let mut parts: Vec<&str> = names
            .into_iter()
            .zip(held)
            .filter(|(_, on)| *on)
            .map(|(n, _)| n)
            .collect();
        parts.push(&last);
        Some((parts.join("+"), alone && !is_function_key(&last)))
    });
    let steps: Option<Vec<(String, bool)>> = steps.collect();
    let steps = steps.filter(|steps| (1..=2).contains(&steps.len()));
    let steps = steps.ok_or_else(|| format!("“{text}” can't be used as a hotkey."))?;
    if steps[0].1 {
        let with = if cfg!(target_os = "macos") {
            "Cmd, Ctrl or Option"
        } else {
            "Ctrl, Alt or Super"
        };
        return Err(format!(
            "{} needs {with} with it, or it would open while you type.",
            steps[0].0
        ));
    }
    let steps: Vec<String> = steps.into_iter().map(|(step, _)| step).collect();
    Ok(steps.join(THEN))
}

fn is_function_key(key: &str) -> bool {
    let number = key.strip_prefix('F').and_then(|n| n.parse::<u8>().ok());
    number.is_some_and(|n| (1..=24).contains(&n))
}

fn main_key(key: &str) -> Option<String> {
    let named = match key {
        "space" => "Space",
        "enter" | "return" => "Enter",
        "tab" => "Tab",
        "backspace" => "Backspace",
        "up" | "arrowup" => "ArrowUp",
        "down" | "arrowdown" => "ArrowDown",
        "left" | "arrowleft" => "ArrowLeft",
        "right" | "arrowright" => "ArrowRight",
        _ => {
            let upper = key.to_uppercase();
            let one = key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric());
            return (one || is_function_key(&upper)).then_some(upper);
        }
    };
    Some(named.into())
}

fn provider(doc: &Document) -> Result<Provider, String> {
    let provider = prefs::get_str(doc, "ai").and_then(|id| Provider::by_id(&id));
    provider.ok_or_else(|| "Choose who answers first.".into())
}

fn model(name: &str, doc: &mut Document, here: &Here) -> Result<Change, String> {
    let now = provider(doc)?;
    let mut models: Vec<(Provider, &Model)> = here
        .models
        .iter()
        .flat_map(|(provider, models)| models.iter().map(|model| (*provider, model)))
        .collect();
    models.sort_by_key(|(provider, _)| *provider != now);
    let words = fold(name);
    let is =
        |(_, model): &&(Provider, &Model)| fold(&model.id) == words || fold(&model.title) == words;
    let has = |(provider, model): &&(Provider, &Model)| {
        let texts = [&model.id, &model.title, provider.source()].map(fold);
        let mut words = words.split_whitespace();
        words.all(|word| texts.iter().any(|text| text.contains(word)))
    };
    let found = models.iter().find(is).or(models.iter().find(has));
    let Some((provider, model)) = found.copied() else {
        return Err(match here.models.len() {
            0 | 1 => format!("{} has no model “{name}” here.", now.source()),
            _ => format!("None of your AIs has a model “{name}” here."),
        });
    };
    let before = prefs::entries(doc, "ai_models");
    let before = before.iter().find(|(id, _)| id == now.id());
    let before = before.map_or_else(|| "Its usual".into(), |(_, id)| crate::ai::model_name(id));
    prefs::choose_model(
        doc,
        &Choice {
            provider,
            model: Some(model.id.clone()),
            effort: None,
        },
    );
    let title = match provider == now {
        true => arrow(&format!("Model of {}", now.source()), &before, &model.title),
        false => arrow(
            "Model for questions",
            &format!("{before} · {}", now.source()),
            &format!("{} · {}", model.title, provider.source()),
        ),
    };
    Ok(change(title, "It answers from now on"))
}

fn set_effort(effort: &str, doc: &mut Document, here: &Here) -> Result<Change, String> {
    let provider = provider(doc)?;
    let models = here.models.iter().find(|(theirs, _)| *theirs == provider);
    let effort = effort.trim().to_lowercase();
    let known = models
        .is_some_and(|(_, models)| models.iter().any(|model| model.efforts.contains(&effort)));
    if !known {
        return Err(format!(
            "{} can't be told to think “{effort}”.",
            provider.source()
        ));
    }
    let before = prefs::entries(doc, "ai_efforts");
    let before = before.iter().find(|(id, _)| id == provider.id());
    let before = before.map_or("Its usual", |(_, effort)| crate::ai::effort_name(effort));
    let what = format!("Effort of {}", provider.source());
    let title = arrow(&what, before, crate::ai::effort_name(&effort));
    prefs::set_entry(doc, "ai_efforts", None, provider.id(), &effort);
    Ok(change(title, "How hard it thinks"))
}

pub fn write(changes: &[Change], doc: &mut Document) {
    for part in changes.iter().flat_map(|change| &change.parts) {
        prefs::put_text(doc, &part.path, part.after.as_deref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frecency::Frecency;
    use crate::results::{self, Sources};
    use crate::search::Searcher;

    fn doc(text: &str) -> Document {
        text.parse().unwrap()
    }

    fn of(plan: (Vec<Change>, Vec<String>)) -> (Vec<String>, Vec<String>) {
        (
            plan.0.into_iter().map(|change| change.title).collect(),
            plan.1,
        )
    }

    fn plan(answer: &str, doc: &Document) -> (Vec<Change>, Vec<String>) {
        let frecency = Frecency::default();
        let sources = Sources::new(&[], &frecency, 0);
        let title = |id: &str| {
            let item = crate::shortcuts::find(id, &sources);
            item.map_or_else(|| id.to_string(), |item| item.title)
        };
        let check_keys = |keys: &str, id: Option<&str>, doc: &Document| {
            let set = prefs::entries(doc, "hotkeys");
            let mut others = set.iter().filter(|(other, _)| Some(other.as_str()) != id);
            Ok(others
                .find(|(_, theirs)| theirs == keys)
                .map(|(other, _)| other.clone()))
        };
        let model = |id: &str| Model {
            id: id.into(),
            title: crate::ai::model_name(id),
            efforts: vec!["low".into(), "high".into()],
        };
        let models = [(
            Provider::Claude,
            vec![model("claude-opus-5-6"), model("claude-haiku-5-5")],
        )];
        let mut here = Here {
            apps: &[],
            find: &mut |name| results::build(&mut Searcher::default(), name, &sources),
            title: &title,
            check_keys: &check_keys,
            models: &models,
            installed: &[],
            starts_at_login: false,
        };
        let answer: Value = serde_json::from_str(answer).unwrap();
        let wanted: Vec<Wanted> = serde_json::from_value(answer["changes"].clone()).unwrap();
        let (mut doc, mut changes, mut problems) = (doc.clone(), Vec::new(), Vec::new());
        for one in &wanted {
            match apply(one, &mut doc, &mut here) {
                Ok(change) => changes.push(change),
                Err(problem) => problems.push(problem),
            }
        }
        (changes, problems)
    }

    #[test]
    fn the_ai_is_told_every_setting() {
        let told = guide(&doc("theme = \"dark\"\n[snippets]\nsig = \"Zebra\""), true);
        for field in FIELDS {
            let line = format!("- {:?}: ", field.key);
            assert!(told.contains(&line), "{}", field.key);
        }
        assert!(told.contains("Now \"dark\""));
        assert!(!told.contains("Zebra"));
    }

    #[test]
    fn settings_change_to_what_they_can_be() {
        let doc = doc("theme = \"light\" # mine");
        let (changes, problems) = plan(
            r#"{"changes": [
                {"setting": "theme", "to": "dark"},
                {"setting": "clipboard_history", "to": false},
                {"setting": "open_at", "to": 120},
                {"setting": "window_gap", "to": "16"},
                {"setting": "keep_alike", "to": ["snippets", "hotkeys"]},
                {"setting": "ai", "to": "chatgpt"},
                {"setting": "@autostart", "to": true},
                {"setting": "accent", "to": "pink"},
                {"setting": "password", "to": "1"},
                {"setting": "theme", "to": "Dark"}
            ]}"#,
            &doc,
        );
        let titles: Vec<&str> = changes.iter().map(|change| change.title.as_str()).collect();
        assert_eq!(titles[0], "Theme: Light → Dark");
        assert_eq!(titles[1], "Clipboard history: On → Off");
        assert_eq!(titles[2], "Place on the screen: Usual → 100%");
        assert_eq!(titles[3], "Gap around windows: None → Medium");
        assert_eq!(titles[4], "Share my settings: Nothing → 2 of 10");
        assert!(titles[5].starts_with("Your AI: Nobody → ChatGPT"));
        assert_eq!(titles[6], "Start at login: Off → On");
        assert_eq!(changes[6].more, Some(More::StartAtLogin(true)));
        assert_eq!(titles.len(), 7);
        assert_eq!(
            problems,
            [
                "Accent colour can't be “pink”.",
                "There is no setting “password”.",
                "Theme is Dark already"
            ]
        );
        let mut after = doc.clone();
        write(&changes, &mut after);
        assert!(after.to_string().starts_with("theme = \"dark\" # mine"));
        assert_eq!(prefs::get_bool(&after, "clipboard_history"), Some(false));
        let settings = crate::settings::Settings::parse(&after.to_string());
        assert_eq!(settings.1, None);
        assert_eq!(settings.0.window_gap, 16);
        assert_eq!(settings.0.keep_alike, ["snippets", "hotkeys"]);
    }

    #[test]
    fn hotkeys_move_from_one_thing_to_another() {
        let doc = doc(
            "[hotkeys]\n\"mode:clipboard\" = \"Ctrl+Shift+V\"\n\"cmd:lock\" = \"Ctrl+Shift+L\"",
        );
        let ask = |change: &str| plan(&format!(r#"{{"changes": [{change}]}}"#), &doc);
        let (changes, _) = ask(r#"{"hotkey": "Clipboard History", "to": "shift + ctrl + l"}"#);
        assert_eq!(
            changes[0].title,
            "Hotkey of Clipboard History: Ctrl+Shift+V → Ctrl+Shift+L"
        );
        assert_eq!(changes[0].note, "Takes Ctrl+Shift+L away from Lock Screen");
        let mut after = doc.clone();
        write(&changes, &mut after);
        let set = prefs::entries(&after, "hotkeys");
        assert_eq!(
            set,
            [("mode:clipboard".to_string(), "Ctrl+Shift+L".to_string())]
        );

        let (titles, _) = of(ask(r#"{"hotkey": "ctrl+shift+l", "to": ""}"#));
        assert_eq!(titles, ["Hotkey of Lock Screen: Ctrl+Shift+L → None"]);
        let (titles, _) = of(ask(r#"{"hotkey": "all", "to": ""}"#));
        assert_eq!(titles, ["Take away all 2 hotkeys"]);

        let swapped = ask(
            r#"{"hotkey": "Lock Screen", "to": "Ctrl+Shift+V"}, {"hotkey": "Clipboard History", "to": "Ctrl+Shift+L"}"#,
        );
        let mut after = doc.clone();
        write(&swapped.0, &mut after);
        assert_eq!(prefs::entries(&after, "hotkeys").len(), 2);

        for bad in ["v", "Shift+V", "Ctrl+Nothing", "Ctrl+A+B", ""] {
            assert!(keys(bad).is_err(), "{bad}");
        }
        assert_eq!(keys("f5").unwrap(), "F5");
        assert_eq!(keys("ctrl+k then v").unwrap(), "Ctrl+K then V");
        let (_, problems) = of(ask(
            r#"{"hotkey": "Nothing like it", "to": "Ctrl+Shift+J"}"#,
        ));
        assert_eq!(problems, ["Nothing here is called “Nothing like it”."]);
    }

    #[test]
    fn texts_models_and_extensions() {
        let doc = doc("ai = \"claude\"\nshare_not_from = \"Notes\"\n[snippets]\nsig = \"Sam\"");
        let (titles, problems) = of(plan(
            r#"{"changes": [
                {"snippet": "Sig", "to": "Best regards, Sam"},
                {"snippet": "sig", "to": ""},
                {"snippet": "gone", "to": ""},
                {"alias": "course", "to": "https://example.com"},
                {"save_place": "Reading", "to": "70, 0, 30, 100"},
                {"hotkey": "reading", "to": "Ctrl+Alt+R"},
                {"save_place": "Too far", "to": "90 0 30 100"},
                {"short_name_of": "Lock Screen", "to": "l"},
                {"never_send_from": "KeePass", "to": true},
                {"model": "haiku"},
                {"effort": "high"},
                {"effort": "huge"},
                {"extension": "no such one", "to": true},
                {"to": "?"}
            ]}"#,
            &doc,
        ));
        assert_eq!(
            titles,
            [
                "Change the snippet “sig”",
                "Remove the snippet “sig”",
                "Add the quicklink “course”",
                "Add the place “Reading”",
                "Hotkey of Reading: None → Ctrl+Alt+R",
                "Short name of Lock Screen: None → l",
                "Never send what you copy in KeePass",
                "Model of Claude API: Its usual → Haiku 5.5",
                "Effort of Claude API: Its usual → High"
            ]
        );
        assert_eq!(problems.len(), 5, "{problems:?}");
    }

    #[test]
    fn a_model_of_another_added_ai() {
        let model = |id: &str, title: &str| Model {
            id: id.into(),
            title: title.into(),
            efforts: Vec::new(),
        };
        let models = [
            (Provider::Claude, vec![model("claude-sonnet-5", "Sonnet 5")]),
            (
                Provider::ClaudeCode,
                vec![model("sonnet", "Sonnet 5"), model("haiku", "Haiku 4.5")],
            ),
        ];
        let choose = |name: &str| {
            let mut doc = doc("ai = \"claude-code\"\nai_added = [\"claude-code\", \"claude\"]\n");
            let here = Here {
                apps: &[],
                find: &mut |_| Vec::new(),
                title: &|id| id.to_string(),
                check_keys: &|_, _, _| Ok(None),
                models: &models,
                installed: &[],
                starts_at_login: false,
            };
            let title = super::model(name, &mut doc, &here).map(|change| change.title);
            let (settings, _) = crate::settings::Settings::parse(&doc.to_string());
            (title, settings.ai_provider(), settings.ai_models)
        };
        let (title, provider, chosen) = choose("sonnet");
        assert_eq!(title.unwrap(), "Model of Claude Code: Its usual → Sonnet 5");
        assert_eq!(provider, Some(Provider::ClaudeCode));
        assert_eq!(chosen["claude-code"], "sonnet");

        let (title, provider, chosen) = choose("sonnet claude api");
        assert_eq!(
            title.unwrap(),
            "Model for questions: Its usual · Claude Code → Sonnet 5 · Claude API"
        );
        assert_eq!(provider, Some(Provider::Claude));
        assert_eq!(chosen["claude"], "claude-sonnet-5");

        let (title, _, _) = choose("gemma");
        assert_eq!(
            title.unwrap_err(),
            "None of your AIs has a model “gemma” here."
        );
    }

    #[test]
    fn keys_stay_here() {
        assert!(holds_key("use sk-ant-0123456789abcdefghij for claude"));
        assert!(holds_key("key=AIza0123456789abcdefghij"));
        assert!(!holds_key("hotkey of the clipboard alt+v, not sk-"));
    }
}
