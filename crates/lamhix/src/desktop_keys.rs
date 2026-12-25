//! Global hotkeys on Wayland, where an app can't take keys for itself but the desktop can
//! be told what to do with them. Each has its own way: sway and Hyprland are asked over
//! their sockets, GNOME through its custom shortcuts, KDE through its shortcut service.
//! All but KDE, which sends a message, then run `lamhix hotkey <id>`.
//!
//! None of it is quick enough for the UI thread, so one thread does it all, in order.

use std::io::{BufReader, Read as _, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use global_hotkey::hotkey::{HotKey, Modifiers};

/// What the desktop calls it.
const NAME: &str = "Lamhix";
/// How long Lamhix waits for the desktop, when it ends and while a hotkey is recorded.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Sway,
    Hyprland,
    Gnome,
    Kde,
}

fn kind() -> Option<Kind> {
    if !crate::native::on_wayland() {
        return None;
    }
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default();
    let is = |name: &str| desktop.split(':').any(|it| it.eq_ignore_ascii_case(name));
    if std::env::var_os("SWAYSOCK").is_some() {
        Some(Kind::Sway)
    } else if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
        Some(Kind::Hyprland)
    } else if is("GNOME") {
        Some(Kind::Gnome)
    } else if is("KDE") {
        Some(Kind::Kde)
    } else {
        None
    }
}

/// Whether this desktop is one that takes hotkeys from Lamhix.
pub fn supported() -> bool {
    kind().is_some()
}

enum Job {
    /// Exactly these from now on.
    Set(Vec<HotKey>),
    /// Whether nothing else uses it.
    Free(HotKey, mpsc::Sender<bool>),
    /// The desktop read its settings again and forgot them.
    Again,
    End(mpsc::Sender<()>),
}

pub struct DesktopKeys {
    jobs: mpsc::Sender<Job>,
}

impl DesktopKeys {
    /// `pressed` gets the ids of hotkeys that were pressed, `refused` the hotkeys that
    /// something else uses.
    pub fn new(
        pressed: async_channel::Sender<(u32, Instant)>,
        refused: async_channel::Sender<Vec<HotKey>>,
    ) -> Option<Self> {
        let kind = kind()?;
        let (jobs, todo) = mpsc::channel();
        let again = jobs.clone();
        std::thread::Builder::new()
            .name("hotkeys".into())
            .spawn(move || {
                let desktop: anyhow::Result<Box<dyn Desktop>> = match kind {
                    Kind::Sway => Sway::new(again).map(|it| Box::new(it) as _),
                    Kind::Hyprland => Hyprland::new(again).map(|it| Box::new(it) as _),
                    Kind::Gnome => Gnome::new().map(|it| Box::new(it) as _),
                    Kind::Kde => Kde::new(pressed).map(|it| Box::new(it) as _),
                };
                match desktop {
                    Ok(desktop) => work(desktop, &todo, &refused),
                    Err(err) => log::warn!("global hotkeys unavailable: {err:#}"),
                }
            })
            .ok()?;
        Some(Self { jobs })
    }

    pub fn set(&self, hotkeys: Vec<HotKey>) {
        let _ = self.jobs.send(Job::Set(hotkeys));
    }

    pub fn free(&self, hotkey: HotKey) -> bool {
        let (answer, free) = mpsc::channel();
        let _ = self.jobs.send(Job::Free(hotkey, answer));
        free.recv_timeout(PATIENCE).unwrap_or(true)
    }

    /// Give the keys back.
    pub fn end(&self) {
        let (answer, done) = mpsc::channel();
        let _ = self.jobs.send(Job::End(answer));
        let _ = done.recv_timeout(PATIENCE);
    }
}

trait Desktop {
    /// Fails when something else uses the key.
    fn bind(&mut self, hotkey: &HotKey) -> anyhow::Result<()>;
    fn unbind(&mut self, hotkey: &HotKey) -> anyhow::Result<()>;
}

