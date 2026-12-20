//! The web from the launcher: `yt lofi` searches YouTube, `github.com/zed-industries`
//! opens the page, and anything else offers a web search as the last row.

use crate::items::{Action, Glyph, Item};

/// Sites reachable by typing their prefix, a space, then the search. Single letters are
/// avoided (only `g`), so "x box" or "r studio" still find apps.
pub struct Site {
    pub prefix: &'static str,
    pub name: &'static str,
    /// `{q}` is replaced by the percent-encoded search.
    pub url: &'static str,
}

pub const SITES: &[Site] = &[
    Site {
        prefix: "g",
        name: "Google",
        url: "https://www.google.com/search?q={q}",
    },
    Site {
        prefix: "ddg",
        name: "DuckDuckGo",
        url: "https://duckduckgo.com/?q={q}",
    },
    Site {
        prefix: "bing",
        name: "Bing",
        url: "https://www.bing.com/search?q={q}",
    },
    Site {
        prefix: "brave",
        name: "Brave Search",
        url: "https://search.brave.com/search?q={q}",
    },
    Site {
        prefix: "kagi",
        name: "Kagi",
        url: "https://kagi.com/search?q={q}",
    },
    Site {
        prefix: "yt",
        name: "YouTube",
        url: "https://www.youtube.com/results?search_query={q}",
    },
    Site {
        prefix: "gh",
        name: "GitHub",
        url: "https://github.com/search?q={q}",
    },
    Site {
        prefix: "wiki",
        name: "Wikipedia",
        url: "https://en.wikipedia.org/w/index.php?search={q}",
    },
    Site {
        prefix: "ويكي",
        name: "ويكيبيديا",
        url: "https://ar.wikipedia.org/w/index.php?search={q}",
    },
    Site {
        prefix: "maps",
        name: "Google Maps",
        url: "https://www.google.com/maps/search/{q}",
    },
    Site {
        prefix: "img",
        name: "Google Images",
        url: "https://www.google.com/search?tbm=isch&q={q}",
    },
    Site {
        prefix: "reddit",
        name: "Reddit",
        url: "https://www.reddit.com/search/?q={q}",
    },
    Site {
        prefix: "so",
        name: "Stack Overflow",
        url: "https://stackoverflow.com/search?q={q}",
    },
    Site {
        prefix: "crates",
        name: "crates.io",
        url: "https://crates.io/search?q={q}",
    },
    Site {
        prefix: "docs",
        name: "docs.rs",
        url: "https://docs.rs/releases/search?query={q}",
    },
    Site {
        prefix: "npm",
        name: "npm",
        url: "https://www.npmjs.com/search?q={q}",
    },
    Site {
        prefix: "mdn",
        name: "MDN",
        url: "https://developer.mozilla.org/en-US/search?q={q}",
    },
    Site {
        prefix: "amz",
        name: "Amazon",
        url: "https://www.amazon.com/s?k={q}",
    },
];

/// Engine used for the fallback row, by name or prefix (`google`, `ddg`…).
pub fn engine(name: &str) -> &'static Site {
    let name = name.trim().to_lowercase();
    SITES
        .iter()
        .find(|site| site.prefix == name || site.name.to_lowercase() == name)
        .unwrap_or(&SITES[0])
}

/// The row for a site prefix (`yt lofi`), if the query starts with one.
pub fn prefixed(query: &str) -> Option<Item> {
    let (prefix, rest) = query.trim_start().split_once(' ')?;
    let rest = rest.trim();
    if rest.is_empty() {
        return None;
    }
    let site = SITES
        .iter()
        .find(|site| site.prefix == prefix.to_lowercase())?;
    Some(search_item(site, rest))
}

