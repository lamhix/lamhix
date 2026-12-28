//! Turning files into other kinds: what is chosen, how far it is, and what came of it. It
//! goes on when the launcher is closed, and a notification says when it is over.
//! `lamhix_core::convert` knows what becomes what.

pub mod ffmpeg;
pub mod pictures;
pub mod print;
pub mod sheets;
pub mod work;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use lamhix_core::convert::{self, Job, Kind, Target, Wish, size};

use work::Stop;

/// How large a file is shown, at twice its size for sharp screens.
const SHOWN: (u32, u32) = (560, 240);

/// One file, before.
pub struct Original {
    pub path: PathBuf,
    pub size: u64,
}

/// How a file looks, and how large it really is; nothing for a page.
#[derive(Clone)]
pub struct Look {
    pub image: Arc<gpui::RenderImage>,
    pub size: (u32, u32),
}

pub enum Step {
    Waiting,
    /// From 0 to 1; `None` where nobody knows.
    Working(Option<f32>),
    Done(u64),
    Failed(String),
}

/// A copy to make, or one that was made.
pub struct Part {
    pub job: Job,
    /// Together, of all it is made from.
    pub before: u64,
    pub step: Step,
}

pub enum State {
    Choosing,
    /// It takes FFmpeg, which isn't there: one press gets it.
    NeedsFfmpeg,
    Getting(f32),
    Working,
    Done,
    /// Nothing was tried yet that could have failed for one file alone.
    Problem(String),
}

pub struct Conversion {
    pub files: Vec<Original>,
    /// What they can become.
    pub targets: Vec<Target>,
    pub wish: Wish,
    pub state: State,
    pub parts: Vec<Part>,
    /// The first file, and its copy.
    pub before: Option<Look>,
    pub after: Option<Look>,
    /// Whether somebody is looking.
    pub shown: bool,
    stop: Arc<Stop>,
    task: Option<Task<()>>,
    look: Option<Task<()>>,
}

/// The last one, to go back to while it works.
#[derive(Default)]
struct Current(Option<Entity<Conversion>>);
impl Global for Current {}

/// The one that is under way.
pub fn working(cx: &App) -> Option<Entity<Conversion>> {
    let current = cx.try_global::<Current>()?.0.clone()?;
    current.read(cx).is_busy().then_some(current)
}

/// Get ready to turn `files` into something: `wish`, if that was said already.
pub fn new(files: Vec<PathBuf>, wish: Option<Wish>, cx: &mut App) -> Entity<Conversion> {
    let conversion = cx.new(|cx| {
        let targets = convert::targets_of(&files);
        let original = |path: PathBuf| Original {
            size: path.metadata().map_or(0, |about| about.len()),
            path,
        };
        let first = targets.first().copied().unwrap_or(Target::Smaller);
        let mut conversion = Conversion {
            files: files.into_iter().map(original).collect(),
            targets,
            wish: Wish::new(first),
            state: State::Choosing,
            parts: Vec::new(),
            before: None,
            after: None,
            shown: true,
            stop: Arc::default(),
            task: None,
            look: None,
        };
        if let Some(wish) = wish {
            conversion.wish = wish.of(&conversion.paths());
        }
        if let Some(first) = conversion.files.first() {
            let looking = look(first.path.clone(), cx);
            conversion.look = Some(cx.spawn(async move |this, cx| {
                let look = looking.await;
                this.update(cx, |this: &mut Conversion, cx| {
                    this.before = look;
                    cx.notify();
                })
                .ok();
            }));
        }
        conversion
    });
    cx.set_global(Current(Some(conversion.clone())));
    conversion
}