fn work(
    mut desktop: Box<dyn Desktop>,
    todo: &mpsc::Receiver<Job>,
    refused: &async_channel::Sender<Vec<HotKey>>,
) {
    let mut bound: Vec<HotKey> = Vec::new();
    while let Ok(job) = todo.recv() {
        let wanted = match job {
            Job::Set(wanted) => wanted,
            Job::Again => std::mem::take(&mut bound),
            Job::Free(hotkey, answer) => {
                let free = desktop.bind(&hotkey);
                if free.is_ok() {
                    let _ = desktop.unbind(&hotkey);
                }
                let _ = answer.send(free.is_ok());
                continue;
            }
            Job::End(answer) => {
                for hotkey in bound.drain(..) {
                    let _ = desktop.unbind(&hotkey);
                }
                let _ = answer.send(());
                continue;
            }
        };
        bound.retain(|old| {
            let keep = wanted.iter().any(|new| new.id() == old.id());
            if !keep && let Err(err) = desktop.unbind(old) {
                log::warn!("could not give {old} back: {err:#}");
            }
            keep
        });
        let mut failed = Vec::new();
        for new in wanted {
            if bound.iter().any(|old| old.id() == new.id()) {
                continue;
            }
            match desktop.bind(&new) {
                Ok(()) => bound.push(new),
                Err(err) => {
                    log::warn!("the desktop does not give {new}: {err:#}");
                    failed.push(new);
                }
            }
        }
        if !failed.is_empty() {
            let _ = refused.try_send(failed);
        }
    }
}

/// Take back what a Lamhix that is gone may have left in the desktop's settings.
pub fn forget() {
    let done = match kind() {
        Some(Kind::Gnome) => Gnome::new().map(drop),
        Some(Kind::Kde) => block_on(async {
            let bus = zbus::Connection::session().await?;
            Kde::component(&bus)
                .await?
                .call::<_, _, bool>("cleanUp", &())
                .await?;
            Ok(())
        }),
        // Those two forget by themselves.
        _ => Ok(()),
    };
    if let Err(err) = done {
        log::debug!("no hotkeys to forget: {err:#}");
    }
}

/// What the desktop runs for a hotkey, for a shell to read.
fn command(hotkey: &HotKey) -> anyhow::Result<String> {
    let exe = std::env::current_exe()?;
    let exe = exe.to_str().context("the path of lamhix is not text")?;
    // While it is being replaced by an update.
    let exe = exe.strip_suffix(" (deleted)").unwrap_or(exe);
    let instance = instance();
    let instance = if instance.is_empty() {
        instance
    } else {
        format!("env LAMHIX_INSTANCE={} ", quoted(&instance))
    };
    Ok(format!("{instance}{} hotkey {}", quoted(exe), hotkey.id()))
}

