use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::{Context as _, bail};
use gpui::{App, AppContext as _, AsyncApp, Global};
use lamhix_core::update::{self, Install, Os, Release};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const FIRST_CHECK: Duration = Duration::from_secs(3);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const WITHOUT_A_NETWORK: Duration = Duration::from_secs(5 * 60);
const LOOK: Duration = Duration::from_millis(500);
const HIDDEN_FOR: u32 = 10;

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Unknown,
    Checking,
    Latest,
    Offered {
        version: String,
    },
    FromElsewhere {
        version: String,
        page: Option<String>,
    },
    Getting {
        version: String,
        got: u64,
        size: u64,
    },
    Ready {
        version: String,
    },
    Installing {
        version: String,
    },
    Failed {
        why: String,
    },
}

impl State {
    pub fn title(&self) -> String {
        match self {
            Self::Unknown => format!("Lamhix {VERSION}"),
            Self::Checking => "Checking for updates…".into(),
            Self::Latest => "Lamhix is up to date".into(),
            Self::Offered { version } | Self::FromElsewhere { version, .. } => {
                format!("Lamhix {version} is out")
            }
            Self::Getting { version, .. } => format!("Downloading Lamhix {version}"),
            Self::Ready { version } => format!("Lamhix {version} is ready"),
            Self::Installing { version } => format!("Installing Lamhix {version}…"),
            Self::Failed { .. } => "Could not update Lamhix".into(),
        }
    }

    pub fn detail(&self) -> String {
        const MB: f64 = 1_000_000.;
        match self {
            Self::Unknown => "See if there is a newer version.".into(),
            Self::Checking | Self::Offered { .. } => format!("You have {VERSION}."),
            Self::Latest => format!("{VERSION} is the latest version."),
            Self::FromElsewhere { page: None, .. } => {
                "It comes with the updates of your system.".into()
            }
            Self::FromElsewhere { .. } => "This copy was not installed from a release, so it \
                 can't update itself. The release page has the new one."
                .into(),
            Self::Getting { got, size, .. } => format!(
                "{:.1} of {:.1} MB",
                *got as f64 / MB,
                (*size).max(*got) as f64 / MB
            ),
            Self::Ready { .. } => {
                "Lamhix restarts to finish, now or by itself when you close it.".into()
            }
            Self::Installing { .. } => "It closes, and opens again by itself.".into(),
            Self::Failed { why } => {
                let mut letters = why.chars();
                let first = letters.next().into_iter().flat_map(char::to_uppercase);
                first.chain(letters).collect()
            }
        }
    }

    pub fn verb(&self) -> Option<&'static str> {
        match self {
            Self::Unknown => Some("Check now"),
            Self::Latest => Some("Check again"),
            Self::Offered { .. } => Some("Update now"),
            Self::FromElsewhere { page: Some(_), .. } => Some("Open the page"),
            Self::Ready { .. } => Some("Restart now"),
            Self::Failed { .. } => Some("Try again"),
            _ => None,
        }
    }

    pub fn part(&self) -> Option<f32> {
        match self {
            Self::Getting { got, size, .. } => {
                Some((*got as f32 / (*size).max(1) as f32).clamp(0., 1.))
            }
            Self::Ready { .. } | Self::Installing { .. } => Some(1.),
            _ => None,
        }
    }

    pub fn in_short(&self) -> Option<String> {
        match self {
            Self::Offered { version } | Self::FromElsewhere { version, .. } => {
                Some(format!("{version} is out"))
            }
            Self::Getting { .. } => {
                let part = self.part().unwrap_or_default();
                Some(format!("Updating… {:.0}%", part * 100.))
            }
            Self::Ready { .. } => Some("Update ready · Restart".into()),
            Self::Installing { .. } => Some("Updating…".into()),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct Updater {
    busy: bool,
    told: Option<String>,
    state: State,
    restart_now: bool,
    asked: bool,
    reached: bool,
}
impl Global for Updater {}

pub fn state(cx: &App) -> State {
    let updater = cx.try_global::<Updater>();
    updater.map(|it| it.state.clone()).unwrap_or_default()
}

fn set(state: State, cx: &mut App) {
    cx.default_global::<Updater>().state = state;
}

pub fn init(cx: &mut App) {
    cx.set_global(Updater::default());
    let test_copy = std::env::var_os("LAMHIX_INSTANCE").is_some_and(|i| !i.is_empty());
    if test_copy && std::env::var_os("LAMHIX_UPDATE_API").is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        loop {
            let auto = cx.update(|cx| crate::config::get(cx).auto_update.unwrap_or(true));
            check(false, auto, cx).await;
            let wait = match cx.update(|cx| cx.global::<Updater>().reached) {
                true => EVERY,
                false => WITHOUT_A_NETWORK,
            };
            cx.background_executor().timer(wait).await;
        }
    })
    .detach();
}

