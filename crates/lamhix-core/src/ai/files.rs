//! Files that go with a question: pictures, PDFs and text.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Provider, Turn};

/// What a file is to the AI, once it was read.
#[derive(Debug, Clone, PartialEq)]
pub enum Content {
    /// Its type ("image/png") and its bytes in base64.
    Picture(&'static str, String),
    Pdf(String),
    Text(String),
}

/// The files of a conversation by their paths. One that is gone is left out.
pub type Files = HashMap<PathBuf, Content>;

pub const PICTURES: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];

/// Larger ones are turned down before anything is sent.
pub const MOST_BYTES: u64 = 20 * 1024 * 1024;
/// A longer text is cut here.
pub const MOST_TEXT: usize = 400_000;

pub fn base64(bytes: &[u8]) -> String {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn from_base64(text: &str) -> Option<Vec<u8>> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(text).ok()
}

fn ending(path: &Path) -> String {
    let ending = path.extension().unwrap_or_default();
    ending.to_string_lossy().to_lowercase()
}

pub fn is_picture(path: &Path) -> bool {
    PICTURES.contains(&ending(path).as_str())
}

pub fn is_pdf(path: &Path) -> bool {
    ending(path) == "pdf"
}

pub fn name(path: &Path) -> String {
    let name = path.file_name().unwrap_or(path.as_os_str());
    name.to_string_lossy().into_owned()
}

/// What is asked when a file is sent without a word.
pub const WORDLESS: &str = "What is this? Say what matters in it, briefly.";

/// The text of a file, unless it is something else.
pub fn text(bytes: &[u8]) -> Option<String> {
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    if bytes.contains(&0) {
        return None;
    }
    let mut text = std::str::from_utf8(bytes).ok()?.to_string();
    if text.len() > MOST_TEXT {
        let end = (0..=MOST_TEXT).rev().find(|at| text.is_char_boundary(*at));
        text.truncate(end.unwrap_or(0));
        text.push_str("\n[The rest of the file is left out.]");
    }
    Some(text)
}

/// What was said in a turn, with the text files in it. A file that is gone is named.
pub fn said(turn: &Turn, files: &Files) -> String {
    let mut said = String::new();
    for path in &turn.files {
        let name = name(path);
        match files.get(path) {
            Some(Content::Text(text)) => {
                said.push_str(&format!("<file name=\"{name}\">\n{text}\n</file>\n\n"));
            }
            Some(_) => {}
            None => said.push_str(&format!("[The file {name} is not there any more.]\n\n")),
        }
    }
    said + &turn.text
}

/// What goes beside the text of a turn, in the shape that `provider` takes.
fn parts(provider: Provider, turn: &Turn, files: &Files) -> Vec<Value> {
    let parts = turn.files.iter().filter_map(|path| {
        Some(match (provider, files.get(path)?) {
            (_, Content::Text(_)) => return None,
            (Provider::ChatGpt | Provider::OpenAi, Content::Picture(kind, data)) => {
                let url = format!("data:{kind};base64,{data}");
                json!({ "type": "input_image", "image_url": url })
            }
            (Provider::ChatGpt | Provider::OpenAi, Content::Pdf(data)) => json!({
                "type": "input_file",
                "filename": name(path),
                "file_data": format!("data:application/pdf;base64,{data}"),
            }),
            (Provider::Claude | Provider::ClaudeCode, Content::Picture(kind, data)) => {
                let source = json!({ "type": "base64", "media_type": kind, "data": data });
                json!({ "type": "image", "source": source })
            }
            (Provider::Claude | Provider::ClaudeCode, Content::Pdf(data)) => {
                let kind = "application/pdf";
                let source = json!({ "type": "base64", "media_type": kind, "data": data });
                json!({ "type": "document", "source": source })
            }
            (Provider::Gemini, Content::Picture(kind, data)) => {
                json!({ "inlineData": { "mimeType": kind, "data": data } })
            }
            (Provider::Gemini, Content::Pdf(data)) => {
                json!({ "inlineData": { "mimeType": "application/pdf", "data": data } })
            }
            (Provider::Ollama, Content::Picture(_, data)) => data.as_str().into(),
            // Turned down before it gets here: see `problem`.
            (Provider::Ollama, Content::Pdf(_)) => return None,
        })
    });
    parts.collect()
}