fn quoted(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if word.chars().all(plain) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// Which Lamhix this is, when tests run one beside the one in use.
fn instance() -> String {
    std::env::var("LAMHIX_INSTANCE").unwrap_or_default()
}

/// The name X11 has for the key, which sway, Hyprland and GNOME use too.
fn key_name(hotkey: &HotKey) -> String {
    let code = hotkey.key.to_string();
    let name = match code.as_str() {
        "Space" => "space",
        "Enter" => "Return",
        "Backspace" => "BackSpace",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "PageUp" => "Prior",
        "PageDown" => "Next",
        "PrintScreen" => "Print",
        "Comma" => "comma",
        "Period" => "period",
        "Slash" => "slash",
        "Semicolon" => "semicolon",
        "Quote" => "apostrophe",
        "BracketLeft" => "bracketleft",
        "BracketRight" => "bracketright",
        "Backslash" => "backslash",
        "Backquote" => "grave",
        "Minus" => "minus",
        "Equal" => "equal",
        code => {
            if let Some(letter) = code.strip_prefix("Key") {
                return letter.to_lowercase();
            }
            code.strip_prefix("Digit").unwrap_or(code)
        }
    };
    name.into()
}

/// The names of the modifiers held, each followed by `after`.
fn mods(hotkey: &HotKey, names: [(Modifiers, &str); 4], after: &str) -> String {
    let held = names.iter().filter(|(it, _)| hotkey.mods.contains(*it));
    held.map(|(_, name)| format!("{name}{after}")).collect()
}

/// Read one line at a time from the desktop on a thread of its own, for as long as it runs.
fn listen(
    mut stream: impl std::io::Read + Send + 'static,
    again: mpsc::Sender<Job>,
    mut reloaded: impl FnMut(&mut dyn std::io::Read) -> anyhow::Result<bool> + Send + 'static,
) {
    let listener = std::thread::Builder::new().name("hotkeys-reload".into());
    let _ = listener.spawn(move || {
        while let Ok(it_did) = reloaded(&mut stream) {
            if it_did && again.send(Job::Again).is_err() {
                break;
            }
        }
    });
}

struct Sway(PathBuf);

impl Sway {
    const RUN: u32 = 0;
    const SUBSCRIBE: u32 = 2;
    const CONFIG: u32 = 9;
    const VERSION: u32 = 7;

    fn new(again: mpsc::Sender<Job>) -> anyhow::Result<Self> {
        let this = Self(std::env::var_os("SWAYSOCK").context("no socket")?.into());
        let mut stream = UnixStream::connect(&this.0)?;
        Self::send(&mut stream, Self::SUBSCRIBE, r#"["workspace"]"#)?;
        listen(stream, again, |stream| {
            Ok(Self::receive(stream)?["change"] == "reload")
        });
        Ok(this)
    }

    fn send(stream: &mut UnixStream, kind: u32, text: &str) -> anyhow::Result<()> {
        let mut message = b"i3-ipc".to_vec();
        message.extend((text.len() as u32).to_ne_bytes());
        message.extend(kind.to_ne_bytes());
        message.extend(text.as_bytes());
        Ok(stream.write_all(&message)?)
    }

    fn receive(stream: &mut dyn std::io::Read) -> anyhow::Result<serde_json::Value> {
        let mut head = [0; 14];
        stream.read_exact(&mut head)?;
        let length = u32::from_ne_bytes(head[6..10].try_into()?);
        let mut text = Vec::new();
        stream.take(length.into()).read_to_end(&mut text)?;
        Ok(serde_json::from_slice(&text)?)
    }

    fn ask(&self, kind: u32, text: &str) -> anyhow::Result<serde_json::Value> {
        let mut stream = UnixStream::connect(&self.0)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        Self::send(&mut stream, kind, text)?;
        Self::receive(&mut stream)
    }

    fn run(&self, command: &str) -> anyhow::Result<()> {
        let answer = self.ask(Self::RUN, command)?;
        let failed = |it: &&serde_json::Value| it["success"] != true;
        match answer.as_array().and_then(|all| all.iter().find(failed)) {
            Some(failed) => anyhow::bail!("{}", failed["error"]),
            None => Ok(()),
        }
    }

    fn keys(hotkey: &HotKey) -> String {
        let names = [
            (Modifiers::SUPER, "Mod4"),
            (Modifiers::CONTROL, "Ctrl"),
            (Modifiers::ALT, "Mod1"),
            (Modifiers::SHIFT, "Shift"),
        ];
        mods(hotkey, names, "+") + &key_name(hotkey)
    }
}

impl Desktop for Sway {
    fn bind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        // It would give the key to the last who asks, and it only tells what its settings
        // say by handing them over.
        let config = self.ask(Self::CONFIG, "")?;
        let file = self.ask(Self::VERSION, "")?;
        let folder = file["loaded_config_file_name"].as_str().map(Path::new);
        let folder = folder.and_then(Path::parent).unwrap_or(Path::new("/"));
        let config = config["config"].as_str().unwrap_or_default();
        if sway_binds(config, folder, &mut Vec::new(), 0).contains(&combo(hotkey)) {
            anyhow::bail!("sway's settings use it");
        }
        // By the place of the key: it works with an Arabic keyboard on as well.
        let keys = Self::keys(hotkey);
        self.run(&format!(
            "bindsym --to-code {keys} exec {}",
            command(hotkey)?
        ))
    }

    fn unbind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        self.run(&format!("unbindsym --to-code {}", Self::keys(hotkey)))
    }
}

