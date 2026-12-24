//! `fetch` for extensions: only to the sites the manifest names, only encrypted, and never
//! by way of a redirect to somewhere else.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use url::Url;

/// The longest answer an extension gets.
const MOST: u64 = 5 * 1024 * 1024;
const PATIENCE: Duration = Duration::from_secs(20);
const MOST_REDIRECTS: usize = 5;

/// A request as the extension's `fetch` describes it.
#[derive(Debug, Deserialize)]
pub struct Request {
    url: String,
    method: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct Response {
    url: String,
    status: u16,
    headers: HashMap<String, String>,
    body: String,
}

#[derive(Clone)]
pub struct Fetcher {
    sites: Arc<[String]>,
    agent: ureq::Agent,
    /// Tests talk to a server on this computer, which has no certificate.
    plain: bool,
}

impl Fetcher {
    pub fn new(sites: Vec<String>) -> Self {
        Self::with(sites, false)
    }

    #[cfg(test)]
    pub fn plain(sites: Vec<String>) -> Self {
        Self::with(sites, true)
    }

    fn with(sites: Vec<String>, plain: bool) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(PATIENCE))
            // Each step is checked in `get`.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .http_status_as_error(false)
            // Several public services want to know who asks.
            .user_agent(concat!(
                "Lamhix/",
                env!("CARGO_PKG_VERSION"),
                " (+https://github.com/lamhix/lamhix)"
            ))
            .build()
            .into();
        Self {
            sites: sites.into(),
            agent,
            plain,
        }
    }

    /// The address, if the extension may go there.
    fn allowed(&self, url: Url) -> Result<Url, String> {
        let host = url.host_str().unwrap_or_default().to_string();
        if self.plain {
            let at = format!("{host}:{}", url.port().unwrap_or(80));
            return match self.sites.contains(&at) {
                true => Ok(url),
                false => Err(format!("{at} is not in the extension's `sites`")),
            };
        }
        if url.scheme() != "https" {
            return Err(format!("only https:// addresses can be fetched, not {url}"));
        }
        if url.port().is_some() || !url.username().is_empty() || url.password().is_some() {
            return Err("an address with a port or a password can't be fetched".into());
        }
        if !self.sites.contains(&host) {
            return Err(format!("{host} is not in the extension's `sites`"));
        }
        Ok(url)
    }

    pub fn fetch(&self, request: Request) -> Result<Response, String> {
        let parse = |text: &str| Url::parse(text).map_err(|err| format!("{text}: {err}"));
        let mut url = self.allowed(parse(&request.url)?)?;
        let mut method = request.method.to_uppercase();
        let mut headers = request.headers;
        let mut body = request.body;
        for _ in 0..=MOST_REDIRECTS {
            let mut builder = ureq::http::Request::builder()
                .method(method.as_str())
                .uri(url.as_str());
            for (name, value) in &headers {
                // Who is asked is decided by the address alone.
                if !name.eq_ignore_ascii_case("host") {
                    builder = builder.header(name, value);
                }
            }
            let send = |err: ureq::Error| format!("{}: {err}", url.host_str().unwrap_or_default());
            let answer = match &body {
                Some(body) => builder
                    .body(body.as_str())
                    .map_err(|err| err.to_string())
                    .and_then(|request| self.agent.run(request).map_err(send)),
                None => builder
                    .body(())
                    .map_err(|err| err.to_string())
                    .and_then(|request| self.agent.run(request).map_err(send)),
            }?;
            let status = answer.status().as_u16();
            let next = answer
                .headers()
                .get("location")
                .and_then(|to| to.to_str().ok())
                .filter(|_| matches!(status, 301 | 302 | 303 | 307 | 308));
            if let Some(next) = next {
                let next = url.join(next).map_err(|err| format!("{next}: {err}"))?;
                let next = self.allowed(next)?;
                if next.origin() != url.origin() {
                    // A key meant for one site isn't told to another.
                    headers.clear();
                }
                if !matches!(status, 307 | 308) && method != "HEAD" {
                    method = "GET".into();
                    body = None;
                }
                url = next;
                continue;
            }
            let headers = answer
                .headers()
                .iter()
                .filter_map(|(name, value)| {
                    Some((name.to_string(), value.to_str().ok()?.to_string()))
                })
                .collect();
            let bytes = answer
                .into_body()
                .into_with_config()
                .limit(MOST)
                .read_to_vec()
                .map_err(send)?;
            return Ok(Response {
                url: url.to_string(),
                status,
                headers,
                body: String::from_utf8_lossy(&bytes).into_owned(),
            });
        }
        Err(format!("{url} leads on and on"))
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};

    /// A server on this computer that answers each path with one of `pages` (whole
    /// responses), and its address. It tells what it was asked on the channel.
    pub fn server(
        pages: Vec<(&'static str, String)>,
    ) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let (asked, requests) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut reader = BufReader::new(stream);
                let (mut head, mut length) = (String::new(), 0);
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                    head.push_str(&line);
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let path = head.split(' ').nth(1).unwrap_or_default().to_string();
                asked
                    .send(format!("{head}{}", String::from_utf8_lossy(&body)))
                    .ok();
                let page = pages.iter().find(|(p, _)| *p == path);
                let page = page.map_or("HTTP/1.1 404 No\r\ncontent-length: 0\r\n\r\n", |(_, p)| p);
                reader.get_mut().write_all(page.as_bytes()).ok();
            }
        });
        (address, requests)
    }

    pub fn page(body: &str) -> String {
        format!(
            "HTTP/1.1 200 OK\r\nx-kind: test\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    fn to(url: &str) -> Request {
        Request {
            url: url.into(),
            method: "GET".into(),
            headers: Vec::new(),
            body: None,
        }
    }

    fn redirect(status: u16, to: &str) -> String {
        format!(
            "HTTP/1.1 {status} Go\r\nlocation: {to}\r\nconnection: close\r\ncontent-length: 0\r\n\r\n"
        )
    }

    #[test]
    fn only_goes_to_the_sites_it_names() {
        let fetcher = Fetcher::new(vec!["api.example.com".into()]);
        let allowed = |url: &str| fetcher.allowed(Url::parse(url).unwrap()).is_ok();
        assert!(allowed("https://api.example.com/v1?q=a"));
        assert!(allowed("https://API.example.com/"));
        for refused in [
            "http://api.example.com/",
            "https://example.com/",
            "https://api.example.com.evil.com/",
            "https://evil.com/api.example.com",
            "https://api.example.com@evil.com/",
            "https://evil.com\\@api.example.com/",
            "https://name:word@api.example.com/",
            "https://api.example.com:8443/",
            "https://127.0.0.1/",
            "https://localhost/",
            "file:///etc/passwd",
            "data:text/plain,hello",
        ] {
            assert!(!allowed(refused), "{refused}");
        }
    }

    #[test]
    fn fetches_a_page() {
        let (address, asked) = server(vec![("/a", page("السلام"))]);
        let fetcher = Fetcher::plain(vec![address.clone()]);
        let mut request = to(&format!("http://{address}/a"));
        request.method = "post".into();
        request.headers = vec![("X-Key".into(), "1".into()), ("Host".into(), "evil".into())];
        request.body = Some("hello".into());
        let response = fetcher.fetch(request).unwrap();
        assert_eq!((response.status, response.body.as_str()), (200, "السلام"));
        assert_eq!(response.headers["x-kind"], "test");
        let asked = asked.recv().unwrap().to_lowercase();
        assert!(asked.starts_with("post /a"), "{asked}");
        assert!(asked.contains("x-key: 1") && asked.ends_with("hello"));
        assert!(!asked.contains("evil"));
        assert!(asked.contains("user-agent: lamhix/"));

        let missing = fetcher.fetch(to(&format!("http://{address}/b"))).unwrap();
        assert_eq!(missing.status, 404);
    }

    #[test]
    fn a_redirect_leads_only_to_its_sites() {
        let (other, asked_other) = server(vec![("/secret", page("no"))]);
        let (address, asked) = server(vec![
            ("/out", redirect(302, &format!("http://{other}/secret"))),
            ("/in", redirect(302, "/b")),
            ("/b", page("yes")),
            ("/round", redirect(302, "/round")),
        ]);
        let fetcher = Fetcher::plain(vec![address.clone()]);
        let get = |path: &str| fetcher.fetch(to(&format!("http://{address}{path}")));
        assert!(get("/out").unwrap_err().contains("not in the extension's"));
        assert!(asked_other.try_recv().is_err());
        assert_eq!(get("/in").unwrap().body, "yes");
        assert!(get("/round").is_err());
        drop(asked);

        // To another of its sites, without what it told the first.
        let both = Fetcher::plain(vec![address.clone(), other]);
        let mut request = to(&format!("http://{address}/out"));
        request.headers = vec![("Authorization".into(), "key".into())];
        assert_eq!(both.fetch(request).unwrap().body, "no");
        assert!(!asked_other.recv().unwrap().contains("key"));
    }

    #[test]
    fn a_huge_answer_is_refused() {
        let (address, _asked) = server(vec![("/a", page(&"x".repeat(MOST as usize + 1)))]);
        let fetcher = Fetcher::plain(vec![address.clone()]);
        assert!(fetcher.fetch(to(&format!("http://{address}/a"))).is_err());
    }
}