pub fn check_now(cx: &mut App) {
    cx.spawn(async move |cx| check(true, false, cx).await)
        .detach();
}

pub fn go_on(cx: &mut App) {
    match state(cx) {
        State::Unknown | State::Latest | State::Failed { .. } => check_now(cx),
        State::Offered { .. } => cx
            .spawn(async move |cx| check(true, true, cx).await)
            .detach(),
        State::FromElsewhere {
            page: Some(page), ..
        } => {
            lamhix_core::open_target(&page).ok();
        }
        State::Ready { .. } => cx.global_mut::<Updater>().restart_now = true,
        _ => {}
    }
}

pub fn announce_updated() {
    crate::native::notify(
        "Lamhix is up to date".into(),
        format!("Updated to {VERSION}."),
    );
}

async fn check(asked: bool, install: bool, cx: &mut AsyncApp) {
    let busy = cx.update(|cx| {
        let updater = cx.global_mut::<Updater>();
        updater.asked |= asked;
        std::mem::replace(&mut updater.busy, true)
    });
    if busy {
        return;
    }
    let before = cx.update(|cx| state(cx));
    let outcome = check_inner(asked, install, cx).await;
    cx.update(|cx| {
        let updater = cx.global_mut::<Updater>();
        updater.busy = false;
        let asked = std::mem::take(&mut updater.asked);
        let Err(err) = outcome else { return };
        log::warn!("update: {err:#}");
        let why = format!("{err:#}");
        set(if asked { State::Failed { why } } else { before }, cx);
    });
}

async fn check_inner(asked: bool, install: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
    cx.update(|cx| set(State::Checking, cx));
    let latest = cx.background_spawn(async { latest() }).await;
    cx.update(|cx| cx.global_mut::<Updater>().reached = latest.is_ok());
    let latest = latest?;
    let Some(release) = latest.filter(|r| update::is_newer(r.version(), VERSION)) else {
        log::info!("update: {VERSION} is the latest");
        cx.update(|cx| set(State::Latest, cx));
        return Ok(());
    };
    let version = release.version().to_string();
    log::info!("update: {version} is out");
    let kind = this_install();
    let first_time = cx.update(|cx| {
        let told = &mut cx.global_mut::<Updater>().told;
        told.replace(version.clone()).as_deref() != Some(&version)
    });
    let tell = |text: &str| {
        if first_time && !asked {
            crate::native::notify(format!("Lamhix {version} is out"), text.to_string());
        }
    };
    if !kind.can_update() {
        let page = (kind != Install::LinuxPackage).then(|| release.html_url.clone());
        let found = State::FromElsewhere {
            version: version.clone(),
            page,
        };
        tell(&found.detail());
        cx.update(|cx| set(found, cx));
        return Ok(());
    }
    let auto = cx.update(|cx| crate::config::get(cx).auto_update.unwrap_or(true));
    if !install && !(asked && auto) {
        tell("Type \u{201c}Check for Updates\u{201d} in Lamhix to install it.");
        cx.update(|cx| set(State::Offered { version }, cx));
        return Ok(());
    }
    if last_installed().as_deref() == Some(version.as_str()) {
        bail!("{version} was installed already, but this copy says it is {VERSION}");
    }
    let file = get_file(&release, cx).await?;
    log::info!("update: {version} is here");
    cx.update(|cx| {
        cx.global_mut::<Updater>().restart_now = false;
        set(
            State::Ready {
                version: version.clone(),
            },
            cx,
        );
    });
    wait_for_a_good_moment(cx).await;
    cx.update(|cx| {
        set(
            State::Installing {
                version: version.clone(),
            },
            cx,
        )
    });
    cx.background_spawn({
        let (kind, version) = (kind.clone(), version.clone());
        async move {
            put_in_place(&kind, &file, false)?;
            remember_installed(&version);
            relaunch_after_exit(&kind, "--hidden --updated")
        }
    })
    .await?;
    log::info!("update: {version} in place, restarting");
    cx.update(|cx| cx.quit());
    Ok(())
}