/// A key with the modifiers held, however they are written.
type Combo = (Modifiers, String);

fn combo(hotkey: &HotKey) -> Combo {
    (hotkey.mods, key_name(hotkey).to_lowercase())
}

fn modifier(name: &str) -> Option<Modifiers> {
    Some(match name.to_lowercase().as_str() {
        "mod4" | "super" | "logo" | "meta" => Modifiers::SUPER,
        "mod1" | "alt" => Modifiers::ALT,
        "ctrl" | "control" | "primary" => Modifiers::CONTROL,
        "shift" => Modifiers::SHIFT,
        _ => return None,
    })
}

/// The keys that sway's settings use, also in the files they include. Not those of its
/// modes, which are on only for a moment.
fn sway_binds(
    config: &str,
    folder: &Path,
    variables: &mut Vec<(String, String)>,
    depth: u8,
) -> Vec<Combo> {
    let mut binds = Vec::new();
    let mut in_mode = false;
    for line in config.lines() {
        let mut line = line.trim().to_string();
        if in_mode || line.starts_with("mode ") && line.ends_with('{') {
            in_mode = line != "}";
            continue;
        }
        if let Some(rest) = line.strip_prefix("set ") {
            if let Some((name, value)) = rest.trim().split_once(char::is_whitespace) {
                variables.insert(0, (name.into(), value.trim().into()));
            }
            continue;
        }
        for (name, value) in variables.iter() {
            line = line.replace(name, value);
        }
        if let Some(path) = line.strip_prefix("include ") {
            for file in included(path.trim(), folder) {
                if depth < 5
                    && let Ok(text) = std::fs::read_to_string(&file)
                {
                    let folder = file.parent().unwrap_or(folder);
                    binds.extend(sway_binds(&text, folder, variables, depth + 1));
                }
            }
        }
        let Some(rest) = line.strip_prefix("bindsym ") else {
            continue;
        };
        let keys = rest.split_whitespace().find(|word| !word.starts_with("--"));
        let mut held = Modifiers::empty();
        let mut key = String::new();
        for word in keys.unwrap_or_default().split('+') {
            match modifier(word) {
                Some(it) => held |= it,
                None => key = word.to_lowercase(),
            }
        }
        binds.push((held, key));
    }
    binds
}

/// The files of an `include`, which may end in a pattern like `config.d/*`.
fn included(path: &str, folder: &Path) -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let path = path.trim_matches(['"', '\'']).replace("$HOME", &home);
    let path = match path.strip_prefix('~') {
        Some(rest) => home + rest,
        None => path,
    };
    let path = folder.join(path);
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let Some((start, end)) = name.split_once('*') else {
        return vec![path];
    };
    let files = path.parent().and_then(|folder| folder.read_dir().ok());
    let files = files
        .into_iter()
        .flatten()
        .flatten()
        .map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|file| {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with(start) && name.ends_with(end)
        })
        .collect();
    files.sort();
    files
}

struct Hyprland(PathBuf);

impl Hyprland {
    fn new(again: mpsc::Sender<Job>) -> anyhow::Result<Self> {
        let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_default();
        let session = std::env::var("HYPRLAND_INSTANCE_SIGNATURE")?;
        let folder = Path::new(&runtime).join("hypr").join(session);
        let events = UnixStream::connect(folder.join(".socket2.sock"))?;
        listen(BufReader::new(events), again, {
            let mut line = Vec::new();
            move |events| {
                line.clear();
                let mut byte = [0];
                while byte != *b"\n" {
                    events.read_exact(&mut byte)?;
                    line.push(byte[0]);
                }
                Ok(line.starts_with(b"configreloaded"))
            }
        });
        Ok(Self(folder.join(".socket.sock")))
    }

