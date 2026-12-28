//! Doing one conversion, start to end, on a thread of its own. The copy is written under
//! another name first, so that nobody finds half of one.
//!
//! What Lamhix converts itself is done by a second copy of it, `lamhix convert-one`: a
//! damaged file may bring a reader down, and stopping is ending it.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use lamhix_core::convert::{
    self, Job, Kind, Target, documents, ffmpeg, page, pdf, subtitles, tables,
};

use super::{pictures, print, sheets};

/// The first argument of the copy of Lamhix that converts.
pub const ONE: &str = "convert-one";

/// Before the file and the size, to only see what is on its first page.
pub const LOOK: &str = "convert-look";

/// Ends what is under way.
#[derive(Default)]
pub struct Stop {
    stopped: AtomicBool,
    running: Mutex<Vec<Child>>,
}

impl Stop {
    pub fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        for child in self.running.lock().unwrap().iter_mut() {
            let _ = child.kill();
        }
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// The same as [`Self::run`], but it is ended after `longest`.
    pub fn run_for(
        &self,
        command: Command,
        longest: Duration,
        is_done: impl Fn() -> bool + Send,
    ) -> Result<(), String> {
        let (over, waits) = std::sync::mpsc::channel::<()>();
        let started = Mutex::new(None);
        std::thread::scope(|scope| {
            let started = &started;
            scope.spawn(move || {
                let since = std::time::Instant::now();
                loop {
                    let late = waits.recv_timeout(Duration::from_millis(250));
                    if late != Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
                        return;
                    }
                    if is_done() {
                        break;
                    }
                    if since.elapsed() > longest {
                        log::warn!("it takes too long and is stopped");
                        break;
                    }
                }
                let mut running = self.running.lock().unwrap();
                let id = *started.lock().unwrap();
                if let Some(child) = running.iter_mut().find(|child| Some(child.id()) == id) {
                    let _ = child.kill();
                }
            });
            let done = self.run_known(command, |_| {}, |id| *started.lock().unwrap() = Some(id));
            drop(over);
            done
        })
    }

    /// Run `command` to its end, reading each line it says. Its last words if it failed.
    fn run(&self, command: Command, said: impl FnMut(&str)) -> Result<(), String> {
        self.run_known(command, said, |_| {})
    }

    fn run_known(
        &self,
        mut command: Command,
        mut said: impl FnMut(&str),
        started: impl FnOnce(u32),
    ) -> Result<(), String> {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        let mut child = command.spawn().map_err(|err| {
            log::warn!("could not start {:?}: {err}", command.get_program());
            "It could not be started.".to_string()
        })?;
        #[cfg(windows)]
        on_any_core(&child);
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let id = child.id();
        started(id);
        self.running.lock().unwrap().push(child);
        if self.is_stopped() {
            self.stop();
        }
        // It would wait for somebody to read what it complains about.
        let complaints = std::thread::spawn(move || {
            let mut text = Vec::new();
            let _ = err.map(|err| err.take(1 << 20).read_to_end(&mut text));
            String::from_utf8_lossy(&text).into_owned()
        });
        for line in out
            .map(BufReader::new)
            .into_iter()
            .flat_map(|out| out.lines())
        {
            said(&line.unwrap_or_default());
        }
        let complaints = complaints.join().unwrap_or_default();
        let child = {
            let mut running = self.running.lock().unwrap();
            let at = running.iter().position(|child| child.id() == id);
            at.map(|at| running.remove(at))
        };
        let done = child.and_then(|mut child| child.wait().ok());
        match done.is_some_and(|status| status.success()) {
            true => Ok(()),
            false => Err(complaints),
        }
    }
}

/// `program` without a window of its own.
pub fn quietly(program: &Path) -> Command {
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.stdin(Stdio::null());
    command
}

/// The same after everything else that wants the processor: the computer stays quick.
fn in_background(program: &Path) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const NO_WINDOW_AND_BELOW_NORMAL: u32 = 0x0800_0000 | 0x4000;
        let mut command = quietly(program);
        command.creation_flags(NO_WINDOW_AND_BELOW_NORMAL);
        command
    }
    #[cfg(unix)]
    {
        // It becomes the program, so stopping it stops that.
        let mut command = quietly(Path::new("nice"));
        command.args(["-n", "10"]).arg(program);
        command
    }
}

