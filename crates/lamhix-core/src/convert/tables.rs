//! Tables: Excel and OpenDocument files, CSV and lists of records in JSON.

use std::fmt::Write as _;
use std::io::Cursor;

use calamine::{Data, Reader as _};
use serde_json::{Map, Value};

use super::Target;

type Row = Vec<Value>;

/// A sheet and its name; a file that is one has none.
struct Sheet {
    name: Option<String>,
    rows: Vec<Row>,
}

/// Turn a table with this `ending` into `target`: the text of a file, or for a CSV of a
/// workbook the name and the text of one for each sheet.
pub fn convert(
    bytes: &[u8],
    ending: &str,
    target: Target,
) -> Result<Vec<(Option<String>, String)>, String> {
    let mut sheets = read(bytes, ending)?;
    sheets.retain(|sheet| !sheet.rows.is_empty());
    if sheets.is_empty() {
        return Err("The table is empty.".into());
    }
    let alone = sheets.len() == 1;
    if target == Target::Csv {
        let one = |sheet: Sheet| {
            // Excel takes it for an old encoding without the mark at the start.
            let text = format!("\u{feff}{}", to_csv(&sheet.rows));
            (sheet.name.filter(|_| !alone), text)
        };
        return Ok(sheets.into_iter().map(one).collect());
    }
    let value = if alone {
        records(sheets.remove(0).rows)
    } else {
        let sheets = sheets.into_iter();
        let named = |sheet: Sheet| (sheet.name.unwrap_or_default(), records(sheet.rows));
        Value::Object(sheets.map(named).collect())
    };
    let text = serde_json::to_string_pretty(&value).map_err(|err| err.to_string())?;
    Ok(vec![(None, text + "\n")])
}

fn read(bytes: &[u8], ending: &str) -> Result<Vec<Sheet>, String> {
    let rows = match ending {
        "csv" | "tsv" => from_csv(&decode(bytes)),
        "json" => from_json(&decode(bytes))?,
        _ => return workbook(bytes),
    };
    Ok(vec![Sheet { name: None, rows }])
}

fn workbook(bytes: &[u8]) -> Result<Vec<Sheet>, String> {
    let failed = |err: calamine::Error| {
        log::warn!("could not read the workbook: {err}");
        "It can't be read. It may be damaged, or closed with a password.".to_string()
    };
    let mut book = calamine::open_workbook_auto_from_rs(Cursor::new(bytes)).map_err(failed)?;
    let mut sheets = Vec::new();
    for name in book.sheet_names() {
        // A sheet of charts has no cells.
        let Ok(range) = book.worksheet_range(&name) else {
            continue;
        };
        let rows = range.rows().map(|row| row.iter().map(cell).collect());
        sheets.push(Sheet {
            name: Some(name),
            rows: trimmed(rows.collect()),
        });
    }
    Ok(sheets)
}

/// Without the empty rows at the end.
fn trimmed(mut rows: Vec<Row>) -> Vec<Row> {
    let filled = |row: &Row| row.iter().any(|cell| !cell.is_null());
    let end = rows.iter().rposition(filled).map_or(0, |last| last + 1);
    rows.truncate(end);
    rows
}

fn cell(cell: &Data) -> Value {
    match cell {
        Data::Empty => Value::Null,
        Data::String(text) if text.is_empty() => Value::Null,
        Data::Int(number) => (*number).into(),
        // A whole number is one, not 3.0.
        Data::Float(number) if number.fract() == 0. && number.abs() < 1e15 => {
            (*number as i64).into()
        }
        Data::Float(number) => (*number).into(),
        Data::Bool(yes) => (*yes).into(),
        Data::DateTime(at) if at.is_duration() => {
            let seconds = (at.as_f64() * 86400.).round() as i64;
            let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
            format!("{hours}:{minutes:02}:{:02}", seconds % 60).into()
        }
        Data::DateTime(at) => {
            let (year, month, day, hour, minute, second, _) = at.to_ymd_hms_milli();
            let time = format!("{hour:02}:{minute:02}:{second:02}");
            let date = format!("{year:04}-{month:02}-{day:02}");
            match at.as_f64() {
                // Only a time of the day.
                days if days < 1. => time.into(),
                days if days.fract() == 0. => date.into(),
                _ => format!("{date} {time}").into(),
            }
        }
        other => other.to_string().into(),
    }
}