/// Translate: `tr hello` into Arabic, `tr مرحبا` (or a language's word: `ترجم مرحبا`)
/// into English.
pub fn translate(query: &str) -> Option<Item> {
    let words = &crate::lang::get().words.translate;
    let rest = crate::lang::after_word(query, &["tr"], words)?.trim();
    if rest.is_empty() {
        return None;
    }
    let arabic = rest.chars().any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));
    let (to, label) = if arabic {
        ("en", "English")
    } else {
        ("ar", "Arabic")
    };
    let url = format!(
        "https://translate.google.com/?sl=auto&tl={to}&text={}",
        encode(rest)
    );
    Some(
        Item::new(
            "web:translate",
            format!("Translate “{rest}”"),
            Action::Open(url),
        )
        .subtitle(format!("Google Translate, into {label}"))
        .kind("Web")
        .glyph(Glyph::Text("文".into())),
    )
}

/// The row that searches the web for the whole query.
pub fn fallback(query: &str, engine: &Site) -> Option<Item> {
    let query = query.trim();
    (!query.is_empty()).then(|| search_item(engine, query))
}

fn search_item(site: &Site, query: &str) -> Item {
    let url = site.url.replace("{q}", &encode(query));
    Item::new(
        format!("web:{}", site.prefix),
        format!("Search {} for “{query}”", site.name),
        Action::Open(url),
    )
    .kind("Web")
    .glyph(Glyph::Text("🔎".into()))
}

/// A row that opens `query` when it looks like a web address.
pub fn address(query: &str) -> Option<Item> {
    let text = query.trim();
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let url = if text.starts_with("http://") || text.starts_with("https://") {
        text.to_string()
    } else if looks_like_domain(text) {
        let local = text.starts_with("localhost") || text.starts_with("127.0.0.1");
        format!("{}://{text}", if local { "http" } else { "https" })
    } else {
        return None;
    };
    Some(
        Item::new("web:address", format!("Open {text}"), Action::Open(url))
            .kind("Web")
            .glyph(Glyph::Text("🌐".into())),
    )
}

fn looks_like_domain(text: &str) -> bool {
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host, None),
    };
    if port.is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    if host == "localhost" || host == "127.0.0.1" {
        return port.is_some() || text.contains('/');
    }
    let labels: Vec<&str> = host.split('.').collect();
    let Some(tld) = labels.last() else {
        return false;
    };
    labels.len() >= 2
        && labels
            .iter()
            .all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'))
        && (2..=24).contains(&tld.len())
        && tld.chars().all(|c| c.is_ascii_alphabetic())
        // "file.txt", "setup.exe": files, not sites.
        && !["txt", "exe", "md", "rs", "pdf", "png", "jpg", "zip", "json", "toml", "lnk"]
            .contains(&tld.to_lowercase().as_str())
}

/// Percent-encode for a URL query: everything but unreserved characters.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(item: Option<Item>) -> Option<String> {
        item.and_then(|item| match item.action {
            Action::Open(url) => Some(url),
            _ => None,
        })
    }

    #[test]
    fn site_prefixes() {
        assert_eq!(
            url(prefixed("yt lofi beats")).as_deref(),
            Some("https://www.youtube.com/results?search_query=lofi%20beats")
        );
        assert_eq!(
            url(prefixed("gh gpui")).as_deref(),
            Some("https://github.com/search?q=gpui")
        );
        assert!(prefixed("yt ").is_none());
        assert!(prefixed("steam").is_none());
        assert!(prefixed("zzz thing").is_none());
    }

    #[test]
    fn addresses() {
        assert_eq!(
            url(address("github.com/lamhix")).as_deref(),
            Some("https://github.com/lamhix")
        );
        assert_eq!(
            url(address("localhost:3000")).as_deref(),
            Some("http://localhost:3000")
        );
        assert!(address("https://x.com").is_some());
        assert!(address("notes.txt").is_none());
        assert!(address("visual studio").is_none());
        assert!(address("v1.2").is_none());
        assert!(address("chrome").is_none());
    }

    #[test]
    fn translate_picks_the_other_language() {
        assert!(url(translate("tr hello")).unwrap().contains("tl=ar"));
        assert!(url(translate("ترجم مرحبا")).unwrap().contains("tl=en"));
    }

    #[test]
    fn encodes_unicode_and_reserved_characters() {
        assert_eq!(encode("a b&c"), "a%20b%26c");
        assert_eq!(encode("مرحبا"), "%D9%85%D8%B1%D8%AD%D8%A8%D8%A7");
    }
}
