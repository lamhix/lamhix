//! Currency conversion: `100 usd to jod`, `$50 in eur`, `٢٠ دولار الى دينار`.
//!
//! Rates (base USD) come from the free open.er-api.com feed by ExchangeRate-API, fetched by
//! the app in the background and cached; conversion itself never waits on the network.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use serde::{Deserialize, Serialize};

use crate::items::{Action, Glyph, Item};

/// Where the app downloads rates from; parse the body with [`Rates::from_feed`].
pub const FEED: &str = "https://open.er-api.com/v6/latest/USD";
/// Refetch after this long.
pub const MAX_AGE_SECS: u64 = 12 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    /// When the provider last updated them, seconds since the Unix epoch.
    pub updated: u64,
    /// Units of each currency per US dollar.
    pub rates: HashMap<String, f64>,
}

impl Rates {
    pub fn cache_path() -> Option<PathBuf> {
        dirs::cache_dir().map(|d| d.join("lamhix").join("rates.json"))
    }

    pub fn load(path: &Path) -> Option<Self> {
        serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, serde_json::to_vec(self)?)?;
        Ok(())
    }

    /// Read the body of [`FEED`].
    pub fn from_feed(body: &str) -> anyhow::Result<Self> {
        #[derive(Deserialize)]
        struct Response {
            result: String,
            time_last_update_unix: u64,
            rates: HashMap<String, f64>,
        }
        let response: Response = serde_json::from_str(body).context("reading exchange rates")?;
        anyhow::ensure!(
            response.result == "success",
            "the rates feed said {}",
            response.result
        );
        Ok(Self {
            updated: response.time_last_update_unix,
            rates: response.rates,
        })
    }

    fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        Some(amount / self.rates.get(from)? * self.rates.get(to)?)
    }
}

/// A currency name, symbol or code to its ISO code.
fn code(word: &str, rates: &Rates) -> Option<String> {
    let word = crate::layouts::normalize_arabic(&word.trim().to_lowercase());
    let named = match word.as_str() {
        "$" | "dollar" | "dollars" => "USD",
        "€" | "euro" | "euros" => "EUR",
        "£" | "pound" | "pounds" | "sterling" => "GBP",
        "¥" | "yen" => "JPY",
        "₹" | "rupee" | "rupees" => "INR",
        "dinar" | "dinars" => "JOD",
        "riyal" | "riyals" => "SAR",
        "dirham" | "dirhams" => "AED",
        "lira" => "TRY",
        "shekel" | "shekels" | "₪" => "ILS",
        _ => crate::lang::get().currency(&word).unwrap_or_default(),
    };
    let code = if named.is_empty() {
        word.to_uppercase()
    } else {
        named.to_string()
    };
    rates.rates.contains_key(&code).then_some(code)
}

/// The currency in a word that starts with a language's glued "to": "بالدولار" → "دولار".
fn glued_to(word: &str) -> Option<String> {
    let word = crate::lang::fold(word);
    crate::lang::get()
        .words
        .to_prefix
        .iter()
        .find_map(|prefix| {
            let rest = word.strip_prefix(prefix.as_str())?;
            (rest.chars().count() >= 2).then(|| rest.to_string())
        })
}

/// `<amount> <currency> (to|in) <currency>`, with the amount and first currency possibly
/// glued (`100usd`, `$100`).
pub fn answer(query: &str, rates: Option<&Rates>) -> Option<Item> {
    let rates = rates?;
    let text = crate::calc::normalize_to(query);
    let words: Vec<&str> = text.split_whitespace().collect();
    let (amount_from, to) = match words.as_slice() {
        [a, b, "to" | "in" | "=", to] => (format!("{a} {b}"), (*to).to_string()),
        [a, "to" | "in" | "=", to] => ((*a).to_string(), (*to).to_string()),
        // "٥٠ دينار بالدولار": "to" glued to the currency.
        [a, b, glued] => (format!("{a} {b}"), glued_to(glued)?),
        [a, glued] => ((*a).to_string(), glued_to(glued)?),
        _ => return None,
    };
    let (amount, from) = split_amount(&amount_from)?;
    let from = code(&from, rates)?;
    let to = code(&to, rates)?;
    if from == to {
        return None;
    }
    let value = rates.convert(amount, &from, &to)?;
    let shown = money(value);
    let updated = jiff::Timestamp::from_second(rates.updated as i64)
        .map(|t| t.strftime("%-d %b").to_string())
        .unwrap_or_default();
    Some(
        Item::new(
            "currency",
            format!("{shown} {to}"),
            Action::Copy(shown.clone()),
        )
        .subtitle(format!(
            "{} {from} = {shown} {to} · rates by exchangerate-api.com, {updated}",
            money(amount)
        ))
        .kind("Currency")
        .glyph(Glyph::Text("💱".into()))
        .large(),
    )
}

