//! The JavaScript side: one engine, one extension, one thread.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail};
use lamhix_core::plugins::{Reply, Request};
use rquickjs::prelude::Func;
use rquickjs::promise::PromiseState;
use rquickjs::{
    CatchResultExt, CaughtError, Context, Ctx, Exception, Function, Module, Object, Runtime, Value,
};

use crate::fetch::Fetcher;
use crate::store::Store;
use crate::{Event, read_lines, write_line};

const MEMORY: usize = 64 * 1024 * 1024;
const STACK: usize = 512 * 1024;
/// The longest an extension may work without a pause. Waiting for an answer is no work.
const TURN: Duration = Duration::from_secs(3);
/// Requests to the internet at the same time; more wait for these.
const AT_ONCE: usize = 6;

pub struct Engine {
    /// The file's name, for messages.
    pub name: String,
    pub source: String,
    /// How long typing must pause before a search is asked.
    pub delay: Duration,
    pub fetcher: Fetcher,
    pub store: Store,
}

/// What the extension asked for and Rust still has to do.
#[derive(Default)]
struct Work {
    fetches: VecDeque<(u32, String)>,
    timers: Vec<(Instant, u32)>,
    /// The latest request that has its answer.
    answered: u64,
}

impl Engine {
    /// Answer the requests on `input` until it ends.
    pub fn serve(
        self,
        input: impl Read + Send + 'static,
        output: impl Write + 'static,
        errors: impl Write + 'static,
    ) -> anyhow::Result<()> {
        let runtime = Runtime::new()?;
        runtime.set_memory_limit(MEMORY);
        runtime.set_max_stack_size(STACK);
        let deadline = Rc::new(Cell::new(Instant::now() + TURN));
        let until = deadline.clone();
        runtime.set_interrupt_handler(Some(Box::new(move || Instant::now() > until.get())));
        let context = Context::full(&runtime)?;
        context.with(|ctx| self.serve_in(&ctx, &deadline, input, output, errors))
    }