    fn ask(&self, text: &str) -> anyhow::Result<String> {
        let mut stream = UnixStream::connect(&self.0)?;
        stream.set_read_timeout(Some(PATIENCE))?;
        stream.write_all(text.as_bytes())?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer)?;
        Ok(answer)
    }

    /// `old` where its settings are in its own language, `new` where they are in Lua.
    fn tell(&self, old: &str, new: &str) -> anyhow::Result<()> {
        let mut answer = self.ask(&format!("keyword {old}"))?;
        if answer.trim() != "ok" {
            answer = self.ask(&format!("eval {new}"))?;
        }
        anyhow::ensure!(answer.trim() == "ok", "Hyprland says {}", answer.trim());
        Ok(())
    }

    fn mods(hotkey: &HotKey, after: &str) -> String {
        let names = [
            (Modifiers::SUPER, "SUPER"),
            (Modifiers::CONTROL, "CTRL"),
            (Modifiers::ALT, "ALT"),
            (Modifiers::SHIFT, "SHIFT"),
        ];
        mods(hotkey, names, after)
    }
}

impl Desktop for Hyprland {
    fn bind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        // It would run both.
        let binds: Vec<serde_json::Value> = serde_json::from_str(&self.ask("j/binds")?)?;
        let mut left = false;
        for bind in binds.iter().filter(|bind| hyprland_uses(bind, hotkey)) {
            let ours = bind["description"] == NAME
                || bind["arg"]
                    .as_str()
                    .is_some_and(|arg| arg.ends_with(&format!("hotkey {}", hotkey.id())));
            anyhow::ensure!(ours, "Hyprland's settings use it");
            left = true;
        }
        if left {
            self.unbind(hotkey)?;
        }
        let (key, command) = (key_name(hotkey), command(hotkey)?);
        self.tell(
            &format!("bind {},{key},exec,{command}", Self::mods(hotkey, " ")),
            &format!(
                "hl.bind({:?}, hl.dsp.exec_cmd({command:?}), {{ description = {NAME:?} }})",
                Self::mods(hotkey, " + ") + &key
            ),
        )
    }

    fn unbind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        let key = key_name(hotkey);
        self.tell(
            &format!("unbind {},{key}", Self::mods(hotkey, " ")),
            &format!("hl.unbind({:?})", Self::mods(hotkey, " + ") + &key),
        )
    }
}

fn hyprland_uses(bind: &serde_json::Value, hotkey: &HotKey) -> bool {
    let bits = [
        (Modifiers::SHIFT, 1),
        (Modifiers::CONTROL, 4),
        (Modifiers::ALT, 8),
        (Modifiers::SUPER, 64),
    ];
    let held = bits.iter().filter(|(it, _)| hotkey.mods.contains(*it));
    let held: u64 = held.map(|(_, bit)| bit).sum();
    bind["submap"] == ""
        && bind["modmask"] == held
        && bind["key"]
            .as_str()
            .is_some_and(|key| key.eq_ignore_ascii_case(&key_name(hotkey)))
}

struct Gnome {
    /// The start of the paths of Lamhix's own shortcuts.
    ours: String,
}

impl Gnome {
    const MEDIA_KEYS: &str = "org.gnome.settings-daemon.plugins.media-keys";
    const CUSTOM: &str = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/";
    /// Where GNOME keeps the keys it uses itself.
    const SCHEMAS: [&str; 5] = [
        "org.gnome.desktop.wm.keybindings",
        "org.gnome.shell.keybindings",
        "org.gnome.mutter.keybindings",
        "org.gnome.mutter.wayland.keybindings",
        Self::MEDIA_KEYS,
    ];