/// Windows keeps what has no window on the slow cores of a processor that has two kinds. With
/// those busy it would wait there for minutes while the fast ones have nothing to do.
#[cfg(windows)]
fn on_any_core(child: &Child) {
    use std::os::windows::io::AsRawHandle as _;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Threading::{
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE, ProcessPowerThrottling, SetProcessInformation,
    };
    let never_slow = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: 0,
    };
    let set = unsafe {
        SetProcessInformation(
            HANDLE(child.as_raw_handle()),
            ProcessPowerThrottling,
            (&raw const never_slow).cast(),
            size_of_val(&never_slow) as u32,
        )
    };
    if let Err(err) = set {
        log::debug!("it stays where Windows puts it: {err}");
    }
}

/// A name beside `copy` that says whose it is, with the same ending: FFmpeg goes by that.
fn unfinished(copy: &Path, ending: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    let dot = if ending.is_empty() { "" } else { "." };
    copy.with_file_name(format!(
        ".lamhix-{}-{next}{dot}{ending}",
        std::process::id()
    ))
}

fn remove(path: &Path) {
    let _ = match path.is_dir() {
        true => std::fs::remove_dir_all(path),
        false => std::fs::remove_file(path),
    };
}

/// How large a file is, or all in a folder.
pub fn size(path: &Path) -> u64 {
    match path.read_dir() {
        Ok(files) => files.flatten().map(|file| size(&file.path())).sum(),
        Err(_) => path.metadata().map_or(0, |about| about.len()),
    }
}

/// A copy that was made: where it is, and how large.
pub type Made = (PathBuf, u64);

/// Do `job`. `told` hears how far it is, from 0 to 1.
pub fn run(
    job: &Job,
    program: Option<&Path>,
    stop: &Stop,
    mut told: impl FnMut(f32),
) -> Result<Made, String> {
    if let Some(gone) = job.sources.iter().find(|source| !source.is_file()) {
        let name = gone.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("{name} is no longer there."));
    }
    let ending = convert::ending(&job.copy);
    let unfinished = unfinished(&job.copy, &ending);
    let mut steps = Vec::new();
    let done = make(job, program, stop, &unfinished, &mut steps, &mut told);
    steps.iter().for_each(|step| remove(step));
    let done = done.and_then(|()| {
        let (made, before) = (size(&unfinished), size(&job.sources[0]));
        if made == 0 {
            return Err("It could not be converted.".into());
        }
        let smaller = job.wish.target == Target::Smaller;
        if smaller && made >= before {
            return Err("It is as small as it gets already.".into());
        }
        if job.wish.limit.is_some_and(|limit| made > limit) {
            return Err("It can't be made that small.".into());
        }
        // Several files where one was expected (a table for each sheet) are in a folder.
        // Something may also have taken the name meanwhile.
        let copy = match unfinished.is_dir() {
            true => convert::free(&job.copy.with_extension("")),
            false => convert::free(&job.copy),
        };
        std::fs::rename(&unfinished, &copy)
            .map_err(|err| format!("The copy can't be written: {err}"))?;
        Ok((copy, made))
    });
    if done.is_err() {
        remove(&unfinished);
    }
    done
}

fn make(
    job: &Job,
    program: Option<&Path>,
    stop: &Stop,
    copy: &Path,
    steps: &mut Vec<PathBuf>,
    told: &mut impl FnMut(f32),
) -> Result<(), String> {
    const NO_PROGRAM: &str = "FFmpeg is missing.";
    let one = |source: &Path, target: Target| Job {
        sources: vec![source.into()],
        wish: convert::Wish::new(target),
        copy: copy.into(),
    };
    let source = &job.sources[0];
    if convert::kind(source) == Some(Kind::Document) && job.wish.target == Target::Pdf {
        let folder = unfinished(&std::env::temp_dir().join("print"), "");
        steps.push(folder.clone());
        return print::to_pdf(source, copy, stop, &folder, |page| {
            let job = Job {
                copy: page.into(),
                ..job.clone()
            };
            itself(&job, stop, &mut |_| {})
        });
    }
    let in_steps = job.wish.target.joins(source) || job.wish.target == Target::Ico;
    if !in_steps && convert::needs_ffmpeg(&job.sources[0], job.wish) {
        return with_ffmpeg(job, program.ok_or(NO_PROGRAM)?, stop, copy, told);
    }
    // What Lamhix can't read itself becomes a picture that it can.
    let mut job = job.clone();
    for source in &mut job.sources {
        let foreign = convert::kind(source) == Some(Kind::Picture)
            && convert::needs_ffmpeg(source, convert::Wish::new(Target::Png));
        if foreign {
            let step = unfinished(copy, "png");
            steps.push(step.clone());
            let program = program.ok_or(NO_PROGRAM)?;
            with_ffmpeg(&one(source, Target::Png), program, stop, &step, &mut |_| {})?;
            *source = step;
        }
        #[cfg(target_os = "macos")]
        if ["heic", "heif"].contains(&&*convert::ending(source)) {
            let step = unfinished(copy, "png");
            steps.push(step.clone());
            let mut sips = quietly(Path::new("/usr/bin/sips"));
            sips.args(["-s", "format", "png"])
                .arg(&*source)
                .arg("--out")
                .arg(&step);
            stop.run(sips, |_| {})
                .map_err(|_| "It can't be read. It may be damaged.".to_string())?;
            *source = step;
        }
    }
    job.copy = copy.into();
    itself(&job, stop, told)
}

