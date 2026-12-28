//! Documents as PDF. LibreOffice does it where there is one, as it knows all that Word can
//! do. Everywhere else a browser prints the page that `lamhix_core::convert::page` makes of
//! the document, and there is one on every computer with Windows. macOS prints that page
//! itself, but not what is at the top and bottom of each sheet: with that a browser is first.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::work::{Stop, quietly};

/// None takes longer; one that does waits for something that never comes.
const LONGEST: Duration = Duration::from_secs(120);
/// A browser on macOS, where there is another way. One that a company looks after may open
/// and never print.
const LONGEST_BESIDE: Duration = Duration::from_secs(20);

/// A browser printed nothing here, and isn't asked again until Lamhix starts anew.
static NO_BROWSER: AtomicBool = AtomicBool::new(false);

/// Where programs are that PATH doesn't say: an app that was started at login may have a
/// short one.
fn look_for(names: &[&str], places: &[PathBuf]) -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let more = ["/usr/bin", "/usr/local/bin", "/snap/bin"];
    let more = more.iter().filter(|_| cfg!(target_os = "linux"));
    let folders: Vec<PathBuf> = std::env::split_paths(&path)
        .filter(|_| cfg!(target_os = "linux"))
        .chain(more.map(PathBuf::from))
        .collect();
    let named = names
        .iter()
        .flat_map(|name| folders.iter().map(move |folder| folder.join(name)));
    let mut found: Vec<PathBuf> = Vec::new();
    for program in places.iter().cloned().chain(named) {
        if program.is_file() && !found.contains(&program) {
            found.push(program);
        }
    }
    found
}

/// Each of `inside` in the folders that programs are installed to.
fn installed(inside: &[&str]) -> Vec<PathBuf> {
    let folders: Vec<PathBuf> = if cfg!(windows) {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"]
            .iter()
            .filter_map(|name| Some(std::env::var_os(name)?.into()))
            .collect()
    } else if cfg!(target_os = "macos") {
        let own = dirs::home_dir().map(|home| home.join("Applications"));
        [PathBuf::from("/Applications")]
            .into_iter()
            .chain(own)
            .collect()
    } else {
        Vec::new()
    };
    let all = inside
        .iter()
        .flat_map(|inside| folders.iter().map(move |folder| folder.join(inside)));
    all.collect()
}

fn office() -> Option<PathBuf> {
    let places = installed(&[
        "LibreOffice/program/soffice.exe",
        "LibreOffice.app/Contents/MacOS/soffice",
    ]);
    look_for(&["soffice", "libreoffice"], &places)
        .into_iter()
        .next()
}

fn browsers() -> Vec<PathBuf> {
    let places = installed(&[
        "Microsoft/Edge/Application/msedge.exe",
        "Google/Chrome/Application/chrome.exe",
        "BraveSoftware/Brave-Browser/Application/brave.exe",
        "Vivaldi/Application/vivaldi.exe",
        "Chromium/Application/chrome.exe",
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "Brave Browser.app/Contents/MacOS/Brave Browser",
        "Vivaldi.app/Contents/MacOS/Vivaldi",
        "Chromium.app/Contents/MacOS/Chromium",
    ]);
    let names = [
        "google-chrome-stable",
        "google-chrome",
        "chromium",
        "chromium-browser",
        "microsoft-edge-stable",
        "brave-browser",
        "brave",
        "vivaldi-stable",
    ];
    look_for(&names, &places)
}