/// What a picture or a video looks like.
fn look(path: PathBuf, cx: &App) -> Task<Option<Look>> {
    cx.background_spawn(async move {
        let small = |path: &Path| pictures::small(path, SHOWN.0, SHOWN.1);
        let kind = convert::kind(&path)?;
        if kind == Kind::Picture
            && let Some((image, size)) = small(&path)
        {
            return Some(Look { image, size });
        }
        if kind == Kind::Pdf {
            let drawn = work::first_page(&path, SHOWN)?;
            let (image, _) = small(&drawn.0)?;
            // Its size is that of paper, not of a picture.
            return Some(Look {
                image,
                size: (0, 0),
            });
        }
        if !matches!(kind, Kind::Picture | Kind::Video) {
            return None;
        }
        // Any will do for one frame.
        let program = ffmpeg::any()?;
        let about = ffmpeg::about(&program, &path);
        let picture = about.picture?;
        let frame = ffmpeg::frame(&program, &path, about.seconds.unwrap_or(0.), SHOWN.0)?;
        let (image, _) = pictures::small_of(&frame, SHOWN.0, SHOWN.1)?;
        let size = (picture.width, picture.height);
        Some(Look { image, size })
    })
}

impl Conversion {
    pub fn is_busy(&self) -> bool {
        matches!(self.state, State::Getting(_) | State::Working)
    }

    /// The copies there are.
    pub fn copies(&self) -> Vec<PathBuf> {
        let done = self.parts.iter();
        let done = done.filter(|part| matches!(part.step, Step::Done(_)));
        done.map(|part| part.job.copy.clone()).collect()
    }

    /// How far all of it is, from 0 to 1.
    pub fn progress(&self) -> f32 {
        let part = |part: &Part| match part.step {
            Step::Waiting => 0.,
            Step::Working(far) => far.unwrap_or(0.),
            Step::Done(_) | Step::Failed(_) => 1.,
        };
        let all: f32 = self.parts.iter().map(part).sum();
        all / self.parts.len().max(1) as f32
    }

    /// Choose something else, once the last is over.
    pub fn choose(&mut self, wish: Wish, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let wish = wish.of(&self.paths());
        let other = wish != self.wish;
        self.wish = wish;
        if other && !matches!(self.state, State::Choosing) {
            self.state = State::Choosing;
            self.parts.clear();
            self.after = None;
        }
        cx.notify();
    }

    /// Whether files can become what is chosen. Something may be typed that they can't.
    /// The files to convert.
    pub fn paths(&self) -> Vec<PathBuf> {
        self.files.iter().map(|file| file.path.clone()).collect()
    }

    pub fn is_possible(&self) -> bool {
        self.targets.contains(&self.wish.target)
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.stop.stop();
        self.task = None;
        self.state = State::Choosing;
        self.parts.clear();
        log::info!("conversion stopped");
        cx.notify();
    }

    /// Do it. `get`: FFmpeg may be got if it takes that.
    pub fn start(&mut self, get: bool, cx: &mut Context<Self>) {
        if self.is_busy() || self.files.is_empty() || !self.is_possible() {
            return;
        }
        let files = self.paths();
        let sizes: std::collections::HashMap<PathBuf, u64> = self
            .files
            .iter()
            .map(|file| (file.path.clone(), file.size))
            .collect();
        let wish = self.wish;
        self.stop = Arc::default();
        self.after = None;
        self.parts.clear();
        self.state = State::Working;
        let stop = self.stop.clone();
        log::info!("converting {} files to {:?}", files.len(), wish.target);
        self.task = Some(cx.spawn(async move |this, cx| {
            let plan = cx.background_spawn(async move { plan(&files, wish) });
            let (jobs, mut program, needs) = plan.await;
            if needs && program.is_none() {
                if !get {
                    log::info!("it takes FFmpeg");
                    set(&this, State::NeedsFfmpeg, cx);
                    return;
                }
                match fetched(&this, stop.clone(), cx).await {
                    Ok(got) => program = Some(got),
                    Err(problem) => return set(&this, State::Problem(problem), cx),
                }
            }
            let part = |job: &Job| Part {
                before: job.sources.iter().filter_map(|path| sizes.get(path)).sum(),
                job: job.clone(),
                step: Step::Waiting,
            };
            let parts: Vec<Part> = jobs.iter().map(part).collect();
            this.update(cx, |this, cx| {
                this.parts = parts;
                this.state = State::Working;
                cx.notify();
            })
            .ok();
            let told = work_on(jobs, program, stop);
            while let Ok((at, news)) = told.recv().await {
                let heard = this.update(cx, |this, cx| this.hear(at, news, cx));
                if heard.is_err() {
                    return;
                }
            }
            this.update(cx, |this, cx| this.finish(cx)).ok();
        }));
        cx.notify();
    }