/// By a second copy of Lamhix.
fn itself(job: &Job, stop: &Stop, told: &mut impl FnMut(f32)) -> Result<(), String> {
    let failed = |err: &dyn std::fmt::Display| {
        log::warn!("could not convert: {err}");
        "It could not be converted.".to_string()
    };
    let ours = std::env::current_exe().map_err(|err| failed(&err))?;
    let file = tempfile_with(&serde_json::to_vec(job).map_err(|err| failed(&err))?)
        .map_err(|err| failed(&err))?;
    let mut command = in_background(&ours);
    command.arg(ONE).arg(&file.0);
    let mut problem = None;
    let done = stop.run(command, |line| {
        if let Some(said) = line.strip_prefix("problem: ") {
            problem = Some(said.to_string());
        }
        if let Some(Ok(far)) = line.strip_prefix("far: ").map(str::parse) {
            told(far);
        }
    });
    drop(file);
    match (done, problem) {
        (Ok(()), _) => Ok(()),
        (Err(_), Some(problem)) => Err(problem),
        (Err(err), None) => Err(failed(&err.trim())),
    }
}

/// A file with `bytes`, gone with the value.
pub struct Note(pub PathBuf);

impl Drop for Note {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn tempfile_with(bytes: &[u8]) -> std::io::Result<Note> {
    let path = unfinished(&std::env::temp_dir().join("job"), "json");
    let mut file = std::fs::File::create_new(&path)?;
    let note = Note(path);
    file.write_all(bytes)?;
    Ok(note)
}

/// A picture of the first page of a PDF that fits into `size`, gone with the value.
pub fn first_page(source: &Path, size: (u32, u32)) -> Option<Note> {
    let picture = Note(unfinished(&std::env::temp_dir().join("page"), "png"));
    let mut command = in_background(&std::env::current_exe().ok()?);
    command.arg(LOOK).arg(source).arg(&picture.0);
    command.args([size.0.to_string(), size.1.to_string()]);
    let drawn = Stop::default().run_for(command, Duration::from_secs(10), || false);
    drawn.is_ok().then_some(picture)
}

/// `lamhix convert-look FILE PICTURE WIDTH HEIGHT`.
pub fn look(args: &[std::ffi::OsString]) -> i32 {
    let [source, copy, width, height] = args else {
        return 2;
    };
    let side = |side: &std::ffi::OsString| side.to_str()?.parse::<f32>().ok();
    let (Some(width), Some(height)) = (side(width), side(height)) else {
        return 2;
    };
    match sheets::first(Path::new(source), Path::new(copy), width, height) {
        Ok(()) => 0,
        Err(problem) => {
            eprintln!("{problem}");
            1
        }
    }
}

/// `lamhix convert-one FILE`: do the job in the file.
pub fn one(file: &Path) -> i32 {
    let job = std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Job>(&bytes).ok());
    let done = match job {
        Some(job) => convert_here(&job),
        None => Err("It could not be converted.".into()),
    };
    match done {
        Ok(()) => 0,
        Err(problem) => {
            println!("problem: {}", problem.replace(['\n', '\r'], " "));
            1
        }
    }
}