/// How a cell stands in a CSV.
fn text(cell: &Value) -> String {
    match cell {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn to_csv(rows: &[Row]) -> String {
    let mut out = String::new();
    for row in rows {
        for (at, cell) in row.iter().enumerate() {
            if at > 0 {
                out.push(',');
            }
            let text = text(cell);
            let plain = !text.contains([',', '"', '\n', '\r'])
                && !text.starts_with(' ')
                && !text.ends_with(' ');
            if plain {
                out += &text;
            } else {
                let _ = write!(out, "\"{}\"", text.replace('"', "\"\""));
            }
        }
        out += "\r\n";
    }
    out
}

/// The sign between the cells: the one that is in the first row most often.
fn separator(text: &str) -> char {
    let first = text.lines().next().unwrap_or_default();
    let count = |c: char| first.matches(c).count();
    // Of equally many the first: `max_by_key` takes the last.
    let signs = [';', '\t', ','].into_iter();
    signs.max_by_key(|sign| count(*sign)).unwrap_or(',')
}

fn from_csv(text: &str) -> Vec<Row> {
    let separator = separator(text);
    let mut rows = Vec::new();
    let mut row = Row::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut was_quoted = false;
    let mut chars = text.chars().peekable();
    let value = |cell: &mut String, quoted: bool| {
        let text = std::mem::take(cell);
        match text.is_empty() {
            true => Value::Null,
            // In quotes it was meant as a text.
            false if quoted => text.into(),
            false => number(&text).unwrap_or(text.into()),
        }
    };
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() && !was_quoted => (quoted, was_quoted) = (true, true),
            _ if quoted => cell.push(c),
            c if c == separator => {
                row.push(value(&mut cell, was_quoted));
                was_quoted = false;
            }
            '\r' if chars.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                row.push(value(&mut cell, was_quoted));
                was_quoted = false;
                rows.push(std::mem::take(&mut row));
            }
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(value(&mut cell, was_quoted));
        rows.push(row);
    }
    trimmed(rows)
}

/// A number that is written back as it stands: a phone number that starts with 0 or a long
/// account number is a text.
fn number(text: &str) -> Option<Value> {
    if let Ok(whole) = text.parse::<i64>() {
        return (whole.to_string() == text && text.len() < 16).then(|| whole.into());
    }
    let number: f64 = text
        .parse()
        .ok()
        .filter(|number: &f64| number.is_finite())?;
    (number.to_string() == text).then(|| number.into())
}

/// Rows under a first one with the names, as a list of records.
fn records(rows: Vec<Row>) -> Value {
    let mut rows = rows.into_iter();
    let first = rows.next().unwrap_or_default();
    let mut names: Vec<String> = Vec::new();
    for (at, cell) in first.iter().enumerate() {
        let name = text(cell).trim().to_string();
        let name = match name.is_empty() {
            true => format!("column {}", at + 1),
            false => name,
        };
        // Two of one name would be one.
        let same = |name: &str| names.iter().any(|other| other == name);
        let name = match same(&name) {
            true => format!("{name} {}", at + 1),
            false => name,
        };
        names.push(name);
    }
    let record = |row: Row| {
        let mut record = Map::new();
        for (at, cell) in row.into_iter().enumerate() {
            let name = names.get(at).cloned();
            let name = name.unwrap_or_else(|| format!("column {}", at + 1));
            record.insert(name, cell);
        }
        Value::Object(record)
    };
    Value::Array(rows.map(record).collect())
}

fn from_json(text: &str) -> Result<Vec<Row>, String> {
    const NONE: &str = "It has no list of records, which a table can be made of.";
    let value: Value = serde_json::from_str(text).map_err(|err| format!("It isn't JSON: {err}"))?;
    // Often the list is in an object that says something about it.
    let list = match value {
        Value::Array(list) => list,
        Value::Object(object) => {
            let lists = object.into_iter().filter_map(|(_, value)| match value {
                Value::Array(list) if !list.is_empty() => Some(list),
                _ => None,
            });
            lists.max_by_key(Vec::len).ok_or(NONE)?
        }
        _ => return Err(NONE.into()),
    };
    let mut names: Vec<String> = Vec::new();
    for value in &list {
        if let Value::Object(record) = value {
            for name in record.keys() {
                if !names.contains(name) {
                    names.push(name.clone());
                }
            }
        }
    }
    let row = |value: Value| match value {
        Value::Object(mut record) => {
            let cells = names.iter().map(|name| record.remove(name));
            cells.map(Option::unwrap_or_default).collect()
        }
        Value::Array(cells) => cells,
        other => vec![other],
    };
    let head: Row = names.iter().map(|name| name.as_str().into()).collect();
    let mut rows: Vec<Row> = list.into_iter().map(row).collect();
    if !head.is_empty() {
        rows.insert(0, head);
    }
    Ok(rows)
}