    fn hear(&mut self, at: usize, news: News, cx: &mut Context<Self>) {
        let Some(part) = self.parts.get_mut(at) else {
            return;
        };
        part.step = match news {
            News::Far(far) => Step::Working(far),
            News::Over(Ok((copy, size))) => {
                log::info!("converted to {} ({size} bytes)", convert::ending(&copy));
                part.job.copy = copy;
                Step::Done(size)
            }
            News::Over(Err(problem)) => {
                log::warn!("not converted: {problem}");
                Step::Failed(problem)
            }
        };
        cx.notify();
    }

    fn finish(&mut self, cx: &mut Context<Self>) {
        self.state = State::Done;
        let copies = self.copies();
        log::info!("conversion over: {} of {}", copies.len(), self.parts.len());
        if !self.shown {
            let (title, body) = self.told();
            crate::native::notify(title, body);
        }
        if let Some(first) = copies.first() {
            let looking = look(first.clone(), cx);
            self.look = Some(cx.spawn(async move |this, cx| {
                let look = looking.await;
                this.update(cx, |this, cx| {
                    this.after = look;
                    cx.notify();
                })
                .ok();
            }));
        }
        cx.notify();
    }

    /// What came of it, for somebody who isn't looking.
    fn told(&self) -> (String, String) {
        let name = |path: &Path| {
            path.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        };
        if let [part] = &self.parts[..] {
            return match &part.step {
                Step::Failed(problem) => (
                    format!("{} wasn't converted", name(&part.job.sources[0])),
                    problem.clone(),
                ),
                Step::Done(after) => {
                    let less = convert::compared(part.before, *after);
                    let less = less.map(|less| format!(", {less}")).unwrap_or_default();
                    (
                        format!("{} is ready", name(&part.job.copy)),
                        size(*after) + &less,
                    )
                }
                _ => (String::new(), String::new()),
            };
        }
        let (done, all) = (self.copies().len(), self.parts.len());
        let title = match done == all {
            true => format!("{all} files are ready"),
            false => format!("{done} of {all} files are ready"),
        };
        (title, "They are beside the originals.".into())
    }
}

fn set(this: &gpui::WeakEntity<Conversion>, state: State, cx: &mut gpui::AsyncApp) {
    this.update(cx, |this, cx| {
        this.state = state;
        if !this.shown
            && let State::Problem(problem) = &this.state
        {
            crate::native::notify("Not converted".into(), problem.clone());
        }
        cx.notify();
    })
    .ok();
}

/// What to do, with which FFmpeg, and whether it takes one.
fn plan(files: &[PathBuf], wish: Wish) -> (Vec<Job>, Option<PathBuf>, bool) {
    let folder = dirs::download_dir()
        .or_else(dirs::home_dir)
        .unwrap_or_default();
    let jobs = convert::jobs(files, wish, &folder);
    let needs = |job: &&Job| {
        job.sources
            .iter()
            .any(|path| convert::needs_ffmpeg(path, job.wish))
    };
    let hard: Vec<&Job> = jobs.iter().filter(needs).collect();
    let program = (!hard.is_empty()).then(|| ffmpeg::find(&hard)).flatten();
    let needs = !hard.is_empty();
    (jobs, program, needs)
}

async fn fetched(
    this: &gpui::WeakEntity<Conversion>,
    stop: Arc<Stop>,
    cx: &mut gpui::AsyncApp,
) -> Result<PathBuf, String> {
    set(this, State::Getting(0.), cx);
    let (sender, told) = async_channel::unbounded();
    std::thread::spawn(move || {
        let got = ffmpeg::get(&stop, |far| {
            let _ = sender.send_blocking(Err(far));
        });
        let _ = sender.send_blocking(Ok(got));
    });
    while let Ok(news) = told.recv().await {
        match news {
            Err(far) => set(this, State::Getting(far), cx),
            Ok(Ok(program)) => return Ok(program),
            Ok(Err(err)) => {
                log::warn!("could not get FFmpeg: {err:#}");
                break;
            }
        }
    }
    Err("FFmpeg could not be downloaded. Look at your internet connection and try again.".into())
}