fn convert_here(job: &Job) -> Result<(), String> {
    let source = &job.sources[0];
    let target = job.wish.target;
    let read = |path: &Path| std::fs::read(path).map_err(|err| format!("It can't be read: {err}"));
    let write = |bytes: &[u8]| {
        std::fs::write(&job.copy, bytes).map_err(|err| format!("The copy can't be written: {err}"))
    };
    let failed = |err: std::io::Error| format!("The copies can't be written: {err}");
    match (convert::kind(source), target) {
        (Some(Kind::Picture), Target::Pdf) => pictures::to_pdf(&job.sources, &job.copy),
        (Some(Kind::Picture), Target::NoDetails) => {
            let stripped = convert::details::strip(&read(source)?);
            let (bytes, had_some) = stripped.ok_or("It can't be read. It may be damaged.")?;
            match had_some {
                true => write(&bytes),
                false => Err("There is nothing in it but the picture.".into()),
            }
        }
        (Some(Kind::Picture), _) => pictures::convert(source, job.wish, &job.copy),
        (Some(Kind::Subtitles), _) => write(subtitles::convert(&read(source)?, target)?.as_bytes()),
        (Some(Kind::Table), _) => {
            let bytes = read(source)?;
            let sheets = tables::convert(&bytes, &convert::ending(source), target)?;
            if let [(_, text)] = &sheets[..] {
                return write(text.as_bytes());
            }
            std::fs::create_dir(&job.copy).map_err(failed)?;
            for (at, (name, text)) in sheets.into_iter().enumerate() {
                let name = name.unwrap_or_else(|| format!("Sheet {}", at + 1));
                // What some system doesn't take in a name.
                let name = name.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "-");
                std::fs::write(job.copy.join(name + ".csv"), text).map_err(failed)?;
            }
            Ok(())
        }
        // It is printed from this.
        (Some(Kind::Document), Target::Pdf) => {
            write(page::page(&read(source)?, &convert::ending(source))?.as_bytes())
        }
        (Some(Kind::Document), _) => {
            let text = documents::text(&read(source)?, &convert::ending(source))?;
            write(text.as_bytes())
        }
        (Some(Kind::Pdf), Target::Jpg | Target::Png) => {
            sheets::convert(source, target, &job.copy, |far| println!("far: {far}"))
        }
        (Some(Kind::Pdf), Target::Txt) => write(pdf::text(&read(source)?)?.as_bytes()),
        (Some(Kind::Pdf), Target::Merged) => {
            let files: Result<Vec<_>, _> = job.sources.iter().map(|path| read(path)).collect();
            let merged = pdf::merge(&files?).map_err(|(at, problem)| {
                let name = job.sources[at].file_name().unwrap_or_default();
                format!("{}: {problem}", name.to_string_lossy())
            });
            write(&merged?)
        }
        (Some(Kind::Pdf), Target::Pages) => {
            let pages = pdf::split(&read(source)?)?;
            std::fs::create_dir(&job.copy).map_err(failed)?;
            // "01", so that they stay in order.
            let digits = pages.len().to_string().len();
            for (at, page) in pages.iter().enumerate() {
                let name = format!("Page {:0digits$}.pdf", at + 1);
                std::fs::write(job.copy.join(name), page).map_err(failed)?;
            }
            Ok(())
        }
        _ => Err("It can't become that.".into()),
    }
}

fn with_ffmpeg(
    job: &Job,
    program: &Path,
    stop: &Stop,
    copy: &Path,
    told: &mut impl FnMut(f32),
) -> Result<(), String> {
    let about = super::ffmpeg::about(program, &job.sources[0]);
    let mut less = 1.;
    for turn in 0..ffmpeg::TRIES {
        let mut command = in_background(program);
        command.args(ffmpeg::say(job, &about, copy, less)?);
        let seconds = about.seconds.unwrap_or(0.);
        let done = stop.run(command, |line| {
            if let Some(part) = ffmpeg::progress(line, seconds) {
                // Another turn is a little more of the same.
                told(match turn {
                    0 => part,
                    _ => 0.9 + part * 0.1,
                });
            }
        });
        if let Err(complaints) = done {
            if !stop.is_stopped() {
                log::warn!("FFmpeg: {}", complaints.trim());
            }
            return Err(ffmpeg::problem(&complaints));
        }
        match job.wish.limit {
            Some(limit) if size(copy) > limit => less = ffmpeg::less(less, size(copy), limit),
            _ => return Ok(()),
        }
    }
    Err("It can't be made that small.".into())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_conversion_may_use_the_fast_cores() {
        use std::os::windows::io::AsRawHandle as _;
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::System::Threading::{
            GetProcessInformation, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            ProcessPowerThrottling,
        };
        // It waits for a key.
        let mut command = in_background(Path::new("cmd"));
        command.args(["/c", "pause"]).stdin(Stdio::piped());
        let mut child = command.stdout(Stdio::null()).spawn().unwrap();
        on_any_core(&child);
        let mut state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ..Default::default()
        };
        let read = unsafe {
            GetProcessInformation(
                HANDLE(child.as_raw_handle()),
                ProcessPowerThrottling,
                (&raw mut state).cast(),
                size_of_val(&state) as u32,
            )
        };
        child.kill().unwrap();
        child.wait().unwrap();
        read.unwrap();
        let speed = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
        assert_eq!((state.ControlMask, state.StateMask), (speed, 0));
    }
}
