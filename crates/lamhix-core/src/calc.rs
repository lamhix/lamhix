//! Inline calculator and unit conversion: type `2^10 * 3`, `sqrt(2)`, `5 km to mi`,
//! `72 f in c`, `1.5 gb to mb`. Arabic digits work too, and the languages' words for "to"
//! (`إلى`, `في`).
//!
//! Only answers queries that are clearly maths, so typing an app name never shows a result.

/// A calculator answer.
#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    pub value: f64,
    /// Formatted for display and for copying, with the unit when converting.
    pub text: String,
}

/// Evaluate `query`, or `None` if it isn't a calculation.
pub fn evaluate(query: &str) -> Option<Answer> {
    let query = normalize_to(query);
    let query = query.trim();
    if query.is_empty() || !query.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    if let Some(answer) = convert(query) {
        return Some(answer);
    }
    // A bare number is not a calculation.
    if query.parse::<f64>().is_ok() {
        return None;
    }
    let mut parser = Parser {
        tokens: tokenize(query)?,
        pos: 0,
    };
    let value = parser.expr()?;
    if parser.pos != parser.tokens.len() || !value.is_finite() {
        return None;
    }
    Some(Answer {
        value,
        text: format_number(value),
    })
}

/// Arabic-Indic digits, Arabic separators and operators to ASCII, in lowercase.
pub(crate) fn normalize(query: &str) -> String {
    let out: String = query
        .chars()
        .map(|c| match c {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            '٫' => '.',
            '٬' => ',',
            '×' => '*',
            '÷' => '/',
            '−' => '-',
            _ => c,
        })
        .collect();
    out.to_lowercase()
}