    /// Shortcuts stay in GNOME's settings when Lamhix is killed: those go first.
    fn new() -> anyhow::Result<Self> {
        let this = Self {
            ours: format!("{}lamhix{}-", Self::CUSTOM, instance()),
        };
        let paths = Self::paths()?;
        let (left, others): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|path| path.starts_with(&this.ours));
        if !left.is_empty() {
            Self::set_paths(&others)?;
            for path in left {
                Self::reset(&path)?;
            }
        }
        Ok(this)
    }

    fn settings(args: &[&str]) -> anyhow::Result<String> {
        let output = Command::new("gsettings").args(args).output()?;
        let error = String::from_utf8_lossy(&output.stderr);
        anyhow::ensure!(output.status.success(), "gsettings: {}", error.trim());
        Ok(String::from_utf8(output.stdout)?)
    }

    fn custom(path: &str) -> String {
        format!("{}.custom-keybinding:{path}", Self::MEDIA_KEYS)
    }

    /// The custom shortcuts there are, the user's own too.
    fn paths() -> anyhow::Result<Vec<String>> {
        let list = Self::settings(&["get", Self::MEDIA_KEYS, "custom-keybindings"])?;
        Ok(strings(&list))
    }

    fn set_paths(paths: &[String]) -> anyhow::Result<()> {
        let list: Vec<_> = paths.iter().map(|path| format!("'{path}'")).collect();
        let list = format!("[{}]", list.join(", "));
        Self::settings(&["set", Self::MEDIA_KEYS, "custom-keybindings", &list]).map(drop)
    }

    fn reset(path: &str) -> anyhow::Result<()> {
        Self::settings(&["reset-recursively", &Self::custom(path)]).map(drop)
    }

    fn path(&self, hotkey: &HotKey) -> String {
        format!("{}{}/", self.ours, hotkey.id())
    }
}

impl Desktop for Gnome {
    fn bind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        let wanted = combo(hotkey);
        let mut paths = Self::paths()?;
        // Not every version has all of them.
        for schema in Self::SCHEMAS {
            let keys = Self::settings(&["list-recursively", schema]).unwrap_or_default();
            for line in keys.lines() {
                if strings(line).iter().any(|it| accelerator(it) == wanted) {
                    anyhow::bail!("GNOME uses it: {line}");
                }
            }
        }
        for path in paths.iter().filter(|path| !path.starts_with(&self.ours)) {
            let keys = Self::settings(&["get", &Self::custom(path), "binding"])?;
            let taken = strings(&keys).iter().any(|it| accelerator(it) == wanted);
            anyhow::ensure!(!taken, "a shortcut of the user's own uses it");
        }
        let names = [
            (Modifiers::SUPER, "<Super>"),
            (Modifiers::CONTROL, "<Control>"),
            (Modifiers::ALT, "<Alt>"),
            (Modifiers::SHIFT, "<Shift>"),
        ];
        let path = self.path(hotkey);
        let keys = mods(hotkey, names, "") + &key_name(hotkey);
        for (key, value) in [
            ("name", NAME),
            ("command", &command(hotkey)?),
            ("binding", &keys),
        ] {
            Self::settings(&["set", &Self::custom(&path), key, value])?;
        }
        if !paths.contains(&path) {
            paths.push(path);
            Self::set_paths(&paths)?;
        }
        Ok(())
    }

    fn unbind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        let path = self.path(hotkey);
        let mut paths = Self::paths()?;
        paths.retain(|it| *it != path);
        Self::set_paths(&paths)?;
        Self::reset(&path)
    }
}

/// The texts in a line of `gsettings`: `['<Alt>space', 'F9']`.
fn strings(line: &str) -> Vec<String> {
    line.split('\'')
        .skip(1)
        .step_by(2)
        .map(Into::into)
        .collect()
}

/// A key as GNOME writes it: `<Shift><Alt>space`.
fn accelerator(text: &str) -> Combo {
    let mut held = Modifiers::empty();
    let mut rest = text;
    while let Some((name, after)) = rest.strip_prefix('<').and_then(|it| it.split_once('>')) {
        held |= modifier(name).unwrap_or(Modifiers::HYPER);
        rest = after;
    }
    (held, rest.to_lowercase())
}

