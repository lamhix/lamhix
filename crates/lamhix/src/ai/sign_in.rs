//! Signs in to a ChatGPT account in the browser, and keeps its access token fresh.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context as _, bail};
use lamhix_core::ai::sign_in::{self, Account, Attempt};
use lamhix_core::now_secs;

/// Reading a page and saying yes takes a while, signing up longer.
const PATIENCE: Duration = Duration::from_secs(600);

fn body(
    answer: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> anyhow::Result<(bool, String)> {
    let mut answer = answer.context("ChatGPT can't be reached. Are you online?")?;
    let good = answer.status().is_success();
    Ok((good, answer.body_mut().read_to_string()?))
}

fn get(url: &str) -> anyhow::Result<String> {
    let (good, page) = body(crate::net::thinker().get(url).call())?;
    anyhow::ensure!(good, "ChatGPT didn't answer as it should");
    Ok(page)
}

fn post(url: &str, form: &str) -> anyhow::Result<(bool, String)> {
    let call = crate::net::thinker()
        .post(url)
        .header("content-type", "application/x-www-form-urlencoded");
    body(call.send(form))
}

/// Open the browser and wait until the user is back from it. Blocks.
pub fn sign_in(mut before: Account, cancelled: &AtomicBool) -> anyhow::Result<Account> {
    if before.host_id.is_empty() {
        before.host_id = sign_in::host_id()?;
    }
    let listener = TcpListener::bind("127.0.0.1:0").context("no port to wait on")?;
    listener.set_nonblocking(true)?;
    let attempt = Attempt::new(before, listener.local_addr()?.port())?;
    lamhix_core::open_target(&attempt.url())?;
    let until = Instant::now() + PATIENCE;
    let (mut stream, client, form) = loop {
        if cancelled.load(Ordering::Relaxed) {
            bail!("Cancelled.");
        }
        if Instant::now() > until {
            bail!("Nobody signed in. Try again when you have a moment.");
        }
        let Ok((mut stream, _)) = listener.accept() else {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(target) = target(&stream) else {
            continue;
        };
        if !target.starts_with(sign_in::CALLBACK) {
            // Browsers ask for an icon as well.
            reply(&mut stream, "404 Not Found", "Nothing here.");
            continue;
        }
        match attempt.callback(&target) {
            Ok((client, form)) => break (stream, client, form),
            Err(err) if attempt.is_ours(&target) => {
                reply(
                    &mut stream,
                    "200 OK",
                    &format!("{err} You can close this tab."),
                );
                return Err(err);
            }
            Err(_) => reply(&mut stream, "400 Bad Request", "Not a sign-in of Lamhix."),
        }
    };
    let account = (|| {
        let (good, tokens) = post(sign_in::TOKEN_URL, &form)?;
        anyhow::ensure!(good, "ChatGPT didn't finish the sign-in. Try again.");
        let (keys, _) = sign_in::endpoints(&get(sign_in::DISCOVERY_URL)?)?;
        attempt.finish(&client, &tokens, &get(&keys)?, now_secs())
    })();
    let said = match &account {
        Ok(_) => "You are signed in. Close this tab and go back to Lamhix.".to_string(),
        Err(err) => format!("{err} You can close this tab."),
    };
    reply(&mut stream, "200 OK", &said);
    account
}

/// What a browser asks for: the path of its first line.
fn target(stream: &TcpStream) -> Option<String> {
    // On Windows and macOS it is as impatient as the listener.
    stream.set_nonblocking(false).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(16 << 10))
        .read_line(&mut line)
        .ok()?;
    let mut words = line.split(' ');
    (words.next() == Some("GET")).then(|| words.next().map(String::from))?
}

fn reply(stream: &mut TcpStream, status: &str, text: &str) {
    let text = text.replace('&', "&amp;").replace('<', "&lt;");
    let page = format!(
        "<!doctype html><meta charset=utf-8><title>Lamhix</title><meta name=color-scheme \
         content=\"light dark\"><p style=\"font:18px system-ui;text-align:center;\
         margin-top:30vh\">{text}</p>"
    );
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\ncontent-type: text/html\r\ncontent-length: {}\r\n\
         cache-control: no-store\r\nconnection: close\r\n\r\n{page}",
        page.len()
    );
}

/// The account as it is now. Each refresh token works once, so one thread at a time.
static ACCOUNT: Mutex<Option<Account>> = Mutex::new(None);

/// Take `account` as the one in use.
pub fn set(account: Account) {
    *ACCOUNT.lock().unwrap() = Some(account);
}

pub fn current() -> Option<Account> {
    ACCOUNT.lock().unwrap().clone()
}

/// An access token that works, and the account when it has to be kept again. Blocks.
pub fn token() -> Result<(String, Option<Account>), String> {
    let mut kept = ACCOUNT.lock().unwrap();
    let account = kept.as_ref().filter(|account| account.signed_in());
    let Some(account) = account.cloned() else {
        return Err("Sign in to ChatGPT first, in Settings › AI.".into());
    };
    if !account.is_stale(now_secs()) {
        return Ok((account.access_token, None));
    }
    let (good, reply) = post(sign_in::TOKEN_URL, &sign_in::refresh_form(&account))
        .map_err(|err| format!("{err}"))?;
    if !good {
        log::warn!("ChatGPT gave no new token");
        if !sign_in::is_over(&reply) {
            return Err("ChatGPT has a problem now. Try again in a while.".into());
        }
        *kept = Some(account.signed_out());
        return Err("Sign in to ChatGPT again, in Settings › AI.".into());
    }
    let account = sign_in::refreshed(account, &reply, now_secs()).map_err(|err| {
        log::warn!("the new token: {err:#}");
        "ChatGPT has a problem now. Try again in a while.".to_string()
    })?;
    *kept = Some(account.clone());
    Ok((account.access_token.clone(), Some(account)))
}

/// End the sign-in there too. Blocks.
pub fn revoke(account: &Account) -> anyhow::Result<()> {
    let (_, revoke) = sign_in::endpoints(&get(sign_in::DISCOVERY_URL)?)?;
    post(&revoke, &sign_in::revoke_form(account))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_browser_asks_for() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        for (sent, wanted) in [
            (
                "GET /auth/callback?code=c HTTP/1.1\r\n\r\n",
                Some("/auth/callback?code=c"),
            ),
            ("POST /auth/callback HTTP/1.1\r\n\r\n", None),
        ] {
            let mut browser = TcpStream::connect(address).unwrap();
            browser.write_all(sent.as_bytes()).unwrap();
            let (mut stream, _) = listener.accept().unwrap();
            assert_eq!(target(&stream).as_deref(), wanted);
            reply(&mut stream, "200 OK", "<b>");
            drop(stream);
            let mut page = String::new();
            let _ = browser.read_to_string(&mut page);
            assert!(page.contains("&lt;b>"), "{page}");
        }
    }
}