/// The text in a file: UTF-8, UTF-16 with its mark, or the old encoding it looks like.
pub fn decode(bytes: &[u8]) -> String {
    let (text, _, wrong) = encoding_rs::UTF_8.decode(bytes);
    if !wrong {
        return text.into_owned();
    }
    let high: Vec<u8> = bytes.iter().copied().filter(|byte| *byte >= 0xC0).collect();
    let share = |of: &dyn Fn(u8) -> bool| {
        high.iter().filter(|byte| of(**byte)).count() as f64 / high.len().max(1) as f64
    };
    let ascii = bytes.iter().filter(|byte| byte.is_ascii_alphabetic());
    let mostly_latin = ascii.count() > high.len() * 3;
    let encoding = if mostly_latin {
        encoding_rs::WINDOWS_1252
    } else if share(&|byte| byte == 0xC7) > 0.05 {
        // The alif, the most frequent letter of Arabic, and a rare one elsewhere.
        encoding_rs::WINDOWS_1256
    } else if share(&|byte| byte >= 0xE0) > 0.7 {
        // Small Cyrillic letters.
        encoding_rs::WINDOWS_1251
    } else {
        encoding_rs::WINDOWS_1252
    };
    encoding.decode(bytes).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(bytes: &[u8], ending: &str, target: Target) -> String {
        let mut files = convert(bytes, ending, target).unwrap();
        assert_eq!(files.len(), 1);
        files.remove(0).1.trim_start_matches('\u{feff}').to_string()
    }

    #[test]
    fn a_csv_becomes_records_and_back() {
        let csv =
            "name;age;phone;note\r\nSam;31;0599;\"says \"\"hi\"\"; often\"\r\nLina;28.5;;\r\n\r\n";
        let json = one(csv.as_bytes(), "csv", Target::Json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value[0]["age"], 31);
        assert_eq!(value[0]["phone"], "0599");
        assert_eq!(value[0]["note"], "says \"hi\"; often");
        assert_eq!(value[1]["age"], 28.5);
        assert_eq!(value[1]["phone"], Value::Null);
        assert_eq!(value.as_array().unwrap().len(), 2);
        let back = one(json.as_bytes(), "json", Target::Csv);
        let mut lines = back.lines();
        assert_eq!(lines.next().unwrap().split(',').count(), 4);
        assert!(lines.next().unwrap().contains("\"says \"\"hi\"\"; often\""));
        // Columns stay in their order.
        assert!(back.starts_with("name,age,phone,note"), "{back}");
    }

    #[test]
    fn json_with_a_list_inside_is_a_table() {
        let json = br#"{"count": 2, "items": [{"a": 1}, {"b": [1, 2], "a": true}]}"#;
        assert_eq!(
            one(json, "json", Target::Csv),
            "a,b\r\n1,\r\ntrue,\"[1,2]\"\r\n"
        );
        let rows = b"[[\"x\", 1], [\"y\", 2]]";
        assert_eq!(one(rows, "json", Target::Csv), "x,1\r\ny,2\r\n");
        assert!(convert(b"{\"a\": 1}", "json", Target::Csv).is_err());
        assert!(convert(b"", "csv", Target::Json).is_err());
        assert!(convert(b"PK no workbook", "xlsx", Target::Csv).is_err());
    }

    #[test]
    fn names_that_are_missing_or_twice_are_told_apart() {
        let json = one(b"a,,a\n1,2,3,4\n", "csv", Target::Json);
        let value: Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value[0]["a"], 1);
        assert_eq!(value[0]["column 2"], 2);
        assert_eq!(value[0]["a 3"], 3);
        assert_eq!(value[0]["column 4"], 4);
    }

    #[test]
    fn old_encodings_are_known() {
        let arabic = "صباح الخير يا سامي، كيف الحال اليوم";
        for (text, encoding) in [
            (arabic, encoding_rs::WINDOWS_1256),
            ("Доброе утро, как дела", encoding_rs::WINDOWS_1251),
            ("Crème brûlée à la carte", encoding_rs::WINDOWS_1252),
        ] {
            assert_eq!(decode(&encoding.encode(text).0), text);
            assert_eq!(decode(text.as_bytes()), text);
        }
        let utf16: Vec<u8> = "\u{feff}hé"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert_eq!(decode(&utf16), "hé");
    }
}