struct Kde {
    keys: zbus::Proxy<'static>,
}

impl Kde {
    const SERVICE: &str = "org.kde.kglobalaccel";

    /// The name of this Lamhix among KDE's shortcuts, which is also in a path.
    fn name() -> String {
        let name = format!("lamhix{}", instance());
        name.replace(|c: char| !c.is_ascii_alphanumeric(), "_")
    }

    fn new(pressed: async_channel::Sender<(u32, Instant)>) -> anyhow::Result<Self> {
        let (keys, bus) = block_on(async {
            let bus = zbus::Connection::session().await?;
            let interface = "org.kde.KGlobalAccel";
            let keys = zbus::Proxy::new(&bus, Self::SERVICE, "/kglobalaccel", interface).await?;
            anyhow::Ok((keys, bus))
        })?;
        std::thread::Builder::new()
            .name("hotkeys-pressed".into())
            .spawn(move || {
                let done: zbus::Result<()> = block_on(async {
                    let component = Self::component(&bus).await?;
                    let mut presses = component.receive_signal("globalShortcutPressed").await?;
                    while let Some(press) = presses.next().await {
                        let (_, hotkey, _): (String, String, i64) = press.body().deserialize()?;
                        if let Ok(id) = hotkey.parse() {
                            let _ = pressed.try_send((id, Instant::now()));
                        }
                    }
                    Ok(())
                });
                log::warn!("KDE no longer tells of hotkeys: {done:?}");
            })?;
        Ok(Self { keys })
    }

    async fn component(bus: &zbus::Connection) -> zbus::Result<zbus::Proxy<'static>> {
        let path = format!("/component/{}", Self::name());
        zbus::Proxy::new(bus, Self::SERVICE, path, "org.kde.kglobalaccel.Component").await
    }

    /// Their own names first, then those that people see.
    fn action(hotkey: &HotKey) -> [String; 4] {
        let shown = format!("{NAME}: {}", hotkey.to_string().replace("Key", ""));
        [Self::name(), hotkey.id().to_string(), NAME.into(), shown]
    }
}

impl Desktop for Kde {
    fn bind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        /// Active, and not what was set in an earlier session.
        const FLAGS: u32 = 2 | 4;
        let action = &Self::action(hotkey)[..];
        let key = qt_key(hotkey).context("KDE has no such key")?;
        let given: Vec<i32> = block_on(async {
            self.keys.call::<_, _, ()>("doRegister", &(action,)).await?;
            let wanted = vec![(vec![key, 0, 0, 0],)];
            let given: zbus::Result<Vec<(Vec<i32>,)>> = self
                .keys
                .call("setShortcutKeys", &(action, wanted, FLAGS))
                .await;
            match given {
                Ok(given) => Ok(given.into_iter().flat_map(|(keys,)| keys).collect()),
                // KDE's older name for it.
                Err(_) => {
                    let wanted = (action, vec![key], FLAGS);
                    self.keys.call("setShortcut", &wanted).await
                }
            }
        })?;
        if !given.contains(&key) {
            let _ = self.unbind(hotkey);
            anyhow::bail!("another shortcut of KDE uses it");
        }
        Ok(())
    }

    fn unbind(&mut self, hotkey: &HotKey) -> anyhow::Result<()> {
        let (component, action) = (Self::name(), hotkey.id().to_string());
        let _: bool = block_on(self.keys.call("unregister", &(component, action)))?;
        Ok(())
    }
}