    fn serve_in(
        self,
        ctx: &Ctx<'_>,
        deadline: &Cell<Instant>,
        input: impl Read + Send + 'static,
        output: impl Write + 'static,
        errors: impl Write + 'static,
    ) -> anyhow::Result<()> {
        let work = Rc::new(RefCell::new(Work::default()));
        let native = lend(ctx, self.store, work.clone(), output, errors)?;
        let glue: Object = ctx
            .eval::<Function, _>(include_str!("glue.js"))
            .and_then(|glue| glue.call((native, self.name.as_str())))
            .catch(ctx)
            .map_err(|err| describe(&err))?;
        let call = |name: &str| glue.get::<_, Function>(name);
        // Run `start` and all that follows from it at once.
        let turn = |start: &dyn Fn() -> rquickjs::Result<()>| -> anyhow::Result<()> {
            deadline.set(Instant::now() + TURN);
            let started = start().catch(ctx).map_err(|err| describe(&err));
            while Instant::now() <= deadline.get() && run_job(ctx) {}
            if Instant::now() > deadline.get() {
                bail!("it worked for {} seconds without a pause", TURN.as_secs());
            }
            started
        };

        let (search, action) = load(ctx, &self.name, self.source, &turn)?;
        call("load")?.call::<_, ()>((search, action))?;

        let (events, happened) = mpsc::channel();
        read_lines(input, events.clone());
        let mut search: Option<(Instant, u64, String)> = None;
        let mut fetching = 0;
        // The request asked last.
        let mut asked = 0;
        loop {
            while fetching < AT_ONCE {
                let Some((id, request)) = work.borrow_mut().fetches.pop_front() else {
                    break;
                };
                let (fetcher, events) = (self.fetcher.clone(), events.clone());
                fetching += 1;
                std::thread::spawn(move || {
                    let answer = serde_json::from_str(&request)
                        .map_err(|err| err.to_string())
                        .and_then(|request| fetcher.fetch(request));
                    events.send(Event::Fetched(id, answer)).ok();
                });
            }

            let wake = {
                let work = work.borrow();
                let waits = fetching > 0 || !work.timers.is_empty() || search.is_some();
                if work.answered != asked && !waits {
                    bail!("it gave no answer, and nothing it waits for will come");
                }
                let timers = work.timers.iter().map(|(at, _)| *at);
                timers.chain(search.iter().map(|(at, ..)| *at)).min()
            };
            // What has already come goes first: of several searches only the last counts.
            let event = match wake {
                Some(at) => happened.recv_timeout(at.saturating_duration_since(Instant::now())),
                None => happened
                    .recv()
                    .map_err(|_| mpsc::RecvTimeoutError::Disconnected),
            };
            match event {
                Ok(Event::Line(line)) => match serde_json::from_str(&line) {
                    Ok(Request::Search { id, query }) => {
                        let delay = match query.trim().is_empty() {
                            true => Duration::ZERO,
                            false => self.delay,
                        };
                        search = Some((Instant::now() + delay, id, query));
                    }
                    Ok(Request::Action { id, action, query }) => {
                        search = None;
                        asked = id;
                        turn(&|| call("action")?.call((id as f64, &action, &query)))?;
                    }
                    Err(err) => bail!("not a request ({err}): {line}"),
                },
                Ok(Event::Fetched(id, answer)) => {
                    fetching -= 1;
                    let (error, response) = match answer {
                        Ok(response) => (String::new(), serde_json::to_string(&response)?),
                        Err(error) => (error, String::new()),
                    };
                    turn(&|| call("fetched")?.call((id, &error, &response)))?;
                }
                Ok(Event::Ended) | Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let now = Instant::now();
                    if let Some((_, id, query)) = search.take_if(|(at, ..)| *at <= now) {
                        asked = id;
                        turn(&|| call("search")?.call((id as f64, &query)))?;
                    }
                    let due: Vec<u32> = {
                        let mut work = work.borrow_mut();
                        work.timers.sort();
                        let later = work.timers.partition_point(|(at, _)| *at <= now);
                        work.timers.drain(..later).map(|(_, id)| id).collect()
                    };
                    for id in due {
                        if let Err(err) = turn(&|| call("fire")?.call((id,))) {
                            if Instant::now() > deadline.get() {
                                return Err(err);
                            }
                            eprintln!("{err:#}");
                        }
                    }
                }
            }
        }
    }
}

/// Run the next step of what waits for a promise; false when there is none. rquickjs runs
/// them all at once, which never ends for steps that make new ones.
fn run_job(ctx: &Ctx<'_>) -> bool {
    use rquickjs::qjs;
    let mut of = std::ptr::null_mut();
    // SAFETY: `ctx` is alive and borrowed on this thread, the only one with this engine, so
    // its runtime is too. `of` is only written to.
    let ran = unsafe {
        let runtime = qjs::JS_GetRuntime(ctx.as_raw().as_ptr());
        qjs::JS_ExecutePendingJob(runtime, &mut of)
    };
    if ran < 0 {
        // One that throws doesn't keep the others from running.
        drop(ctx.catch());
    }
    ran != 0
}