async fn get_file(release: &Release, cx: &mut AsyncApp) -> anyhow::Result<PathBuf> {
    let version = release.version().to_string();
    let asset = release.asset(&update::asset_name(Os::current(), &version));
    let size = asset.map_or(0, |asset| asset.size);
    let got = Arc::new(AtomicU64::new(0));
    let _follow = cx.spawn({
        let (version, got) = (version.clone(), got.clone());
        async move |cx| {
            loop {
                let so_far = State::Getting {
                    version: version.clone(),
                    got: got.load(Ordering::Relaxed),
                    size,
                };
                cx.update(|cx| {
                    if state(cx) != so_far {
                        set(so_far, cx);
                    }
                });
                cx.background_executor()
                    .timer(Duration::from_millis(100))
                    .await;
            }
        }
    });
    let release = release.clone();
    cx.background_spawn(async move { download(&release, Os::current(), &got) })
        .await
}

async fn wait_for_a_good_moment(cx: &mut AsyncApp) {
    let mut hidden_for = 0;
    while hidden_for < HIDDEN_FOR {
        cx.background_executor().timer(LOOK).await;
        let (now, hidden) = cx.update(|cx| {
            let hidden = !crate::launcher::is_visible(cx) && crate::timers::running(cx).is_empty();
            (cx.global::<Updater>().restart_now, hidden)
        });
        if now {
            return;
        }
        hidden_for = if hidden { hidden_for + 1 } else { 0 };
    }
}

pub fn this_install() -> Install {
    let Ok(exe) = std::env::current_exe() else {
        return Install::Other;
    };
    let exe = exe.canonicalize().unwrap_or(exe);
    let has_uninstaller = exe
        .parent()
        .is_some_and(|dir| dir.join("unins000.exe").exists());
    let local_bin = std::env::var_os("XDG_BIN_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|home| home.join(".local/bin")));
    let local_bin = local_bin.map(|dir| dir.canonicalize().unwrap_or(dir));
    update::install_kind(Os::current(), &exe, has_uninstaller, local_bin.as_deref())
}

fn token() -> Option<String> {
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(token) = std::env::var(var)
            && !token.trim().is_empty()
        {
            return Some(token.trim().to_string());
        }
    }
    ["gh", "/opt/homebrew/bin/gh", "/usr/local/bin/gh"]
        .into_iter()
        .find_map(|gh| {
            let mut command = Process::new(gh);
            command.args(["auth", "token"]).stdin(Stdio::null());
            hide_console(&mut command);
            let out = command.output().ok().filter(|out| out.status.success())?;
            let token = String::from_utf8_lossy(&out.stdout).trim().to_string();
            (!token.is_empty()).then_some(token)
        })
}

pub fn get(url: &str, accept: &str) -> anyhow::Result<ureq::http::Response<ureq::Body>> {
    match get_with(url, accept, None) {
        Err(ureq::Error::StatusCode(401 | 403 | 404))
            if url.starts_with("https://api.github.com/")
                && let Some(token) = token() =>
        {
            Ok(get_with(url, accept, Some(&token))?)
        }
        answer => Ok(answer?),
    }
}

fn get_with(
    url: &str,
    accept: &str,
    token: Option<&str>,
) -> Result<ureq::http::Response<ureq::Body>, ureq::Error> {
    let mut request = crate::net::agent()
        .get(url)
        .header("User-Agent", concat!("lamhix/", env!("CARGO_PKG_VERSION")))
        .header("Accept", accept)
        .header("X-GitHub-Api-Version", "2022-11-28");
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request.call()
}

