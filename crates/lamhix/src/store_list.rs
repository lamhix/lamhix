//! Keeps the store's list fresh. The last one fetched is kept in the cache folder and read
//! at startup; a few minutes later and then every six hours Lamhix asks for a newer one,
//! unless `auto_update = false`. A list is taken only with the signature of Lamhix's
//! releases, from the cache too, and only while the launcher is hidden: what a row says
//! about an extension is still so when Enter installs it.

use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui::{App, AppContext as _, AsyncApp};
use lamhix_core::{store, update};

use crate::updater;

/// After the check for a new version of Lamhix.
const FIRST_CHECK: Duration = Duration::from_secs(90);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const IDLE_POLL: Duration = Duration::from_secs(5);

/// The list and its signature.
type Signed = (String, String);

pub fn init(cx: &mut App) {
    // A test copy checks only against a stand-in server.
    let test_copy = std::env::var_os("LAMHIX_INSTANCE").is_some_and(|i| !i.is_empty());
    if test_copy && std::env::var_os("LAMHIX_UPDATE_API").is_none() {
        return;
    }
    if let Some((list, signature)) = cache_dir().and_then(|dir| load(&dir)) {
        match store::take(&list, &signature) {
            Ok(_) => log::info!("store: list {}", store::current().number),
            Err(err) => log::warn!("store: the kept list: {err:#}"),
        }
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(FIRST_CHECK).await;
        loop {
            if cx.update(|cx| crate::config::get(cx).auto_update.unwrap_or(true)) {
                match check(cx).await {
                    Ok(()) => log::info!("store: list {}", store::current().number),
                    Err(err) => log::warn!("store: {err:#}"),
                }
            }
            cx.background_executor().timer(EVERY).await;
        }
    })
    .detach();
}

async fn check(cx: &mut AsyncApp) -> anyhow::Result<()> {
    let fetched = cx.background_spawn(async { fetch(&update::api_base()) });
    let Some((list, signature)) = fetched.await? else {
        return Ok(());
    };
    while cx.update(|cx| crate::launcher::is_visible(cx)) {
        cx.background_executor().timer(IDLE_POLL).await;
    }
    if store::take(&list, &signature)? {
        if let Some(dir) = cache_dir() {
            save(&dir, &list, &signature)?;
        }
        cx.update(crate::plugin_host::update_from_store);
    }
    Ok(())
}

/// The list as it is on GitHub, or `None` when there is none this machine can see.
fn fetch(api: &str) -> anyhow::Result<Option<Signed>> {
    let file = |name: &str| {
        let url = format!("{api}/repos/{}/contents/{name}", store::REPO);
        match updater::get(&url, "application/vnd.github.raw+json") {
            Ok(mut response) => Ok(Some(response.body_mut().read_to_string()?)),
            Err(err) => match err.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::StatusCode(404)) => Ok(None),
                _ => Err(err.context("could not reach GitHub")),
            },
        }
    };
    // Not signed yet: nothing to take.
    let Some(signature) = file(store::SIGNATURE)? else {
        return Ok(None);
    };
    Ok(file(store::LIST)?.map(|list| (list, signature)))
}

fn cache_dir() -> Option<PathBuf> {
    dirs::cache_dir().map(|dir| dir.join("lamhix"))
}

fn load(dir: &Path) -> Option<Signed> {
    let read = |name| std::fs::read_to_string(dir.join(name)).ok();
    Some((read(store::LIST)?, read(store::SIGNATURE)?))
}

fn save(dir: &Path, list: &str, signature: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    lamhix_core::replace_file(&dir.join(store::LIST), list.as_bytes())?;
    lamhix_core::replace_file(&dir.join(store::SIGNATURE), signature.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};

    /// A stand-in for GitHub with these files.
    fn github(files: &'static [(&'static str, &'static str)]) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let request = lines.next().unwrap().unwrap();
                while lines.next().is_some_and(|line| !line.unwrap().is_empty()) {}
                let path = request.split(' ').nth(1).unwrap();
                let found = files
                    .iter()
                    .find(|(name, _)| path == format!("/repos/lamhix/extensions/contents/{name}"));
                let (status, body) = found.map_or(("404 Not Found", ""), |(_, t)| ("200 OK", t));
                let length = body.len();
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
                )
                .unwrap();
            }
        });
        address
    }

    #[test]
    fn fetches_the_list_and_its_signature() {
        let both = github(&[("store.json", "list"), ("store.json.minisig", "signature")]);
        let signed = fetch(&both).unwrap().unwrap();
        assert_eq!(signed, ("list".into(), "signature".into()));
        // Without a signature there is nothing to take, and that is no error.
        assert!(fetch(&github(&[("store.json", "list")])).unwrap().is_none());
        assert!(fetch("http://127.0.0.1:1").is_err());
    }

    #[test]
    fn keeps_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join("new");
        assert!(load(&dir).is_none());
        save(&dir, "list", "signature").unwrap();
        assert_eq!(load(&dir).unwrap(), ("list".into(), "signature".into()));
    }
}