/// The functions glue.js works with.
fn lend<'js>(
    ctx: &Ctx<'js>,
    store: Store,
    work: Rc<RefCell<Work>>,
    mut output: impl Write + 'static,
    mut errors: impl Write + 'static,
) -> anyhow::Result<Object<'js>> {
    let native = Object::new(ctx.clone())?;
    let kept = store.load();
    native.set("load", Func::from(move || kept.clone()))?;
    native.set(
        "save",
        Func::from(move |ctx: Ctx<'js>, json: String| {
            store
                .save(&json)
                .map_err(|err| Exception::throw_message(&ctx, &err))
        }),
    )?;
    native.set(
        "log",
        Function::new(
            ctx.clone(),
            rquickjs::prelude::MutFn::from(move |text: String| {
                write_line(&mut errors, text.trim_end()).ok();
            }),
        )?,
    )?;
    let answers = work.clone();
    native.set(
        "reply",
        Function::new(
            ctx.clone(),
            rquickjs::prelude::MutFn::from(move |id: f64, json: String| {
                let line = match serde_json::from_str::<Reply>(&json) {
                    Ok(_) => json,
                    Err(err) => serde_json::json!({
                        "type": "error",
                        "id": id as u64,
                        "message": format!("its answer isn't a list of rows: {err}"),
                    })
                    .to_string(),
                };
                write_line(&mut output, &line).ok();
                let mut answers = answers.borrow_mut();
                answers.answered = answers.answered.max(id as u64);
            }),
        )?,
    )?;
    let to_do = work.clone();
    native.set(
        "fetch",
        Func::from(move |id: u32, request: String| {
            to_do.borrow_mut().fetches.push_back((id, request));
        }),
    )?;
    native.set(
        "timer",
        Func::from(move |id: u32, ms: f64| {
            let wait = Duration::from_millis(ms.clamp(0., 86_400_000.) as u64);
            work.borrow_mut().timers.push((Instant::now() + wait, id));
        }),
    )?;
    Ok(native)
}

type Turn<'a> = &'a dyn Fn(&dyn Fn() -> rquickjs::Result<()>) -> anyhow::Result<()>;

/// Run the extension's file, and take the functions it exports.
fn load<'js>(
    ctx: &Ctx<'js>,
    name: &str,
    source: String,
    turn: Turn,
) -> anyhow::Result<(Function<'js>, Option<Function<'js>>)> {
    let found = RefCell::new(None);
    turn(&|| {
        let module = Module::declare(ctx.clone(), name, source.as_str())?;
        *found.borrow_mut() = Some(module.eval()?);
        Ok(())
    })?;
    let (module, done) = found.into_inner().expect("set when it didn't fail");
    match done.state() {
        PromiseState::Resolved => {}
        PromiseState::Pending => bail!("{name}: `await` only works inside a function"),
        PromiseState::Rejected => {
            if let Some(result) = done.result::<Value>() {
                result.catch(ctx).map_err(|err| describe(&err))?;
            }
            bail!("{name} stopped");
        }
    }
    let search = module
        .get::<_, Option<Function>>("search")
        .ok()
        .flatten()
        .ok_or_else(|| anyhow!("{name} doesn't export a function `search`"))?;
    let action = module.get::<_, Option<Function>>("action").ok().flatten();
    Ok((search, action))
}