/// "100 usd", "100usd", "$100", "usd 100" → (100, "usd").
fn split_amount(text: &str) -> Option<(f64, String)> {
    let text = text.trim();
    let parse = |s: &str| s.replace(',', "").parse::<f64>().ok();
    if let Some((a, b)) = text.split_once(' ') {
        return parse(a)
            .map(|n| (n, b.to_string()))
            .or_else(|| parse(b).map(|n| (n, a.to_string())));
    }
    let first_digit = text.find(|c: char| c.is_ascii_digit())?;
    if first_digit > 0 {
        let (symbol, number) = text.split_at(first_digit);
        return Some((parse(number)?, symbol.to_string()));
    }
    let split = text.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))?;
    let (number, unit) = text.split_at(split);
    Some((parse(number)?, unit.to_string()))
}

fn money(value: f64) -> String {
    let rounded = if value.abs() >= 1. {
        (value * 100.).round() / 100.
    } else {
        (value * 10_000.).round() / 10_000.
    };
    crate::calc::format_number(rounded)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rates() -> Rates {
        Rates {
            updated: 1_765_843_200,
            rates: HashMap::from([
                ("USD".into(), 1.0),
                ("JOD".into(), 0.709),
                ("EUR".into(), 0.9),
                ("SAR".into(), 3.75),
                ("ILS".into(), 3.2),
            ]),
        }
    }

    fn title(query: &str) -> Option<String> {
        answer(query, Some(&rates())).map(|item| item.title)
    }

    #[test]
    fn converts_codes_symbols_and_words() {
        assert_eq!(title("100 usd to jod").as_deref(), Some("70.9 JOD"));
        assert_eq!(title("100usd in eur").as_deref(), Some("90 EUR"));
        assert_eq!(title("$100 to eur").as_deref(), Some("90 EUR"));
        assert_eq!(title("75 sar to usd").as_deref(), Some("20 USD"));
        assert_eq!(title("١٠٠ دولار الى دينار").as_deref(), Some("70.9 JOD"));
        // "to" glued to the currency, and hamza on the alef.
        assert_eq!(title("١٠٠ دولار بالدينار").as_deref(), Some("70.9 JOD"));
        assert_eq!(title("100 دولار إلى دينار").as_deref(), Some("70.9 JOD"));
        assert_eq!(title("1 jod to usd").as_deref(), Some("1.41 USD"));
        for query in ["100 usd to shekel", "100 دولار بالشيكل", "100 دولار الى شيكل"]
        {
            assert_eq!(title(query).as_deref(), Some("320 ILS"), "{query}");
        }
        for query in [
            "100 dólares a euros",
            "100 долларов в евро",
            "100 美元 到 欧元",
        ] {
            assert_eq!(title(query).as_deref(), Some("90 EUR"), "{query}");
        }
    }

    #[test]
    fn reads_the_feed() {
        let body = r#"{"result":"success","time_last_update_unix":1765843200,"rates":{"USD":1,"JOD":0.709}}"#;
        let rates = Rates::from_feed(body).unwrap();
        assert_eq!(rates.rates["JOD"], 0.709);
        assert!(
            Rates::from_feed(r#"{"result":"error","time_last_update_unix":0,"rates":{}}"#).is_err()
        );
    }

    #[test]
    fn ignores_everything_else() {
        assert!(title("5 km to mi").is_none());
        assert!(title("100 usd to xyz").is_none());
        assert!(title("usd").is_none());
        assert!(answer("100 usd to jod", None).is_none());
    }
}