/// [`normalize`], with a language's word for "to" (a whole word, in any spelling) as
/// "to": "٥ km إلى m" → "5 km to m".
pub(crate) fn normalize_to(query: &str) -> String {
    let out = normalize(query);
    let to = &crate::lang::get().words.to;
    if to.is_empty() {
        return out;
    }
    out.split(' ')
        .map(|word| {
            if to.contains(&crate::lang::fold(word)) {
                "to"
            } else {
                word
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `<number> <unit> (to|in) <unit>`
fn convert(query: &str) -> Option<Answer> {
    let words: Vec<&str> = query.split_whitespace().collect();
    let (amount, from, to) = match words.as_slice() {
        [amount, from, "to" | "in" | "->" | "=", to] => (*amount, *from, *to),
        // "5km to mi": number glued to its unit.
        [amount_from, "to" | "in" | "->" | "=", to] => {
            let split = amount_from.find(|c: char| c.is_alphabetic() || c == '°')?;
            let (amount, from) = amount_from.split_at(split);
            (amount, from, *to)
        }
        _ => return None,
    };
    let amount: f64 = amount.replace(',', "").parse().ok()?;
    let (from, to) = (unit(from)?, unit(to)?);
    if from.kind != to.kind {
        return None;
    }
    let value = match from.kind {
        Kind::Temperature => from_kelvin(to_kelvin(amount, from.symbol), to.symbol),
        _ => amount * from.factor / to.factor,
    };
    Some(Answer {
        value,
        text: format!("{} {}", format_number(value), to.symbol),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Length,
    Mass,
    Temperature,
    Data,
    Time,
    Volume,
}

struct Unit {
    kind: Kind,
    /// Size in the kind's base unit (metre, gram, byte, second, litre).
    factor: f64,
    symbol: &'static str,
}

fn unit(name: &str) -> Option<Unit> {
    use Kind::*;
    let name = name.trim_end_matches('.');
    let (kind, factor, symbol) = match name {
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => (Length, 0.001, "mm"),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => (Length, 0.01, "cm"),
        "m" | "meter" | "meters" | "metre" | "metres" => (Length, 1., "m"),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => (Length, 1000., "km"),
        "in" | "inch" | "inches" => (Length, 0.0254, "in"),
        "ft" | "foot" | "feet" => (Length, 0.3048, "ft"),
        "yd" | "yard" | "yards" => (Length, 0.9144, "yd"),
        "mi" | "mile" | "miles" => (Length, 1609.344, "mi"),
        "mg" | "milligram" | "milligrams" => (Mass, 0.001, "mg"),
        "g" | "gram" | "grams" => (Mass, 1., "g"),
        "kg" | "kilo" | "kilos" | "kilogram" | "kilograms" => (Mass, 1000., "kg"),
        "t" | "ton" | "tons" | "tonne" | "tonnes" => (Mass, 1_000_000., "t"),
        "oz" | "ounce" | "ounces" => (Mass, 28.349523125, "oz"),
        "lb" | "lbs" | "pound" | "pounds" => (Mass, 453.59237, "lb"),
        "c" | "°c" | "celsius" => (Temperature, 0., "°C"),
        "f" | "°f" | "fahrenheit" => (Temperature, 0., "°F"),
        "k" | "kelvin" => (Temperature, 0., "K"),
        "b" | "byte" | "bytes" => (Data, 1., "B"),
        "kb" => (Data, 1e3, "KB"),
        "mb" => (Data, 1e6, "MB"),
        "gb" => (Data, 1e9, "GB"),
        "tb" => (Data, 1e12, "TB"),
        "kib" => (Data, 1024., "KiB"),
        "mib" => (Data, 1024f64.powi(2), "MiB"),
        "gib" => (Data, 1024f64.powi(3), "GiB"),
        "tib" => (Data, 1024f64.powi(4), "TiB"),
        "ms" | "millisecond" | "milliseconds" => (Time, 0.001, "ms"),
        "s" | "sec" | "secs" | "second" | "seconds" => (Time, 1., "s"),
        "min" | "mins" | "minute" | "minutes" => (Time, 60., "min"),
        "h" | "hr" | "hrs" | "hour" | "hours" => (Time, 3600., "h"),
        "d" | "day" | "days" => (Time, 86400., "d"),
        "wk" | "week" | "weeks" => (Time, 604800., "wk"),
        "ml" | "milliliter" | "milliliters" | "millilitre" | "millilitres" => (Volume, 0.001, "ml"),
        "l" | "liter" | "liters" | "litre" | "litres" => (Volume, 1., "l"),
        "gal" | "gallon" | "gallons" => (Volume, 3.785411784, "gal"),
        "cup" | "cups" => (Volume, 0.2365882365, "cup"),
        _ => return None,
    };
    Some(Unit {
        kind,
        factor,
        symbol,
    })
}

fn to_kelvin(value: f64, symbol: &str) -> f64 {
    match symbol {
        "°C" => value + 273.15,
        "°F" => (value - 32.) * 5. / 9. + 273.15,
        _ => value,
    }
}

fn from_kelvin(kelvin: f64, symbol: &str) -> f64 {
    match symbol {
        "°C" => kelvin - 273.15,
        "°F" => (kelvin - 273.15) * 9. / 5. + 32.,
        _ => kelvin,
    }
}

/// Up to 10 significant digits, no trailing zeros, thousands separated.
pub fn format_number(value: f64) -> String {
    if value == 0. {
        return "0".into();
    }
    let magnitude = value.abs().log10().floor() as i32;
    if !(-6..15).contains(&magnitude) {
        return format!("{value:.6e}");
    }
    let decimals = (9 - magnitude).clamp(0, 10) as usize;
    let fixed = format!("{value:.decimals$}");
    let fixed = if fixed.contains('.') {
        fixed
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        fixed
    };
    let (sign, digits) = fixed
        .strip_prefix('-')
        .map_or(("", fixed.as_str()), |rest| ("-", rest));
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    let mut grouped = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(c);
    }
    if fraction.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped}.{fraction}")
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Ident(String),
    Op(char),
}

fn tokenize(text: &str) -> Option<Vec<Token>> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_whitespace() || c == ',' {
            chars.next();
        } else if c.is_ascii_digit() || c == '.' {
            let mut number = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_digit() || d == '.' || d == '_' {
                    if d != '_' {
                        number.push(d);
                    }
                    chars.next();
                } else {
                    break;
                }
            }
            tokens.push(Token::Number(number.parse().ok()?));
        } else if c.is_ascii_alphabetic() {
            let mut ident = String::new();
            while let Some(&d) = chars.peek() {
                if d.is_ascii_alphanumeric() {
                    ident.push(d);
                    chars.next();
                } else {
                    break;
                }
            }
            tokens.push(Token::Ident(ident));
        } else if "+-*/^()%".contains(c) {
            tokens.push(Token::Op(c));
            chars.next();
        } else {
            return None;
        }
    }
    // Needs at least one operator or function: "42" alone is not maths.
    let has_operation = tokens
        .iter()
        .any(|t| matches!(t, Token::Op(_) | Token::Ident(_)));
    has_operation.then_some(tokens)
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn eat(&mut self, op: char) -> bool {
        if self.peek() == Some(&Token::Op(op)) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    // expr := term (('+' | '-') term)*
    fn expr(&mut self) -> Option<f64> {
        let mut value = self.term()?;
        loop {
            if self.eat('+') {
                value += self.term()?;
            } else if self.eat('-') {
                value -= self.term()?;
            } else {
                return Some(value);
            }
        }
    }

    // term := unary (('*' | '/' | '%') unary)*
    fn term(&mut self) -> Option<f64> {
        let mut value = self.unary()?;
        loop {
            if self.eat('*') {
                value *= self.unary()?;
            } else if self.eat('/') {
                value /= self.unary()?;
            } else if self.eat('%') {
                value %= self.unary()?;
            } else {
                return Some(value);
            }
        }
    }

    // unary := ('-' | '+') unary | power      (so -2^2 is -(2^2))
    fn unary(&mut self) -> Option<f64> {
        if self.eat('-') {
            Some(-self.unary()?)
        } else if self.eat('+') {
            self.unary()
        } else {
            self.power()
        }
    }

    // power := atom ('^' unary)?             (right associative, allows 2^-1)
    fn power(&mut self) -> Option<f64> {
        let base = self.atom()?;
        if self.eat('^') {
            Some(base.powf(self.unary()?))
        } else {
            Some(base)
        }
    }

    // atom := number | '(' expr ')' | constant | function '(' expr ')'
    fn atom(&mut self) -> Option<f64> {
        match self.peek()?.clone() {
            Token::Number(n) => {
                self.pos += 1;
                Some(n)
            }
            Token::Op('(') => {
                self.pos += 1;
                let value = self.expr()?;
                self.eat(')').then_some(value)
            }
            Token::Ident(name) => {
                self.pos += 1;
                match name.as_str() {
                    "pi" => return Some(std::f64::consts::PI),
                    "e" => return Some(std::f64::consts::E),
                    "tau" => return Some(std::f64::consts::TAU),
                    _ => {}
                }
                let function: fn(f64) -> f64 = match name.as_str() {
                    "sqrt" => f64::sqrt,
                    "cbrt" => f64::cbrt,
                    "abs" => f64::abs,
                    "sin" => f64::sin,
                    "cos" => f64::cos,
                    "tan" => f64::tan,
                    "asin" => f64::asin,
                    "acos" => f64::acos,
                    "atan" => f64::atan,
                    "ln" => f64::ln,
                    "log" => f64::log10,
                    "log2" => f64::log2,
                    "exp" => f64::exp,
                    "floor" => f64::floor,
                    "ceil" => f64::ceil,
                    "round" => f64::round,
                    _ => return None,
                };
                if !self.eat('(') {
                    return None;
                }
                let argument = self.expr()?;
                self.eat(')').then(|| function(argument))
            }
            Token::Op(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(query: &str) -> Option<String> {
        evaluate(query).map(|a| a.text)
    }

    #[test]
    fn arithmetic_with_precedence() {
        assert_eq!(text("2+3*4"), Some("14".into()));
        assert_eq!(text("(2+3)*4"), Some("20".into()));
        assert_eq!(text("2^3^2"), Some("512".into()));
        assert_eq!(text("-2^2"), Some("-4".into()));
        assert_eq!(text("2^-1"), Some("0.5".into()));
        assert_eq!(text("10 / 4"), Some("2.5".into()));
        assert_eq!(text("1/3"), Some("0.3333333333".into()));
        assert_eq!(text("1000000 * 3"), Some("3,000,000".into()));
        assert_eq!(text("17 % 5"), Some("2".into()));
    }

    #[test]
    fn functions_and_constants() {
        assert_eq!(text("sqrt(16)"), Some("4".into()));
        assert_eq!(text("2*pi"), Some("6.283185307".into()));
        assert_eq!(text("log(1000)"), Some("3".into()));
    }

    #[test]
    fn unit_conversions() {
        assert_eq!(text("5 km to mi"), Some("3.106855961 mi".into()));
        assert_eq!(text("100 c to f"), Some("212 °F".into()));
        assert_eq!(text("72 f in c"), Some("22.22222222 °C".into()));
        assert_eq!(text("1.5 gb to mb"), Some("1,500 MB".into()));
        assert_eq!(text("90 min to h"), Some("1.5 h".into()));
        assert_eq!(text("10kg to lb"), Some("22.04622622 lb".into()));
        assert_eq!(text("5 km to kg"), None, "different kinds don't convert");
    }

    #[test]
    fn arabic_input() {
        assert_eq!(text("٣ × ٤"), Some("12".into()));
        assert_eq!(text("٥ km الى m"), Some("5,000 m".into()));
    }

    #[test]
    fn ignores_things_that_are_not_maths() {
        assert_eq!(text("chrome"), None);
        assert_eq!(text("42"), None);
        assert_eq!(text("windows 11"), None);
        assert_eq!(text("7zip"), None);
        assert_eq!(text("1/0"), None);
        assert_eq!(text("2+"), None);
    }
}
