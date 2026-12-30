use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;

use anyhow::Context as _;
use lamhix_core::convert::{Job, fetch, ffmpeg};
use lamhix_core::update;

use super::work::{Stop, quietly};

fn folder() -> Option<PathBuf> {
    Some(lamhix_core::data_dir()?.join("ffmpeg"))
}

pub fn own() -> Option<PathBuf> {
    folder()
        .map(|folder| folder.join(fetch::PROGRAM))
        .filter(|program| program.is_file())
}

fn installed() -> Option<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let more = [
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/usr/bin",
        "/snap/bin",
    ];
    let more = more.iter().filter(|_| cfg!(unix)).map(PathBuf::from);
    std::env::split_paths(&path)
        .chain(more)
        .map(|folder| folder.join(fetch::PROGRAM))
        .find(|program| program.is_file())
}

pub fn find(jobs: &[&Job]) -> Option<PathBuf> {
    if let Some(own) = own() {
        return Some(own);
    }
    let program = installed()?;
    let ask = |what: &str| {
        let asked = quietly(&program).args(["-hide_banner", what]).output();
        let text = asked.ok().map(|told| told.stdout).unwrap_or_default();
        String::from_utf8_lossy(&text).into_owned()
    };
    let version = quietly(&program).arg("-version").output().ok()?.stdout;
    let version = String::from_utf8_lossy(&version).into_owned();
    let encoders = ask("-encoders");
    let can = jobs
        .iter()
        .all(|job| ffmpeg::can_do(job, &version, &encoders));
    if !can {
        log::info!("{} can't do all of it", program.display());
    }
    can.then_some(program)
}

pub fn any() -> Option<PathBuf> {
    own().or_else(installed)
}

pub fn frame(program: &Path, source: &Path, seconds: f64, width: u32) -> Option<Vec<u8>> {
    let mut command = quietly(program);
    command.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    if seconds > 0. {
        command.args(["-ss", &format!("{:.2}", (seconds / 10.).min(5.))]);
    }
    command.arg("-i").arg(source);
    command.args([
        "-frames:v",
        "1",
        "-vf",
        &format!("scale='min({width},iw)':-2"),
    ]);
    command.args(["-f", "image2pipe", "-c:v", "png", "-"]);
    let made = command.output().ok()?;
    (!made.stdout.is_empty()).then_some(made.stdout)
}

pub fn get(stop: &Stop, mut told: impl FnMut(f32)) -> anyhow::Result<PathBuf> {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(own) = own() {
        return Ok(own);
    }
    let build = fetch::build().context("There is none for this kind of computer.")?;
    let folder = folder().context("There is no folder for it.")?;
    std::fs::create_dir_all(&folder)?;
    let name = build.url.rsplit('/').next().unwrap_or("ffmpeg.zip");
    let archive = folder.join(name);
    let made = (|| {
        log::info!("getting {}", build.url);
        let response = crate::net::agent().get(&build.url).call()?;
        let length = response.body().content_length().unwrap_or(u64::MAX);
        let mut body = response.into_body().into_reader();
        let mut file = std::fs::File::create(&archive)?;
        let mut part = vec![0; 1 << 16];
        let (mut done, mut said) = (0u64, 0u64);
        loop {
            let count = body.read(&mut part)?;
            if count == 0 {
                break;
            }
            anyhow::ensure!(!stop.is_stopped(), "stopped");
            file.write_all(&part[..count])?;
            done += count as u64;
            if done * 100 / length > said {
                said = done * 100 / length;
                told(said as f32 / 100. * 0.95);
            }
        }
        file.sync_all()?;
        drop(file);
        let right = update::sha256_file(&archive)? == build.sha256;
        anyhow::ensure!(right, "What came isn't what was asked for.");
        let program = folder.join(fetch::PROGRAM);
        let new = folder.join("new");
        fetch::unpack(&archive, &new)?;
        std::fs::rename(&new, &program)?;
        log::info!("FFmpeg is there");
        Ok(program)
    })();
    let _ = std::fs::remove_file(&archive);
    if made.is_err() {
        let _ = std::fs::remove_file(folder.join("new"));
    }
    made
}

pub fn remove() -> std::io::Result<()> {
    match folder() {
        Some(folder) => std::fs::remove_dir_all(folder),
        None => Ok(()),
    }
}

pub fn about(program: &Path, source: &Path) -> ffmpeg::About {
    let asked = quietly(program)
        .args(ffmpeg::ask_about(source))
        .stdin(Stdio::null())
        .output();
    let told = asked.map(|told| told.stderr).unwrap_or_default();
    ffmpeg::about(&String::from_utf8_lossy(&told))
}
