//! Small answers developers reach for a browser tab to get: colours, UUIDs, passwords,
//! base64, URL encoding, timestamps, the time elsewhere, your IP. Each row copies.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::items::{Action, Glyph, Item};

/// Every tool row for `query`, best first.
pub fn answers(query: &str) -> Vec<Item> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let mut items = Vec::new();
    items.extend(color(query));
    items.extend(generate(query));
    items.extend(encoding(query));
    items.extend(time(query));
    items
}

fn copy_row(id: &str, title: String, subtitle: &str, glyph: Glyph) -> Item {
    Item::new(id, title.clone(), Action::Copy(title))
        .subtitle(subtitle)
        .kind("Tool")
        .glyph(glyph)
}

fn text(glyph: &str) -> Glyph {
    Glyph::Text(glyph.into())
}

// ---- colours -------------------------------------------------------------------------

fn color(query: &str) -> Vec<Item> {
    let Some(rgb) = parse_color(query) else {
        return Vec::new();
    };
    let (r, g, b) = ((rgb >> 16) & 0xff, (rgb >> 8) & 0xff, rgb & 0xff);
    let (h, s, l) = to_hsl(r, g, b);
    let swatch = Glyph::Color(rgb);
    vec![
        copy_row("tool:hex", format!("#{rgb:06x}"), "Hex", swatch.clone()),
        copy_row(
            "tool:rgb",
            format!("rgb({r}, {g}, {b})"),
            "RGB",
            swatch.clone(),
        ),
        copy_row("tool:hsl", format!("hsl({h}, {s}%, {l}%)"), "HSL", swatch),
    ]
}

/// `#rgb`, `#rrggbb`, `rgb(r, g, b)` or `hsl(h, s%, l%)` as 0xRRGGBB.
pub(crate) fn parse_color(text: &str) -> Option<u32> {
    let text = text.trim().to_lowercase();
    if let Some(hex) = text.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        return match hex.len() {
            3 => {
                let v = u32::from_str_radix(hex, 16).ok()?;
                let (r, g, b) = ((v >> 8) & 0xf, (v >> 4) & 0xf, v & 0xf);
                Some(((r * 17) << 16) | ((g * 17) << 8) | (b * 17))
            }
            6 => u32::from_str_radix(hex, 16).ok(),
            _ => None,
        };
    }
    let numbers = |body: &str| -> Option<Vec<f64>> {
        body.split([',', ' '])
            .filter(|part| !part.is_empty())
            .map(|part| part.trim_end_matches('%').parse().ok())
            .collect()
    };
    if let Some(body) = text.strip_prefix("rgb(").and_then(|t| t.strip_suffix(')')) {
        let [r, g, b] = numbers(body)?[..] else {
            return None;
        };
        let channel = |v: f64| (0.0..=255.0).contains(&v).then_some(v.round() as u32);
        return Some((channel(r)? << 16) | (channel(g)? << 8) | channel(b)?);
    }
    if let Some(body) = text.strip_prefix("hsl(").and_then(|t| t.strip_suffix(')')) {
        let [h, s, l] = numbers(body)?[..] else {
            return None;
        };
        if !(0.0..=100.0).contains(&s) || !(0.0..=100.0).contains(&l) {
            return None;
        }
        return Some(from_hsl(h.rem_euclid(360.), s / 100., l / 100.));
    }
    None
}

fn to_hsl(r: u32, g: u32, b: u32) -> (u32, u32, u32) {
    let (r, g, b) = (r as f64 / 255., g as f64 / 255., b as f64 / 255.);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.;
    let d = max - min;
    let (h, s) = if d == 0. {
        (0., 0.)
    } else {
        let s = d / (1. - (2. * l - 1.).abs());
        let h = if max == r {
            60. * ((g - b) / d).rem_euclid(6.)
        } else if max == g {
            60. * ((b - r) / d + 2.)
        } else {
            60. * ((r - g) / d + 4.)
        };
        (h, s)
    };
    (
        h.round() as u32 % 360,
        (s * 100.).round() as u32,
        (l * 100.).round() as u32,
    )
}