/// The content of a turn: a plain text where no file goes with it.
pub(super) fn content(provider: Provider, turn: &Turn, files: &Files) -> Value {
    let text = said(turn, files);
    let mut parts = parts(provider, turn, files);
    if parts.is_empty() && provider != Provider::Gemini {
        return text.into();
    }
    parts.push(match provider {
        Provider::ChatGpt | Provider::OpenAi => json!({ "type": "input_text", "text": text }),
        Provider::Gemini => json!({ "text": text }),
        _ => json!({ "type": "text", "text": text }),
    });
    parts.into()
}

/// A turn for Ollama, which takes pictures beside the text.
pub(super) fn ollama_message(role: &str, turn: &Turn, files: &Files) -> Value {
    let mut message = json!({ "role": role, "content": said(turn, files) });
    let pictures = parts(Provider::Ollama, turn, files);
    if !pictures.is_empty() {
        message["images"] = pictures.into();
    }
    message
}

/// The pictures and PDFs of all turns with `text`, as one message to Claude Code. `None`
/// when there are none: a plain text does then.
pub(super) fn claude_code_message(turns: &[Turn], files: &Files, text: &str) -> Option<String> {
    let of = |turn: &Turn| parts(Provider::ClaudeCode, turn, files);
    let mut content: Vec<Value> = turns.iter().flat_map(of).collect();
    if content.is_empty() {
        return None;
    }
    content.push(json!({ "type": "text", "text": text }));
    let message = json!({ "role": "user", "content": content });
    Some(format!(
        "{}\n",
        json!({ "type": "user", "message": message })
    ))
}

/// Why `provider` can't be asked about these, in words for the user.
pub fn problem(provider: Provider, files: &Files) -> Option<&'static str> {
    let pdf = files
        .values()
        .any(|content| matches!(content, Content::Pdf(_)));
    (pdf && provider == Provider::Ollama)
        .then_some("Models in Ollama can't read a PDF. Ask another AI about it.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_other_files() {
        assert_eq!(text("\u{feff}سلام".as_bytes()), Some("سلام".into()));
        assert_eq!(text(b"PK\x03\x04\x00"), None);
        assert_eq!(text(&[0xff, 0xfe]), None);
        let long = "é".repeat(MOST_TEXT);
        let cut = text(long.as_bytes()).unwrap();
        assert!(cut.len() < MOST_TEXT + 50 && cut.ends_with("left out.]"));
    }

    #[test]
    fn every_provider_gets_its_own_shape() {
        let paths = ["a.png", "b.pdf", "c.txt", "gone.txt"].map(PathBuf::from);
        let files = Files::from([
            (
                paths[0].clone(),
                Content::Picture("image/png", "AAA".into()),
            ),
            (paths[1].clone(), Content::Pdf("BBB".into())),
            (paths[2].clone(), Content::Text("hello".into())),
        ]);
        let turn = Turn {
            files: paths.to_vec(),
            ..Turn::mine("What is it?")
        };
        let text = said(&turn, &files);
        assert!(
            text.contains("<file name=\"c.txt\">\nhello\n</file>")
                && text.contains("gone.txt is not there")
                && text.ends_with("What is it?"),
            "{text}"
        );
        let openai = content(Provider::OpenAi, &turn, &files);
        assert_eq!(openai[0]["image_url"], "data:image/png;base64,AAA");
        assert_eq!(openai[1]["file_data"], "data:application/pdf;base64,BBB");
        assert_eq!(openai[2]["text"], text.as_str());
        let claude = content(Provider::Claude, &turn, &files);
        assert_eq!(claude[0]["source"]["media_type"], "image/png");
        assert_eq!(claude[1]["type"], "document");
        let gemini = content(Provider::Gemini, &turn, &files);
        assert_eq!(gemini[1]["inlineData"]["mimeType"], "application/pdf");
        let ollama = ollama_message("user", &turn, &files);
        assert_eq!(ollama["images"], json!(["AAA"]));
        let code = claude_code_message(&[turn], &files, "Q").unwrap();
        assert!(code.ends_with("}\n") && code.contains("\"type\":\"user\""));
        assert!(problem(Provider::Ollama, &files).is_some());
        assert!(problem(Provider::Gemini, &files).is_none());
        // Without files it stays a plain text.
        let plain = content(Provider::Claude, &Turn::mine("Hi"), &files);
        assert_eq!(plain, "Hi");
        assert_eq!(claude_code_message(&[Turn::mine("Hi")], &files, "Hi"), None);
    }
}