pub fn latest() -> anyhow::Result<Option<Release>> {
    match get(&update::latest_url(), "application/vnd.github+json") {
        Ok(mut response) => Ok(Some(Release::parse(
            &response.body_mut().read_to_string()?,
        )?)),
        Err(err) => match err.downcast_ref::<ureq::Error>() {
            Some(ureq::Error::StatusCode(404)) => Ok(None),
            _ => Err(err.context("could not reach GitHub")),
        },
    }
}

pub fn release_notes(version: &str) -> anyhow::Result<Option<String>> {
    match get(&update::release_url(version), "application/vnd.github+json") {
        Ok(mut response) => Ok(Release::parse(&response.body_mut().read_to_string()?)?.body),
        Err(err) => match err.downcast_ref::<ureq::Error>() {
            Some(ureq::Error::StatusCode(404)) => Ok(None),
            _ => Err(err.context("could not reach GitHub")),
        },
    }
}

fn update_dir() -> anyhow::Result<PathBuf> {
    let dir = lamhix_core::data_dir()
        .context("no data folder")?
        .join("updates");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

pub fn download(release: &Release, os: Os, got: &AtomicU64) -> anyhow::Result<PathBuf> {
    download_to(&update_dir()?, release, os, got, update::verify)
}

fn download_to(
    dir: &Path,
    release: &Release,
    os: Os,
    got: &AtomicU64,
    verify: impl Fn(&str, &str) -> anyhow::Result<()>,
) -> anyhow::Result<PathBuf> {
    let name = update::asset_name(os, release.version());
    let asset = release
        .asset(&name)
        .with_context(|| format!("the release has no {name}"))?;
    let text = |name: &str| {
        let asset = release
            .asset(name)
            .with_context(|| format!("the release has no {name}"))?;
        let mut response = get(&asset.url, "application/octet-stream")?;
        anyhow::Ok(response.body_mut().read_to_string()?)
    };
    let sums = text(update::SUMS)?;
    verify(&sums, &text(update::SIGNATURE)?)?;
    let expected = update::checksum_for(&sums, &name)
        .with_context(|| format!("SHA256SUMS does not list {name}"))?;

    let path = dir.join(&name);
    if update::sha256_file(&path).is_ok_and(|hash| hash == expected) {
        return Ok(path);
    }
    log::info!("update: downloading {name} ({} bytes)", asset.size);
    let part = path.with_file_name(format!("{name}.part"));
    let (_, body) = get(&asset.url, "application/octet-stream")?.into_parts();
    let mut file = std::fs::File::create(&part)?;
    let mut body = Counted {
        from: body.into_reader(),
        got,
    };
    std::io::copy(&mut body, &mut file).context("download cut short")?;
    file.sync_all()?;
    drop(file);
    let actual = update::sha256_file(&part)?;
    if actual != expected {
        std::fs::remove_file(&part).ok();
        bail!("{name} does not match its checksum, so it was not installed");
    }
    std::fs::rename(&part, &path)?;
    Ok(path)
}

struct Counted<'a, R> {
    from: R,
    got: &'a AtomicU64,
}

impl<R: std::io::Read> std::io::Read for Counted<'_, R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = self.from.read(into)?;
        self.got.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

pub fn put_in_place(kind: &Install, file: &Path, wait: bool) -> anyhow::Result<()> {
    match kind {
        Install::MacBundle(bundle) => install_mac(bundle, file),
        Install::WindowsInstaller(_) => {
            let mut setup = Process::new(file);
            setup.args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]);
            if wait {
                let status = setup.status()?;
                if !status.success() {
                    bail!("the installer stopped with {status}");
                }
            } else {
                setup.spawn().context("could not start the installer")?;
            }
            Ok(())
        }
        Install::LinuxLocal(_) => install_linux(file),
        Install::LinuxPackage => bail!("the package manager updates this copy"),
        Install::Other => bail!("this copy was not installed from a release"),
    }
}