/// What went wrong, and where.
fn describe(err: &CaughtError) -> anyhow::Error {
    match err {
        CaughtError::Exception(exception) => {
            let message = exception.message().unwrap_or_default();
            let stack = exception.stack().unwrap_or_default();
            match stack.lines().next().map(str::trim) {
                Some(at) if !at.is_empty() => anyhow!("{message} ({at})"),
                _ => anyhow!("{message}"),
            }
        }
        other => anyhow!("{other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::tests::{page, server};
    use crate::store::FILE;

    /// An extension that runs, and both ends of the talk with it.
    struct Talk {
        ask: Option<mpsc::Sender<Vec<u8>>>,
        answers: mpsc::Receiver<String>,
        logged: mpsc::Receiver<String>,
        ended: std::thread::JoinHandle<anyhow::Result<()>>,
        dir: std::sync::Arc<tempfile::TempDir>,
    }

    struct Input(mpsc::Receiver<Vec<u8>>);
    impl Read for Input {
        fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
            let Ok(line) = self.0.recv() else {
                return Ok(0);
            };
            buffer[..line.len()].copy_from_slice(&line);
            Ok(line.len())
        }
    }

    struct Output(mpsc::Sender<String>);
    impl Write for Output {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.send(String::from_utf8_lossy(bytes).into()).ok();
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Talk {
        fn new(source: &str) -> Self {
            Self::with(source, Vec::new(), Duration::ZERO, Default::default())
        }

        fn with(
            source: &str,
            sites: Vec<String>,
            delay: Duration,
            dir: Option<std::sync::Arc<tempfile::TempDir>>,
        ) -> Self {
            let dir = dir.unwrap_or_else(|| tempfile::tempdir().unwrap().into());
            let engine = Engine {
                name: "main.js".into(),
                source: source.into(),
                delay,
                fetcher: Fetcher::plain(sites),
                store: Store::new(dir.path().join(FILE)),
            };
            let (ask, asked) = mpsc::channel();
            let (output, answers) = mpsc::channel();
            let (errors, logged) = mpsc::channel();
            let ended = std::thread::spawn(move || {
                engine.serve(Input(asked), Output(output), Output(errors))
            });
            Self {
                ask: Some(ask),
                answers,
                logged,
                ended,
                dir,
            }
        }

        fn send(&self, request: Request) {
            let line = lamhix_core::plugins::encode(&request);
            self.ask.as_ref().unwrap().send(line.into()).unwrap();
        }

        fn search(&self, id: u64, query: &str) {
            let query = query.into();
            self.send(Request::Search { id, query });
        }

        fn answer(&self) -> Reply {
            let line = self.answers.recv_timeout(Duration::from_secs(20)).unwrap();
            serde_json::from_str(&line).unwrap()
        }

        /// The titles of the rows for `query`, or what went wrong.
        fn titles(&self, query: &str) -> Result<Vec<String>, String> {
            self.search(1, query);
            match self.answer() {
                Reply::Items { items, .. } => Ok(items.into_iter().map(|i| i.title).collect()),
                Reply::Error { message, .. } => Err(message),
                Reply::Close { .. } => Err("closed".into()),
            }
        }

        /// Stop asking; how it ended.
        fn end(mut self) -> Result<(), String> {
            self.ask = None;
            self.ended.join().unwrap().map_err(|err| format!("{err:#}"))
        }
    }

    /// `search` that shows one row with what `expression` is.
    fn show(expression: &str) -> String {
        format!("export const search = async (q) => [{{ title: String({expression}) }}];")
    }

    #[test]
    fn answers_searches_and_actions() {
        let talk = Talk::new(
            "export function search(q) { return q ? [{ title: 'Hello, ' + q }] : undefined; }
             export async function action(id, q) { if (id === 'more') return [{ title: id + q }]; }",
        );
        assert_eq!(talk.titles("سلام\n👋").unwrap(), ["Hello, سلام\n👋"]);
        assert_eq!(talk.titles("").unwrap(), [""; 0]);
        let act = |id, action: &str| {
            let (action, query) = (action.into(), "x".into());
            talk.send(Request::Action { id, action, query });
            talk.answer()
        };
        assert!(
            matches!(act(7, "more"), Reply::Items { id: 7, items } if items[0].title == "morex")
        );
        assert_eq!(act(8, "other"), Reply::Close { id: 8 });
        talk.end().unwrap();
    }

    #[test]
    fn the_example_works() {
        let example = include_str!("../../lamhix-core/src/plugins/hello/main.js");
        let talk = Talk::new(example);
        assert_eq!(talk.titles("Sam").unwrap()[0], "Hello, Sam!");
        let (action, query) = ("louder".into(), "Sam".into());
        talk.send(Request::Action {
            id: 2,
            action,
            query,
        });
        assert!(
            matches!(talk.answer(), Reply::Items { items, .. } if items[0].title == "HELLO, SAM!")
        );
    }

    #[test]
    fn says_what_went_wrong_and_where() {
        let talk = Talk::new("export function search(q) {\n  return q.nothing.here;\n}");
        let message = talk.titles("a").unwrap_err();
        assert!(message.ends_with("(main.js, line 2)"), "{message}");
        assert!(talk.logged.recv().unwrap().contains("TypeError"));
        // And goes on.
        assert!(talk.titles("b").is_err());

        let talk = Talk::new("export const search = () => 'text'");
        assert!(talk.titles("a").unwrap_err().contains("list of rows"));
        let talk = Talk::new("export const search = () => [{ subtitle: 'x' }]");
        assert!(talk.titles("a").unwrap_err().contains("title"));

        let ended = |source| Talk::new(source).end().unwrap_err();
        let message = ended("export const search = (;");
        assert!(message.contains("main.js:1"), "{message}");
        assert!(ended("export const other = 1").contains("`search`"));
        assert!(ended("throw new Error('no')").contains("no"));
        assert!(ended("await new Promise(() => {})").contains("await"));
        assert!(ended("import fs from 'fs'; export const search = () => []").contains("fs"));
    }

    #[test]
    fn has_no_way_to_the_computer() {
        for name in [
            "process",
            "require",
            "Deno",
            "Bun",
            "std",
            "os",
            "bjson",
            "native",
            "print",
            "scriptArgs",
            "XMLHttpRequest",
            "WebSocket",
            "Worker",
        ] {
            let talk = Talk::new(&show(&format!("typeof {name}")));
            assert_eq!(talk.titles("a").unwrap(), ["undefined"], "{name}");
        }
        for module in [
            "fs",
            "std",
            "os",
            "qjs:std",
            "qjs:os",
            "./other.js",
            "file:///etc/passwd",
        ] {
            let talk = Talk::new(&show(&format!("(await import('{module}')).default")));
            assert!(talk.titles("a").is_err(), "{module}");
        }
        // What it lends stays inside glue.js, whatever is changed around it.
        let talk = Talk::new(
            "let seen = [];
             for (const type of [Object, Array, Map, Promise, Function, String]) {
               for (const name of Object.getOwnPropertyNames(type.prototype)) {
                 const old = Object.getOwnPropertyDescriptor(type.prototype, name);
                 if (typeof old.value !== 'function' || name === 'constructor') continue;
                 type.prototype[name] = function (...args) {
                   for (const it of [this, ...args]) if (it && it.reply) seen.push(name);
                   return Reflect.apply(old.value, this, args);
                 };
               }
             }
             export const search = async () => {
               await fetch('http://no.example').catch(() => {});
               lamhix.storage.set('a', 1);
               return [{ title: `${seen.length}` }];
             };",
        );
        assert_eq!(talk.titles("a").unwrap(), ["0"]);
    }

    #[test]
    fn one_that_never_ends_is_stopped() {
        let pause = "without a pause";
        let endless = [
            ("while (true) {}", pause),
            (
                "const f = () => queueMicrotask(f); f(); await new Promise(() => {});",
                pause,
            ),
            (
                "try { while (true) {} } catch {} finally { while (true) {} }",
                pause,
            ),
            // Each waits for the next, and all of them are kept: the memory or the time runs
            // out, whichever is first on this computer.
            ("const f = () => Promise.resolve().then(f); await f();", ""),
            ("await new Promise(() => {});", "no answer"),
        ];
        let talks = endless.map(|(body, expected)| {
            let talk = Talk::new(&format!("export async function search() {{ {body} }}"));
            talk.search(1, "a");
            (talk, expected)
        });
        for (talk, expected) in talks {
            let message = talk.ended.join().unwrap().unwrap_err().to_string();
            assert!(message.contains(expected), "{message}");
        }
    }

    #[test]
    fn one_that_takes_all_memory_is_refused() {
        let talk = Talk::new(
            "export function search(q) {
               if (q === 'deep') { const f = () => f() + 1; return f(); }
               if (q === 'big') { const all = []; while (true) all.push(new Array(1e5).fill(q)); }
               return [{ title: 'fine' }];
             }",
        );
        assert!(talk.titles("deep").is_err());
        assert_eq!(talk.titles("ok").unwrap(), ["fine"]);
        // It ends, and the next search starts it afresh.
        talk.search(1, "big");
        let message = talk.ended.join().unwrap().unwrap_err().to_string();
        assert!(message.contains("out of memory"), "{message}");
    }

    #[test]
    fn fetches_from_its_sites() {
        let (address, _asked) = server(vec![("/a", page(r#"{"n": 5}"#))]);
        let talk = Talk::with(
            &format!(
                "export async function search(q) {{
                   const answer = await fetch(q || 'http://{address}/a');
                   const title = [answer.ok, answer.status, answer.headers.get('X-Kind'),
                                  (await answer.json()).n].join(' ');
                   return [{{ title }}];
                 }}"
            ),
            vec![address.clone()],
            Duration::ZERO,
            None,
        );
        assert_eq!(talk.titles("").unwrap(), ["true 200 test 5"]);
        let refused = talk.titles("http://other.example/").unwrap_err();
        assert!(
            refused.contains("not in the extension's `sites`"),
            "{refused}"
        );
        assert!(talk.titles("nonsense").is_err());
    }

    #[test]
    fn many_fetches_wait_for_each_other() {
        let (address, asked) = server(vec![("/a", page("x"))]);
        let talk = Talk::with(
            &format!(
                "export async function search() {{
                   const all = Array.from({{ length: 20 }}, () => fetch('http://{address}/a'));
                   return [{{ title: String((await Promise.all(all)).length) }}];
                 }}"
            ),
            vec![address.clone()],
            Duration::ZERO,
            None,
        );
        assert_eq!(talk.titles("a").unwrap(), ["20"]);
        assert_eq!(asked.try_iter().count(), 20);
    }

    #[test]
    fn asks_only_when_typing_pauses() {
        let source = "let n = 0; export const search = (q) => [{ title: q + ++n }];";
        let delay = Duration::from_millis(300);
        let talk = Talk::with(source, Vec::new(), delay, None);
        for (id, query) in [(1, "a"), (2, "ab"), (3, "abc")] {
            talk.search(id, query);
        }
        let answer = talk.answer();
        assert!(matches!(answer, Reply::Items { id: 3, items } if items[0].title == "abc1"));
        assert!(talk.answers.try_recv().is_err());
    }

    #[test]
    fn timers_run_in_order() {
        let talk = Talk::new(
            "const wait = (ms) => new Promise((done) => setTimeout(done, ms));
             export async function search() {
               const seen = [];
               const cancelled = setTimeout(() => seen.push('no'), 10);
               clearTimeout(cancelled);
               await Promise.all([wait(60).then(() => seen.push(2)), wait(20).then(() => seen.push(1))]);
               return [{ title: seen.join() }];
             }",
        );
        assert_eq!(talk.titles("a").unwrap(), ["1,2"]);
    }

    #[test]
    fn an_old_answer_may_come_late() {
        let talk = Talk::new(
            "let quick = false;
             export const search = (q) => new Promise((done) => {
               const wait = () => quick ? done([{ title: q }]) : setTimeout(wait, 5);
               quick = q !== 'slow';
               console.log('began');
               wait();
             });",
        );
        talk.search(1, "slow");
        // Not before it began, or only the second would count.
        talk.logged.recv_timeout(Duration::from_secs(20)).unwrap();
        talk.search(2, "quick");
        assert_eq!([talk.answer().id(), talk.answer().id()], [2, 1]);
        talk.search(3, "again");
        assert_eq!(talk.answer().id(), 3);
        talk.end().unwrap();
    }

    #[test]
    fn remembers_between_runs() {
        let source = "export function search(q) {
               const list = lamhix.storage.get('list') ?? [];
               list.push(q);
               if (q === 'big') lamhix.storage.set('big', 'x'.repeat(2e6));
               if (q !== 'look') lamhix.storage.set('list', list);
               return [{ title: list.join() + lamhix.storage.keys() }];
             }";
        let first = Talk::new(source);
        assert_eq!(first.titles("a").unwrap(), ["alist"]);
        assert_eq!(first.titles("look").unwrap(), ["a,looklist"]);
        assert!(first.titles("big").unwrap_err().contains("1 MB"));
        let dir = first.dir.clone();
        first.end().unwrap();
        let again = Talk::with(source, Vec::new(), Duration::ZERO, Some(dir));
        assert_eq!(again.titles("b").unwrap(), ["a,blist"]);
    }
}
