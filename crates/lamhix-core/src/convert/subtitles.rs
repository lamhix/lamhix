//! Subtitles of films: SRT, WebVTT and the words alone.

use super::Target;

/// Milliseconds, and what is said.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    from: u64,
    to: u64,
    text: String,
}

/// Turn a file's bytes into `target`.
pub fn convert(bytes: &[u8], target: Target) -> Result<String, String> {
    let lines = read(&super::tables::decode(bytes));
    if lines.is_empty() {
        return Err("There are no subtitles in it.".into());
    }
    let mut out = String::new();
    match target {
        Target::Txt => {
            for line in &lines {
                out += &without_tags(&line.text);
                out.push('\n');
            }
        }
        Target::Vtt => {
            out += "WEBVTT\n\n";
            for line in &lines {
                let (from, to) = (time(line.from, '.'), time(line.to, '.'));
                out += &format!("{from} --> {to}\n{}\n\n", line.text);
            }
        }
        _ => {
            for (at, line) in lines.iter().enumerate() {
                let (from, to) = (time(line.from, ','), time(line.to, ','));
                out += &format!("{}\n{from} --> {to}\n{}\n\n", at + 1, line.text);
            }
        }
    }
    Ok(out)
}

fn read(text: &str) -> Vec<Line> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    // Each has its times on a line of their own, and ends with an empty one. What is above
    // the times is a number or a name.
    for block in text.split("\n\n") {
        let mut rows = block.trim_matches('\n').lines();
        let Some(times) = rows.by_ref().find_map(times) else {
            continue;
        };
        let text = rows.collect::<Vec<_>>().join("\n");
        if !text.trim().is_empty() {
            let (from, to) = times;
            lines.push(Line { from, to, text });
        }
    }
    lines
}

/// "00:01:02,500 --> 00:01:04,000", with what WebVTT says about the place after it.
fn times(row: &str) -> Option<(u64, u64)> {
    let (from, to) = row.split_once("-->")?;
    Some((
        milliseconds(from.trim())?,
        milliseconds(to.split_whitespace().next()?)?,
    ))
}

fn milliseconds(time: &str) -> Option<u64> {
    let (whole, part) = time.split_once([',', '.']).unwrap_or((time, "0"));
    let mut seconds = 0;
    // WebVTT may leave out the hours.
    for number in whole.split(':') {
        seconds = seconds * 60 + number.trim().parse::<u64>().ok()?;
    }
    let part: String = format!("{part}000").chars().take(3).collect();
    Some(seconds * 1000 + part.parse::<u64>().ok()?)
}

fn time(at: u64, point: char) -> String {
    let (seconds, part) = (at / 1000, at % 1000);
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    format!(
        "{hours:02}:{minutes:02}:{:02}{point}{part:03}",
        seconds % 60
    )
}

/// Without `<i>` and `{\an8}`, on one line.
fn without_tags(text: &str) -> String {
    let mut out = String::new();
    let mut inside = None;
    for c in text.chars() {
        match (inside, c) {
            (None, '<') => inside = Some('>'),
            (None, '{') => inside = Some('}'),
            (None, '\n') => out.push(' '),
            (None, c) => out.push(c),
            (Some(end), c) if c == end => inside = None,
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRT: &str = "\u{feff}1\r\n00:00:01,500 --> 00:00:03,000\r\n<i>Good morning</i>\r\nto you\r\n\r\n\
                       2\r\n01:02:03,004 --> 01:02:05,000\r\nصباح الخير\r\n";

    #[test]
    fn subtitles_become_each_other() {
        let vtt = convert(SRT.as_bytes(), Target::Vtt).unwrap();
        assert!(vtt.starts_with("WEBVTT\n\n00:00:01.500 --> 00:00:03.000\n<i>Good"));
        assert!(vtt.contains("01:02:03.004 --> 01:02:05.000\nصباح الخير"));
        let back = convert(vtt.as_bytes(), Target::Srt).unwrap();
        let plain = SRT.trim_start_matches('\u{feff}').replace('\r', "");
        assert_eq!(back.trim(), plain.trim());
        assert_eq!(
            convert(SRT.as_bytes(), Target::Txt).unwrap(),
            "Good morning to you\nصباح الخير\n"
        );
    }

    #[test]
    fn web_subtitles_are_read_with_all_they_may_have() {
        let vtt = "WEBVTT - a film\n\nNOTE made by hand\n\nfirst\n01:02.5 --> 01:04.000 align:start\n{\\an8}Hello\n";
        assert_eq!(
            convert(vtt.as_bytes(), Target::Srt).unwrap(),
            "1\n00:01:02,500 --> 00:01:04,000\n{\\an8}Hello\n\n"
        );
        assert_eq!(convert(vtt.as_bytes(), Target::Txt).unwrap(), "Hello\n");
        assert!(convert(b"only a text", Target::Srt).is_err());
    }
}
