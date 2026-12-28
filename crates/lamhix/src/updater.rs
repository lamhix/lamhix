//! Updates from GitHub releases. A minute after start and every six hours Lamhix asks for
//! the latest release. A copy installed from a release (the macOS disk image, the Windows
//! installer, the Linux archive's `install.sh`) downloads the new one, checks it against
//! the release's `SHA256SUMS` and that against its signature (made with
//! `tools/sign-release`) and, once the launcher is hidden and no timer is running,
//! puts it in place and starts again. A copy built from source, or from a package of a Linux
//! distribution, only says a new version is out. `auto_update = false` in settings turns the automatic part off; "Check for
//! Updates" and `lamhix update` work either way.

use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::time::Duration;

use anyhow::{Context as _, bail};
use gpui::{App, AppContext as _, AsyncApp, Global};
use lamhix_core::update::{self, Install, Os, Release};

/// The running version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const FIRST_CHECK: Duration = Duration::from_secs(60);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// How often to look again whether Lamhix is idle enough to restart.
const IDLE_POLL: Duration = Duration::from_secs(60);

#[derive(Default)]
struct Updater {
    /// A check, download or install is under way.
    busy: bool,
    /// The version already announced, so it is announced once.
    told: Option<String>,
}
impl Global for Updater {}

pub fn init(cx: &mut App) {
    cx.set_global(Updater::default());
    // A test copy checks only against a stand-in server.
    let test_copy = std::env::var_os("LAMHIX_INSTANCE").is_some_and(|i| !i.is_empty());
    if test_copy && std::env::var_os("LAMHIX_UPDATE_API").is_none() {
        return;
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        loop {
            let auto = cx.update(|cx| crate::config::get(cx).auto_update.unwrap_or(true));
            check(false, auto, cx).await;
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

/// "Check for Updates" and `lamhix update` sent to the running copy: check now, install
/// what is found, and say what happened.
pub fn check_now(cx: &mut App) {
    cx.spawn(async move |cx| check(true, true, cx).await)
        .detach();
}

/// After a restart into a new version (`--updated`).
pub fn announce_updated() {
    crate::native::notify(
        "Lamhix is up to date".into(),
        format!("Updated to {VERSION}."),
    );
}

/// Look for a newer release; with `install`, download it and, once Lamhix is idle, put it
/// in place and restart. `asked` means the user asked, so every outcome is reported.
async fn check(asked: bool, install: bool, cx: &mut AsyncApp) {
    let busy = cx.update(|cx| std::mem::replace(&mut cx.global_mut::<Updater>().busy, true));
    if busy {
        if asked {
            say(
                "Already checking for updates",
                "Lamhix will tell you what it finds.",
            );
        }
        return;
    }
    let outcome = check_inner(asked, install, cx).await;
    cx.update(|cx| cx.global_mut::<Updater>().busy = false);
    if let Err(err) = outcome {
        log::warn!("update: {err:#}");
        if asked {
            say("Could not update Lamhix", &format!("{err:#}"));
        }
    }
}

async fn check_inner(asked: bool, install: bool, cx: &mut AsyncApp) -> anyhow::Result<()> {
    let latest = cx.background_spawn(async { latest() }).await?;
    let Some(release) = latest.filter(|r| update::is_newer(r.version(), VERSION)) else {
        log::info!("update: {VERSION} is the latest");
        if asked {
            say(
                "Lamhix is up to date",
                &format!("{VERSION} is the latest version."),
            );
        }
        return Ok(());
    };
    let version = release.version().to_string();
    log::info!("update: {version} is out");
    let kind = this_install();
    let first_time = cx.update(|cx| {
        let told = &mut cx.global_mut::<Updater>().told;
        told.replace(version.clone()).as_deref() != Some(&version)
    });
    if !kind.can_update() {
        let packaged = kind == Install::LinuxPackage;
        if asked || first_time {
            say(
                &format!("Lamhix {version} is out"),
                if packaged {
                    "It comes with the updates of your system."
                } else {
                    "This copy was not installed from a release, so it can't update itself. \
                     The release page has the new one."
                },
            );
        }
        if asked && !packaged {
            lamhix_core::open_target(&release.html_url).ok();
        }
        return Ok(());
    }
    if !install {
        if first_time {
            say(
                &format!("Lamhix {version} is out"),
                "Type \u{201c}Check for Updates\u{201d} in Lamhix to install it.",
            );
        }
        return Ok(());
    }
    // A release whose program reports another version would otherwise install forever.
    if last_installed().as_deref() == Some(version.as_str()) {
        bail!("{version} was installed already, but this copy says it is {VERSION}");
    }
    if asked {
        say(
            &format!("Updating Lamhix to {version}"),
            "It restarts by itself when the update is in place.",
        );
    }
    let file = cx
        .background_spawn({
            let release = release.clone();
            async move { download(&release, Os::current()) }
        })
        .await?;
    // Not while the launcher is open or a timer would be lost.
    while !cx.update(|cx| {
        !crate::launcher::is_visible(cx)
            && crate::timers::running(cx).is_empty()
            && !crate::tasks::is_busy(cx)
    }) {
        cx.background_executor().timer(IDLE_POLL).await;
    }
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

fn say(title: &str, body: &str) {
    crate::native::notify(title.to_string(), body.to_string());
}

/// How this copy was installed.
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

/// A GitHub token for the private repository: `GITHUB_TOKEN`, `GH_TOKEN`, or the GitHub
/// CLI's login. Public releases need none.
fn token() -> Option<String> {
    for var in ["GITHUB_TOKEN", "GH_TOKEN"] {
        if let Ok(token) = std::env::var(var)
            && !token.trim().is_empty()
        {
            return Some(token.trim().to_string());
        }
    }
    // Started at login the PATH is short, so look where Homebrew puts it too.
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

/// Ask GitHub. The user's login there is only looked for when it says there is no such
/// thing, as it does of a private repository; a public one never needs it.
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
    // ureq drops it when the download redirects elsewhere.
    if let Some(token) = token {
        request = request.header("Authorization", format!("Bearer {token}"));
    }
    request.call()
}

/// The latest published release, or `None` when there is none this machine can see (none
/// published yet, or a private repository without a token).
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

/// The notes of the release of `version` (Markdown), or `None` when GitHub has no such
/// release this machine can see.
pub fn release_notes(version: &str) -> anyhow::Result<Option<String>> {
    match get(&update::release_url(version), "application/vnd.github+json") {
        Ok(mut response) => Ok(Release::parse(&response.body_mut().read_to_string()?)?.body),
        Err(err) => match err.downcast_ref::<ureq::Error>() {
            Some(ureq::Error::StatusCode(404)) => Ok(None),
            _ => Err(err.context("could not reach GitHub")),
        },
    }
}

/// Where downloads and the record of the last install go.
fn update_dir() -> anyhow::Result<PathBuf> {
    let dir = lamhix_core::data_dir()
        .context("no data folder")?
        .join("updates");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// Download this system's file from `release` and check that it is one of Lamhix's.
pub fn download(release: &Release, os: Os) -> anyhow::Result<PathBuf> {
    download_to(&update_dir()?, release, os, update::verify)
}

/// `verify` is given the checksums and their signature.
fn download_to(
    dir: &Path,
    release: &Release,
    os: Os,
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
    std::io::copy(&mut body.into_reader(), &mut file).context("download cut short")?;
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

/// Put the downloaded `file` in place of this copy. Lamhix quits right after; on Windows
/// the installer closes it if it hasn't, and starts it again unless `wait` (the command
/// line, which waits for the installer to finish).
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

/// Copy the app out of the disk image beside `bundle`, then swap the two.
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

/// Unpack the archive and run its `install.sh`, which replaces `~/.local/bin/lamhix`.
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
    // LAMHIX_UPDATING: leave start-at-login as it is.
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

/// Lamhix's own variables (a test copy's instance and settings file) that the restarted
/// copy keeps.
const KEPT_VARS: &[&str] = &[
    "LAMHIX_INSTANCE",
    "LAMHIX_SETTINGS",
    "LAMHIX_UPDATE_API",
    "RUST_LOG",
];

/// Start the new copy once this process has exited (the Windows installer does it itself).
fn relaunch_after_exit(kind: &Install, args: &str) -> anyhow::Result<()> {
    let (start, target) = match kind {
        // Through Launch Services, so it runs as the app; `open` passes no environment of
        // its own, so the kept variables go with --env.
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

/// Start Lamhix again, for what macOS allows only a copy that starts afterwards. Nothing
/// happens to one that isn't installed.
pub fn restart(cx: &mut App) {
    let kind = this_install();
    if !matches!(kind, Install::MacBundle(_)) {
        return;
    }
    match relaunch_after_exit(&kind, "") {
        Ok(()) => cx.quit(),
        Err(err) => log::warn!("could not start again: {err:#}"),
    }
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

/// `lamhix update` with no Lamhix running: check, download and install here, printing
/// what happens. Returns the exit code.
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
        let file = download(&release, Os::current())?;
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

    /// Serve `files` by name on this computer, and the release that has them.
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
        // SHA-256 of "abc".
        const SUMS: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  \
                            lamhix-9.0.0-linux-x86_64.tar.gz\n";
        // Stands in for the real check, which has tests of its own.
        let verify = |sums: &str, signature: &str| {
            anyhow::ensure!(signature == format!("signed {sums}"), "not signed");
            Ok(())
        };
        let dir = tempfile::tempdir().unwrap();
        let get =
            |files: &[(&str, &str)]| download_to(dir.path(), &release(files), Os::Linux, verify);
        let signed = format!("signed {SUMS}");
        let sums = (update::SUMS, SUMS);

        // No signature, somebody else's, and a file that isn't the signed one.
        assert!(get(&[(FILE, "abc"), sums]).is_err());
        assert!(get(&[(FILE, "abc"), sums, (update::SIGNATURE, "signed")]).is_err());
        assert!(get(&[(FILE, "abd"), sums, (update::SIGNATURE, &signed)]).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);

        let path = get(&[(FILE, "abc"), sums, (update::SIGNATURE, &signed)]).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), b"abc");
        // Downloaded before: the signature is looked at all the same.
        assert!(get(&[(FILE, "abc"), sums]).is_err());
    }
}
