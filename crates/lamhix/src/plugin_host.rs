use std::ffi::OsString;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc;
use std::time::SystemTime;

use gpui::{App, Global};
use lamhix_core::plugins::{self, Plugin, Program, Reply, Request};
use lamhix_core::store;

pub const EXTENSION: &str = "--extension";

struct Plugins {
    dir: Option<PathBuf>,
    signature: Option<Vec<(PathBuf, Option<SystemTime>)>>,
    list: Vec<Plugin>,
    problems: Vec<String>,
}
impl Global for Plugins {}

pub fn init(cx: &mut App) {
    let dir = crate::config::path(cx).and_then(|path| plugins::dir_for(&path));
    cx.set_global(Plugins {
        dir,
        signature: None,
        list: Vec::new(),
        problems: Vec::new(),
    });
    reload_if_changed(cx);
    update_from_store(cx);
}

pub fn update_from_store(cx: &mut App) {
    for id in store::updates(list(cx)) {
        match install(&id, cx) {
            Ok(()) => log::info!("extension {id} is up to date again"),
            Err(err) => log::warn!("could not update extension {id}: {err:#}"),
        }
    }
}

pub fn install(id: &str, cx: &mut App) -> anyhow::Result<()> {
    let dir = dir(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    store::install(id, &dir, list(cx))?;
    log::info!("extension {id} installed");
    reload(cx);
    Ok(())
}

pub fn remove(id: &str, cx: &mut App) -> anyhow::Result<()> {
    let dir = dir(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    store::remove(id, &dir)?;
    log::info!("extension {id} removed");
    reload(cx);
    Ok(())
}

fn reload(cx: &mut App) {
    cx.global_mut::<Plugins>().signature = None;
    reload_if_changed(cx);
    crate::sync::look(cx);
}

fn signature(dir: &std::path::Path) -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|entry| ["extension.toml", plugins::ICON].map(|name| entry.path().join(name)))
        .map(|path| {
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            (path, modified)
        })
        .collect();
    found.sort();
    found
}

pub fn reload_if_changed(cx: &mut App) {
    let state = cx.global::<Plugins>();
    let Some(dir) = state.dir.clone() else {
        return;
    };
    let signature = Some(signature(&dir));
    if signature == state.signature {
        return;
    }
    let (list, problems) = plugins::discover(&dir);
    if !list.is_empty() || !state.list.is_empty() {
        log::info!("{} extensions in {}", list.len(), dir.display());
    }
    for problem in &problems {
        log::warn!("extension {problem}");
    }
    let state = cx.global_mut::<Plugins>();
    state.signature = signature;
    state.list = list;
    state.problems = problems;
}

pub fn list(cx: &App) -> &[Plugin] {
    cx.try_global::<Plugins>()
        .map_or(&[], |state| state.list.as_slice())
}

pub fn problems(cx: &App) -> &[String] {
    cx.try_global::<Plugins>()
        .map_or(&[], |state| state.problems.as_slice())
}

pub fn dir(cx: &App) -> Option<PathBuf> {
    cx.try_global::<Plugins>()
        .and_then(|state| state.dir.clone())
}

pub fn open_dir(cx: &mut App) -> anyhow::Result<()> {
    let dir = dir(cx).ok_or_else(|| anyhow::anyhow!("no settings folder"))?;
    plugins::ensure_dir(&dir)?;
    reload_if_changed(cx);
    lamhix_core::open_target(&dir.to_string_lossy())?;
    log::info!("opened {}", dir.display());
    Ok(())
}

pub enum Event {
    Reply(Reply),
    Ended(String),
}

pub struct Session {
    pub plugin: Plugin,
    child: Child,
    requests: mpsc::Sender<String>,
    next: u64,
    pub latest: u64,
}

impl Session {
    pub fn start(plugin: &Plugin) -> anyhow::Result<(Self, async_channel::Receiver<Event>)> {
        let (program, args): (PathBuf, Vec<OsString>) = match &plugin.run {
            Program::Command(run) => (
                PathBuf::from(&run[0]),
                run[1..].iter().map(OsString::from).collect(),
            ),
            Program::Script(_) => (
                std::env::current_exe()?,
                vec![EXTENSION.into(), plugin.dir.clone().into_os_string()],
            ),
        };
        let mut command = std::process::Command::new(&program);
        command
            .args(args)
            .current_dir(&plugin.dir)
            .env("LAMHIX_EXTENSION", &plugin.id)
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUNBUFFERED", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let mut child = command
            .spawn()
            .map_err(|err| anyhow::anyhow!("could not start {}: {err}", program.display()))?;
        let mut stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let stderr = child.stderr.take().expect("piped stderr");
        let (requests, to_write) = mpsc::channel::<String>();
        std::thread::Builder::new()
            .name(format!("extension {} stdin", plugin.id))
            .spawn(move || {
                for line in to_write {
                    let written = stdin.write_all(line.as_bytes());
                    if written.and_then(|()| stdin.flush()).is_err() {
                        break;
                    }
                }
            })?;
        let (sender, receiver) = async_channel::unbounded();
        let last_error = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        let id = plugin.id.clone();
        let errors = last_error.clone();
        std::thread::Builder::new()
            .name(format!("extension {id} stderr"))
            .spawn(move || {
                for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                    let line = line.trim().to_string();
                    if !line.is_empty() {
                        log::warn!("extension {id}: {line}");
                        *errors.lock().unwrap() = line;
                    }
                }
            })?;
        let id = plugin.id.clone();
        std::thread::Builder::new()
            .name(format!("extension {id}"))
            .spawn(move || {
                for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                    match plugins::parse_reply(&line) {
                        Some(reply) => {
                            if sender.send_blocking(Event::Reply(reply)).is_err() {
                                return;
                            }
                        }
                        None if line.trim().is_empty() => {}
                        None => log::warn!("extension {id} printed: {line}"),
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
                let message = last_error.lock().unwrap().clone();
                sender.send_blocking(Event::Ended(message)).ok();
            })?;
        log::info!("started extension {}", plugin.id);
        Ok((
            Self {
                plugin: plugin.clone(),
                child,
                requests,
                next: 0,
                latest: 0,
            },
            receiver,
        ))
    }

    pub fn search(&mut self, query: &str) -> anyhow::Result<()> {
        let id = self.take_id();
        self.send(&Request::Search {
            id,
            query: query.to_string(),
        })
    }

    pub fn act(&mut self, action: &str, query: &str) -> anyhow::Result<()> {
        let id = self.take_id();
        self.send(&Request::Action {
            id,
            action: action.to_string(),
            query: query.to_string(),
        })
    }

    fn take_id(&mut self) -> u64 {
        self.next += 1;
        self.latest = self.next;
        self.next
    }

    fn send(&mut self, request: &Request) -> anyhow::Result<()> {
        self.requests
            .send(plugins::encode(request))
            .map_err(|_| anyhow::anyhow!("it has stopped"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
        log::info!("stopped extension {}", self.plugin.id);
    }
}