fn from_hsl(h: f64, s: f64, l: f64) -> u32 {
    let c = (1. - (2. * l - 1.).abs()) * s;
    let x = c * (1. - ((h / 60.).rem_euclid(2.) - 1.).abs());
    let m = l - c / 2.;
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.),
        1 => (x, c, 0.),
        2 => (0., c, x),
        3 => (0., x, c),
        4 => (x, 0., c),
        _ => (c, 0., x),
    };
    let byte = |v: f64| ((v + m) * 255.).round().clamp(0., 255.) as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

// ---- generators ----------------------------------------------------------------------

fn generate(query: &str) -> Vec<Item> {
    let lower = crate::layouts::normalize_arabic(&query.to_lowercase());
    let mut words = lower.split_whitespace();
    match (words.next(), words.next(), words.next()) {
        (Some("uuid" | "guid"), None, None) => vec![copy_row(
            "tool:uuid",
            uuid_v4(),
            "Random UUID (v4)",
            text("#"),
        )],
        (Some(word), length, None)
            if crate::lang::is_word(
                word,
                &["password", "pass", "pwd"],
                &crate::lang::get().words.password,
            ) =>
        {
            let length = match length {
                None => 20,
                Some(n) => match n.parse::<usize>() {
                    Ok(n) if (4..=128).contains(&n) => n,
                    _ => return Vec::new(),
                },
            };
            vec![copy_row(
                "tool:password",
                password(length),
                &format!("Random password, {length} characters"),
                text("🔑"),
            )]
        }
        (Some("ip"), None, None) => local_ip()
            .map(|ip| vec![copy_row("tool:ip", ip, "Local IP address", text("⌖"))])
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).expect("the OS random number generator failed");
    bytes
}

pub(crate) fn uuid_v4() -> String {
    let mut b: [u8; 16] = random_bytes();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|byte| format!("{byte:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn password(length: usize) -> String {
    // No look-alikes (0/O, 1/l/I) so it can be read out or typed.
    const CHARS: &[u8] = b"abcdefghijkmnopqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789-_.!@#%+=";
    let mut out = String::with_capacity(length);
    while out.len() < length {
        for byte in random_bytes::<64>() {
            // Reject the top of the range so every character is equally likely.
            let limit = 256 - 256 % CHARS.len();
            if (byte as usize) < limit && out.len() < length {
                out.push(CHARS[byte as usize % CHARS.len()] as char);
            }
        }
    }
    out
}

/// The address this machine uses to reach the internet. Nothing is sent: connecting a
/// UDP socket only picks the route.
fn local_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    Some(socket.local_addr().ok()?.ip().to_string())
}

// ---- encodings -----------------------------------------------------------------------