enum News {
    Far(Option<f32>),
    Over(Result<work::Made, String>),
}

/// Do `jobs` on threads of their own, a few at a time.
fn work_on(
    jobs: Vec<Job>,
    program: Option<PathBuf>,
    stop: Arc<Stop>,
) -> async_channel::Receiver<(usize, News)> {
    // A video takes all processors by itself.
    let kinds = jobs.iter().filter_map(|job| convert::kind(&job.sources[0]));
    let heavy = kinds.into_iter().any(|kind| kind == Kind::Video);
    let processors = std::thread::available_parallelism().map_or(2, |count| count.get());
    let at_once = if heavy {
        1
    } else {
        (processors / 2).clamp(1, 4)
    };
    let (sender, told) = async_channel::unbounded();
    let waiting = Arc::new(Mutex::new(jobs.into_iter().enumerate()));
    for _ in 0..at_once {
        let (sender, waiting) = (sender.clone(), waiting.clone());
        let (program, stop) = (program.clone(), stop.clone());
        std::thread::spawn(move || {
            loop {
                let next = waiting.lock().unwrap().next();
                let Some((at, job)) = next.filter(|_| !stop.is_stopped()) else {
                    return;
                };
                let say = |news| sender.send_blocking((at, news)).is_ok();
                say(News::Far(None));
                let mut said = 0.;
                let done = work::run(&job, program.as_deref(), &stop, |far| {
                    // The window needn't be drawn for less.
                    if far - said >= 0.01 {
                        said = far;
                        say(News::Far(Some(far)));
                    }
                });
                if !say(News::Over(done)) {
                    return;
                }
            }
        });
    }
    told
}

/// `lamhix convert FILE… to mp3`: without the window.
pub fn command_line(args: &[String]) -> i32 {
    const USAGE: &str = "usage: lamhix convert [--download] FILE… to KIND [under SIZE]\n\
        for example: lamhix convert film.mov to mp4 under 25mb\n\
        --download gets FFmpeg first if it takes that and there is none";
    let get = args.first().is_some_and(|arg| arg == "--download");
    let args = if get { &args[1..] } else { args };
    // The files are those until the words that say what to do.
    let split = (1..args.len()).find_map(|at| {
        let wish = convert::understood(&args[at..].join(" "))?;
        Some((&args[..at], wish))
    });
    let Some((files, wish)) = split else {
        eprintln!("{USAGE}");
        return 2;
    };
    let files = match files {
        [files @ .., to] if to == "to" => files,
        files => files,
    };
    let absolute = |file: &String| std::path::absolute(file).unwrap_or_else(|_| file.into());
    let files: Vec<PathBuf> = files.iter().map(absolute).collect();
    let wish = wish.of(&files);
    if !convert::targets_of(&files).contains(&wish.target) {
        match wish.is_already(&files) {
            true => eprintln!("They are that already."),
            false => eprintln!("They can't become that."),
        }
        return 1;
    }
    let (jobs, mut program, needs) = plan(&files, wish);
    if needs && program.is_none() {
        if !get {
            eprintln!("This takes FFmpeg. Add --download after `convert` to get it.");
            return 1;
        }
        match ffmpeg::get(&Stop::default(), |_| {}) {
            Ok(got) => program = Some(got),
            Err(err) => {
                eprintln!("FFmpeg could not be downloaded: {err:#}");
                return 1;
            }
        }
    }
    let before = |job: &Job| job.sources.iter().map(|path| work::size(path)).sum();
    let befores: Vec<u64> = jobs.iter().map(before).collect();
    let names: Vec<String> = jobs
        .iter()
        .map(|job| job.sources[0].display().to_string())
        .collect();
    let told = work_on(jobs, program, Arc::default());
    let mut failed = 0;
    while let Ok((at, news)) = told.recv_blocking() {
        match news {
            News::Far(_) => {}
            News::Over(Ok((copy, after))) => {
                let less = convert::compared(befores[at], after);
                let less = less.map(|less| format!(", {less}")).unwrap_or_default();
                println!("{} ({}{less})", copy.display(), size(after));
            }
            News::Over(Err(problem)) => {
                eprintln!("{}: {problem}", names[at]);
                failed = 1;
            }
        }
    }
    failed
}