/// Make `copy` from the document `source`. `as_page` writes it as a page to a file.
pub fn to_pdf(
    source: &Path,
    copy: &Path,
    stop: &Stop,
    folder: &Path,
    as_page: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<(), String> {
    let is_there = |file: &Path| file.metadata().is_ok_and(|about| about.len() > 0);
    // Without what they complain about: that is only for the log.
    let run = |command: Command, made: &Path, longest: Duration| {
        let program = command.get_program().to_owned();
        // A browser may stay open with the page printed, so what counts is the file.
        match stop.run_for(command, longest, || is_whole(made)) {
            Err(complaints) if !is_whole(made) => {
                log::warn!("not printed by {program:?}: {}", complaints.trim());
                false
            }
            _ => !stop.is_stopped(),
        }
    };
    std::fs::create_dir_all(folder).map_err(|err| format!("The copy can't be written: {err}"))?;
    if let Some(office) = office() {
        let mut command = quietly(&office);
        // With settings of its own, one that is open already is left alone.
        let own = url(&folder.join("office"));
        command
            .arg(format!("-env:UserInstallation={own}"))
            .args([
                "--headless",
                "--norestore",
                "--convert-to",
                "pdf",
                "--outdir",
            ])
            .arg(folder)
            .arg(source);
        let made = folder
            .join(source.file_name().unwrap_or_default())
            .with_extension("pdf");
        if run(command, &made, LONGEST) && is_there(&made) && std::fs::copy(&made, copy).is_ok() {
            log::info!("printed by LibreOffice");
            return Ok(());
        }
    }
    let mac = cfg!(target_os = "macos");
    let mut browsers = browsers();
    if NO_BROWSER.load(Ordering::Relaxed) {
        browsers.clear();
    }
    if browsers.is_empty() && !mac && !stop.is_stopped() {
        return Err("This takes LibreOffice, or a browser like Chrome or Chromium.".into());
    }
    let page = folder.join("page.html");
    as_page(&page)?;
    let by_macos = || {
        let made = folder.join("sheets.pdf");
        let mut command = quietly(Path::new("/usr/bin/osascript"));
        command
            .args(["-l", "JavaScript", "-e", include_str!("print.js")])
            .args([&page, &made]);
        let done = run(command, &made, LONGEST) && std::fs::copy(&made, copy).is_ok();
        if done {
            log::info!("printed by macOS");
        }
        done
    };
    // Nothing at the top and bottom of the sheets, and all of them the same.
    let simple = mac
        && std::fs::read_to_string(&page).is_ok_and(|page| {
            !["@top-", "@bottom-", "@page s1"]
                .iter()
                .any(|part| page.contains(part))
        });
    if simple && by_macos() {
        return Ok(());
    }
    for browser in browsers {
        if stop.is_stopped() {
            break;
        }
        // One from a snap sees only some folders.
        let theirs = in_snap(&browser);
        let folder = theirs.as_deref().unwrap_or(folder);
        let (their_page, made) = (folder.join("page.html"), folder.join("page.pdf"));
        if theirs.is_some() {
            let moved =
                std::fs::create_dir_all(folder).and_then(|()| std::fs::copy(&page, &their_page));
            if moved.is_err() {
                continue;
            }
        }
        let mut command = quietly(&browser);
        command
            .args([
                "--headless=new",
                "--disable-gpu",
                "--disable-extensions",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-sync",
                "--no-first-run",
                "--no-default-browser-check",
                "--no-pdf-header-footer",
                // Or macOS may ask for the keychain, and nobody sees who wants it.
                "--use-mock-keychain",
            ])
            .arg(told("--user-data-dir=", &folder.join("browser")))
            .arg(told("--print-to-pdf=", &made))
            .arg(url(&their_page));
        let longest = if mac { LONGEST_BESIDE } else { LONGEST };
        let done =
            run(command, &made, longest) && is_there(&made) && std::fs::copy(&made, copy).is_ok();
        if let Some(theirs) = &theirs {
            let _ = std::fs::remove_dir_all(theirs);
        }
        if done {
            log::info!("printed by a browser");
            return Ok(());
        }
    }
    if mac && !simple && !stop.is_stopped() {
        NO_BROWSER.store(true, Ordering::Relaxed);
        if by_macos() {
            return Ok(());
        }
    }
    Err("It could not be converted.".into())
}

/// Whether a PDF is written to its end.
fn is_whole(file: &Path) -> bool {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let last = || {
        let mut file = std::fs::File::open(file)?;
        let long = file.metadata()?.len();
        file.seek(SeekFrom::Start(long.saturating_sub(32)))?;
        let mut last = Vec::new();
        file.read_to_end(&mut last)?;
        std::io::Result::Ok(last)
    };
    last().is_ok_and(|last| last.trim_ascii_end().ends_with(b"%%EOF"))
}

fn told(name: &str, path: &Path) -> std::ffi::OsString {
    let mut told = std::ffi::OsString::from(name);
    told.push(path);
    told
}

/// A file as an address.
fn url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    let mut url = String::from("file://");
    if !path.starts_with('/') {
        url.push('/');
    }
    for byte in path.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b':' | b'.' | b'-' | b'_' | b'~' => {
                url.push(byte as char);
            }
            byte => url += &format!("%{byte:02X}"),
        }
    }
    url
}

/// A folder that a browser from a snap may use.
fn in_snap(browser: &Path) -> Option<PathBuf> {
    let name = browser.file_name()?.to_str()?;
    let is_one = cfg!(target_os = "linux")
        && (browser.starts_with("/snap")
            || Path::new("/snap/bin").join("chromium").exists() && name.starts_with("chromium"));
    let name = if name.starts_with("chromium") {
        "chromium"
    } else {
        name
    };
    is_one.then(|| {
        let common = dirs::home_dir()
            .unwrap_or_default()
            .join("snap")
            .join(name)
            .join("common");
        common.join(format!("lamhix-{}", std::process::id()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pdf_is_whole_with_its_last_line() {
        let file = std::env::temp_dir().join(format!("lamhix-whole-{}.pdf", std::process::id()));
        for (bytes, whole) in [("%PDF-1.4\n1 0 obj", false), ("%PDF-1.4\n%%EOF\n", true)] {
            std::fs::write(&file, bytes).unwrap();
            assert_eq!(is_whole(&file), whole);
        }
        std::fs::remove_file(&file).unwrap();
        assert!(!is_whole(&file));
    }

    #[test]
    fn files_have_addresses() {
        assert_eq!(url(Path::new("/tmp/a b.html")), "file:///tmp/a%20b.html");
        assert_eq!(url(Path::new("C:\\x\\ب.html")), "file:///C:/x/%D8%A8.html");
    }
}