fn encoding(query: &str) -> Vec<Item> {
    let Some((command, rest)) = query.split_once(' ') else {
        return Vec::new();
    };
    let rest = rest.trim();
    if rest.is_empty() {
        return Vec::new();
    }
    match command.to_lowercase().as_str() {
        "b64" | "base64" => vec![copy_row(
            "tool:b64",
            base64_encode(rest.as_bytes()),
            "Base64",
            text("⇄"),
        )],
        "b64d" | "unbase64" => base64_decode(rest)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .map(|decoded| vec![copy_row("tool:b64d", decoded, "Decoded base64", text("⇄"))])
            .unwrap_or_default(),
        "urlencode" | "encode" => vec![copy_row(
            "tool:urlencode",
            crate::web::encode(rest),
            "URL-encoded",
            text("%"),
        )],
        "urldecode" | "decode" => url_decode(rest)
            .map(|decoded| {
                vec![copy_row(
                    "tool:urldecode",
                    decoded,
                    "URL-decoded",
                    text("%"),
                )]
            })
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub(crate) fn base64_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = ((chunk[0] as u32) << 16)
            | ((*chunk.get(1).unwrap_or(&0) as u32) << 8)
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(BASE64[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0;
    for c in text.bytes() {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

fn url_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = std::str::from_utf8(bytes.get(i + 1..i + 3)?).ok()?;
                out.push(u8::from_str_radix(hex, 16).ok()?);
                i += 3;
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

// ---- time ----------------------------------------------------------------------------

const CITIES: &[(&str, &str)] = &[
    ("tokyo", "Asia/Tokyo"),
    ("london", "Europe/London"),
    ("new york", "America/New_York"),
    ("nyc", "America/New_York"),
    ("san francisco", "America/Los_Angeles"),
    ("sf", "America/Los_Angeles"),
    ("los angeles", "America/Los_Angeles"),
    ("la", "America/Los_Angeles"),
    ("seattle", "America/Los_Angeles"),
    ("chicago", "America/Chicago"),
    ("toronto", "America/Toronto"),
    ("paris", "Europe/Paris"),
    ("berlin", "Europe/Berlin"),
    ("amsterdam", "Europe/Amsterdam"),
    ("madrid", "Europe/Madrid"),
    ("istanbul", "Europe/Istanbul"),
    ("moscow", "Europe/Moscow"),
    ("dubai", "Asia/Dubai"),
    ("riyadh", "Asia/Riyadh"),
    ("doha", "Asia/Qatar"),
    ("kuwait", "Asia/Kuwait"),
    ("amman", "Asia/Amman"),
    ("beirut", "Asia/Beirut"),
    ("damascus", "Asia/Damascus"),
    ("baghdad", "Asia/Baghdad"),
    ("cairo", "Africa/Cairo"),
    ("jerusalem", "Asia/Hebron"),
    ("gaza", "Asia/Gaza"),
    ("ramallah", "Asia/Hebron"),
    ("casablanca", "Africa/Casablanca"),
    ("tunis", "Africa/Tunis"),
    ("algiers", "Africa/Algiers"),
    ("delhi", "Asia/Kolkata"),
    ("mumbai", "Asia/Kolkata"),
    ("bangalore", "Asia/Kolkata"),
    ("beijing", "Asia/Shanghai"),
    ("shanghai", "Asia/Shanghai"),
    ("hong kong", "Asia/Hong_Kong"),
    ("singapore", "Asia/Singapore"),
    ("seoul", "Asia/Seoul"),
    ("sydney", "Australia/Sydney"),
    ("utc", "UTC"),
];

fn time(query: &str) -> Vec<Item> {
    let lower = &*crate::lang::fold(query);
    let clock = text("◷");

    let words = &crate::lang::get().words;
    if crate::lang::is_word(lower, &["now", "time", "date"], &words.now) {
        let now = Zoned::now();
        return vec![
            copy_row(
                "tool:now",
                now.strftime("%A %-d %B %Y, %H:%M").to_string(),
                "Now",
                clock.clone(),
            ),
            copy_row(
                "tool:unix",
                now.timestamp().as_second().to_string(),
                "Unix timestamp",
                clock.clone(),
            ),
            copy_row(
                "tool:iso",
                now.timestamp().to_string(),
                "ISO 8601 (UTC)",
                clock,
            ),
        ];
    }

    // A Unix timestamp in seconds (9-10 digits) or milliseconds (13).
    if lower.bytes().all(|b| b.is_ascii_digit()) && matches!(lower.len(), 9 | 10 | 13) {
        let n: i64 = lower.parse().unwrap_or_default();
        let stamp = if lower.len() == 13 {
            Timestamp::from_millisecond(n)
        } else {
            Timestamp::from_second(n)
        };
        if let Ok(stamp) = stamp {
            let local = stamp.to_zoned(TimeZone::system());
            return vec![
                copy_row(
                    "tool:fromunix",
                    local.strftime("%A %-d %B %Y, %H:%M:%S").to_string(),
                    "Unix timestamp, in your time zone",
                    clock.clone(),
                ),
                copy_row("tool:fromunix-utc", stamp.to_string(), "In UTC", clock),
            ];
        }
    }

    // "time in tokyo", "tokyo time", "الوقت في دبي": the first reading that is a city.
    let zone_of = |city: &str| {
        let city = city.trim();
        CITIES
            .iter()
            .find(|(name, _)| *name == city)
            .map(|(_, zone)| *zone)
            .or_else(|| crate::lang::get().city(city))
    };
    let city = std::iter::once("time in")
        .chain(words.time_in.iter().map(String::as_str))
        .filter_map(|prefix| lower.strip_prefix(prefix))
        .chain(lower.strip_suffix(" time"))
        // Others say it after the city: "東京の時間".
        .chain(
            words
                .time_in
                .iter()
                .filter_map(|word| lower.strip_suffix(word.as_str())),
        )
        .find(|city| zone_of(city).is_some());
    if let Some(city) = city
        && let Some(zone) = zone_of(city)
        && let Ok(tz) = TimeZone::get(zone)
    {
        let there = Timestamp::now().to_zoned(tz);
        return vec![copy_row(
            "tool:city",
            there.strftime("%H:%M, %A").to_string(),
            &format!("Time in {}", city.trim()),
            clock,
        )];
    }

    // "days until 2027-01-01", "days since 2020-03-01"
    for (prefix, until) in [
        ("days until ", true),
        ("days to ", true),
        ("days since ", false),
    ] {
        if let Some(date) = lower.strip_prefix(prefix)
            && let Ok(date) = date.trim().parse::<Date>()
        {
            let today = Zoned::now().date();
            let span = if until {
                today.until(date)
            } else {
                date.until(today)
            };
            if let Ok(span) = span {
                let days = span.get_days();
                return vec![copy_row(
                    "tool:days",
                    format!("{days} days"),
                    &format!("{}{date}", if until { "Until " } else { "Since " }),
                    clock,
                )];
            }
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn titles(query: &str) -> Vec<String> {
        answers(query).into_iter().map(|item| item.title).collect()
    }

    #[test]
    fn colors_in_every_format() {
        assert_eq!(
            titles("#ff8800"),
            vec!["#ff8800", "rgb(255, 136, 0)", "hsl(32, 100%, 50%)"]
        );
        assert_eq!(titles("#f80")[0], "#ff8800");
        assert_eq!(titles("rgb(255, 136, 0)")[0], "#ff8800");
        assert_eq!(titles("hsl(32, 100%, 50%)")[0], "#ff8800");
        assert!(titles("#zzz").is_empty());
        assert!(titles("#1234").is_empty());
    }

    #[test]
    fn generators() {
        let uuid = &titles("uuid")[0];
        assert_eq!(uuid.len(), 36);
        assert_eq!(&uuid[14..15], "4");
        assert_eq!(titles("password 32")[0].len(), 32);
        assert_eq!(titles("pass")[0].len(), 20);
        assert!(titles("password 2").is_empty());
        assert_ne!(titles("uuid"), titles("uuid"));
    }

    #[test]
    fn encodings_round_trip() {
        assert_eq!(titles("b64 hello world"), vec!["aGVsbG8gd29ybGQ="]);
        assert_eq!(titles("b64d aGVsbG8gd29ybGQ="), vec!["hello world"]);
        assert_eq!(titles("b64 مرحبا").len(), 1);
        let encoded = &titles("b64 مرحبا")[0];
        assert_eq!(titles(&format!("b64d {encoded}")), vec!["مرحبا"]);
        assert_eq!(titles("urlencode a b&c"), vec!["a%20b%26c"]);
        assert_eq!(titles("urldecode a%20b%26c"), vec!["a b&c"]);
    }

    #[test]
    fn timestamps_and_dates() {
        assert_eq!(titles("1700000000")[1], "2023-11-14T22:13:20Z");
        assert_eq!(titles("1700000000000")[1], "2023-11-14T22:13:20Z");
        assert_eq!(titles("now").len(), 3);
        assert_eq!(titles("time in tokyo").len(), 1);
        assert_eq!(titles("الوقت في دبي").len(), 1);
        assert_eq!(titles("الساعة بدبي").len(), 1);
        assert_eq!(titles("الوقت في إسطنبول").len(), 1);
        assert_eq!(titles("london time").len(), 1);
        assert!(titles("time in atlantis").is_empty());
        assert!(titles("days until 2099-01-01")[0].ends_with(" days"));
    }

    #[test]
    fn stays_quiet_otherwise() {
        assert!(titles("chrome").is_empty());
        assert!(titles("visual studio code").is_empty());
        assert!(titles("12345").is_empty());
    }
}