/// The key and its modifiers as Qt counts them.
fn qt_key(hotkey: &HotKey) -> Option<i32> {
    let name = key_name(hotkey);
    let key = match name.as_str() {
        "space" => 0x20,
        "Escape" => 0x0100_0000,
        "Tab" => 0x0100_0001,
        "BackSpace" => 0x0100_0003,
        "Return" => 0x0100_0004,
        "Insert" => 0x0100_0006,
        "Delete" => 0x0100_0007,
        "Print" => 0x0100_0009,
        "Home" => 0x0100_0010,
        "End" => 0x0100_0011,
        "Left" => 0x0100_0012,
        "Up" => 0x0100_0013,
        "Right" => 0x0100_0014,
        "Down" => 0x0100_0015,
        "Prior" => 0x0100_0016,
        "Next" => 0x0100_0017,
        "comma" => i32::from(b','),
        "period" => i32::from(b'.'),
        "slash" => i32::from(b'/'),
        "semicolon" => i32::from(b';'),
        "apostrophe" => i32::from(b'\''),
        "bracketleft" => i32::from(b'['),
        "bracketright" => i32::from(b']'),
        "backslash" => i32::from(b'\\'),
        "grave" => i32::from(b'`'),
        "minus" => i32::from(b'-'),
        "equal" => i32::from(b'='),
        name => match (name.as_bytes(), name.strip_prefix('F')) {
            ([letter], _) => i32::from(letter.to_ascii_uppercase()),
            (_, Some(number)) => 0x0100_002F + number.parse::<i32>().ok()?,
            _ => return None,
        },
    };
    let held = [
        (Modifiers::SHIFT, 0x0200_0000),
        (Modifiers::CONTROL, 0x0400_0000),
        (Modifiers::ALT, 0x0800_0000),
        (Modifiers::SUPER, 0x1000_0000),
    ];
    let held = held.iter().filter(|(it, _)| hotkey.mods.contains(*it));
    Some(held.map(|(_, bit)| bit).sum::<i32>() | key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hotkey(spec: &str) -> HotKey {
        spec.parse().unwrap()
    }

    #[test]
    fn keys_by_the_names_of_each_desktop() {
        assert_eq!(Sway::keys(&hotkey("Alt+Space")), "Mod1+space");
        assert_eq!(Sway::keys(&hotkey("Ctrl+Shift+K")), "Ctrl+Shift+k");
        assert_eq!(Sway::keys(&hotkey("Super+ArrowUp")), "Mod4+Up");
        assert_eq!(qt_key(&hotkey("Alt+Space")), Some(0x0800_0020));
        assert_eq!(qt_key(&hotkey("Ctrl+Shift+K")), Some(0x0600_004B));
        assert_eq!(qt_key(&hotkey("F9")), Some(0x0100_0038));
        assert_eq!(
            quoted("/opt/it's here/lamhix"),
            r"'/opt/it'\''s here/lamhix'"
        );
    }

    #[test]
    fn what_gnome_uses() {
        let line = "org.gnome.desktop.wm.keybindings activate-window-menu ['<Alt>space', 'F9']";
        let keys: Vec<_> = strings(line).iter().map(|it| accelerator(it)).collect();
        assert_eq!(keys, [combo(&hotkey("Alt+Space")), combo(&hotkey("F9"))]);
        assert_eq!(strings("@as []"), [""; 0]);
        let both = combo(&hotkey("Ctrl+Shift+K"));
        assert_eq!(accelerator("<Primary><Shift>k"), both);
        assert_ne!(accelerator("<Hyper>k"), combo(&hotkey("Alt+K")));
    }

    #[test]
    fn what_sway_uses() {
        let config = "set $mod Mod1\n# bindsym Mod1+x nothing\nbindsym $mod+space focus\n\
                      mode \"resize\" {\n  bindsym Mod1+r resize\n}\n\
                      bindsym --to-code Ctrl+Mod4+K exec foot";
        let binds = sway_binds(config, Path::new("/"), &mut Vec::new(), 0);
        assert_eq!(
            binds,
            [combo(&hotkey("Alt+Space")), combo(&hotkey("Ctrl+Super+K"))]
        );
    }

    #[test]
    fn what_hyprland_uses() {
        let bind = serde_json::json!({ "modmask": 64, "key": "SPACE", "submap": "" });
        assert!(hyprland_uses(&bind, &hotkey("Super+Space")));
        assert!(!hyprland_uses(&bind, &hotkey("Alt+Space")));
    }
}