fn run(program: &str, args: &[&std::ffi::OsStr]) -> anyhow::Result<()> {
    let out = Process::new(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("could not run {program}"))?;
    if !out.status.success() {
        bail!(
            "{program} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

fn install_mac(bundle: &Path, dmg: &Path) -> anyhow::Result<()> {
    let mount = update_dir()?.join("mount");
    std::fs::create_dir_all(&mount)?;
    run(
        "hdiutil",
        &[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-noautoopen".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            dmg.as_os_str(),
        ],
    )?;
    let swapped = (|| {
        let app = std::fs::read_dir(&mount)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "app"))
            .context("no app in the disk image")?;
        let parent = bundle.parent().context("the app has no folder")?;
        let staged = parent.join(".Lamhix-update.app");
        let old = parent.join(".Lamhix-old.app");
        for leftover in [&staged, &old] {
            if leftover.exists() {
                std::fs::remove_dir_all(leftover)?;
            }
        }
        run("ditto", &[app.as_os_str(), staged.as_os_str()])?;
        std::fs::rename(bundle, &old).context("could not move the old app aside")?;
        if let Err(err) = std::fs::rename(&staged, bundle) {
            std::fs::rename(&old, bundle).ok();
            return Err(anyhow::Error::from(err).context("could not put the new app in place"));
        }
        std::fs::remove_dir_all(&old).ok();
        anyhow::Ok(())
    })();
    run(
        "hdiutil",
        &["detach".as_ref(), "-quiet".as_ref(), mount.as_os_str()],
    )
    .ok();
    swapped
}

fn install_linux(archive: &Path) -> anyhow::Result<()> {
    let dir = update_dir()?.join("unpacked");
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    run(
        "tar",
        &[
            "xzf".as_ref(),
            archive.as_os_str(),
            "-C".as_ref(),
            dir.as_os_str(),
        ],
    )?;
    let script = std::fs::read_dir(&dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path().join("install.sh"))
        .find(|script| script.exists())
        .context("no install.sh in the archive")?;
    let status = Process::new("sh")
        .arg(&script)
        .env("LAMHIX_UPDATING", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .status()?;
    if !status.success() {
        bail!("install.sh stopped with {status}");
    }
    Ok(())
}

const KEPT_VARS: &[&str] = &[
    "LAMHIX_INSTANCE",
    "LAMHIX_SETTINGS",
    "LAMHIX_UPDATE_API",
    "RUST_LOG",
];

fn relaunch_after_exit(kind: &Install, args: &str) -> anyhow::Result<()> {
    let (start, target) = match kind {
        Install::MacBundle(bundle) => {
            let env: String = KEPT_VARS
                .iter()
                .filter(|var| std::env::var_os(var).is_some())
                .map(|var| format!(" --env \"{var}=${var}\""))
                .collect();
            (format!("open{env} \"$1\" --args {args}"), bundle)
        }
        Install::LinuxLocal(exe) => (format!("\"$1\" {args}"), exe),
        _ => return Ok(()),
    };
    let script = format!("while kill -0 \"$0\" 2>/dev/null; do sleep 0.2; done; exec {start}");
    Process::new("/bin/sh")
        .arg("-c")
        .arg(script)
        .arg(std::process::id().to_string())
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("could not arrange the restart")?;
    Ok(())
}

pub const TOUR: &str = "--tour";

pub fn restart(cx: &mut App) -> bool {
    let kind = this_install();
    if !matches!(kind, Install::MacBundle(_)) {
        return false;
    }
    match relaunch_after_exit(&kind, TOUR) {
        Ok(()) => cx.quit(),
        Err(err) => {
            log::warn!("could not start again: {err:#}");
            return false;
        }
    }
    true
}

fn last_installed() -> Option<String> {
    let text = std::fs::read_to_string(update_dir().ok()?.join("last-installed")).ok()?;
    Some(text.trim().to_string())
}

fn remember_installed(version: &str) {
    if let Ok(dir) = update_dir() {
        std::fs::write(dir.join("last-installed"), version).ok();
    }
}

fn hide_console(command: &mut Process) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = command;
}

pub fn command_line() -> i32 {
    let result = (|| {
        let Some(release) = latest()? else {
            println!("No release found (none published yet, or no access to the repository).");
            return Ok(());
        };
        if !update::is_newer(release.version(), VERSION) {
            println!("Lamhix {VERSION} is the latest version.");
            return Ok(());
        }
        let kind = this_install();
        if kind == Install::LinuxPackage {
            println!(
                "Lamhix {} is out. It comes with the updates of your system.",
                release.version()
            );
            return Ok(());
        }
        if !kind.can_update() {
            println!(
                "Lamhix {} is out. This copy was not installed from a release; get it from {}",
                release.version(),
                release.html_url
            );
            return Ok(());
        }
        println!("Downloading Lamhix {}…", release.version());
        let file = download(&release, Os::current(), &AtomicU64::new(0))?;
        put_in_place(&kind, &file, true)?;
        remember_installed(release.version());
        println!("Lamhix {} is installed.", release.version());
        anyhow::Ok(())
    })();
    match result {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("Could not update Lamhix: {err:#}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::{BufRead as _, BufReader, Write as _};

    fn release(files: &[(&str, &str)]) -> Release {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let assets = files.iter().map(|(name, _)| update::Asset {
            name: name.to_string(),
            url: format!("{base}/{name}"),
            size: 0,
        });
        let release = Release {
            tag_name: "v9.0.0".into(),
            html_url: String::new(),
            body: None,
            assets: assets.collect(),
        };
        let files: HashMap<String, String> = files
            .iter()
            .map(|(name, text)| (format!("/{name}"), text.to_string()))
            .collect();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                lines.take_while(|line| !line.is_empty()).for_each(drop);
                let path = first.split(' ').nth(1).unwrap_or_default();
                let body = &files[path];
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = (&stream).write_all((head + body).as_bytes());
            }
        });
        release
    }

    #[test]
    fn installs_only_what_is_signed() {
        const FILE: &str = "lamhix-9.0.0-linux-x86_64.tar.gz";
        const SUMS: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  \
                            lamhix-9.0.0-linux-x86_64.tar.gz\n";
        let verify = |sums: &str, signature: &str| {
            anyhow::ensure!(signature == format!("signed {sums}"), "not signed");
            Ok(())
        };
        let dir = tempfile::tempdir().unwrap();
        let got = AtomicU64::new(0);
        let get = |files: &[(&str, &str)]| {
            got.store(0, Ordering::Relaxed);
            download_to(dir.path(), &release(files), Os::Linux, &got, verify)
        };
        let signed = format!("signed {SUMS}");
        let sums = (update::SUMS, SUMS);

        assert!(get(&[(FILE, "abc"), sums]).is_err());
        assert!(get(&[(FILE, "abc"), sums, (update::SIGNATURE, "signed")]).is_err());
        assert!(get(&[(FILE, "abd"), sums, (update::SIGNATURE, &signed)]).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        let path = get(&[(FILE, "abc"), sums, (update::SIGNATURE, &signed)]).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"abc");
        assert_eq!(got.load(Ordering::Relaxed), 3);
        assert!(get(&[(FILE, "abc"), sums]).is_err());
    }
    #[test]
    fn every_state_says_where_the_update_is() {
        let version = || "9.0.0".to_string();
        let getting = |got| State::Getting {
            version: version(),
            got,
            size: 40_000_000,
        };
        assert_eq!(getting(10_000_000).detail(), "10.0 of 40.0 MB");
        assert_eq!(getting(10_000_000).in_short().unwrap(), "Updating… 25%");
        assert_eq!(getting(50_000_000).part(), Some(1.));
        assert_eq!(getting(0).verb(), None);
        assert_eq!(
            State::Ready { version: version() }.verb(),
            Some("Restart now")
        );
        assert_eq!(State::Latest.in_short(), None);
        let why = "could not reach GitHub".to_string();
        assert_eq!(State::Failed { why }.detail(), "Could not reach GitHub");
        assert!(State::Latest.detail().contains(VERSION));
    }
}
