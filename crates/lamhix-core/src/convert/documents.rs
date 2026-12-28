//! The text of Word and OpenDocument files, which are zipped XML.

use std::io::{Cursor, Read as _};

use quick_xml::Reader;
use quick_xml::events::Event;

/// No book has more; a file that unpacks to it is made to fill the memory.
const MOST: u64 = 200_000_000;

/// The text of a document with this `ending`: a line for each paragraph, tabs between the
/// cells of a table.
pub fn text(bytes: &[u8], ending: &str) -> Result<String, String> {
    let part = if ending == "odt" {
        "content.xml"
    } else {
        "word/document.xml"
    };
    let xml = unpack(bytes, part).map_err(|err| {
        log::warn!("could not read the document: {err}");
        "It can't be read. It may be damaged, or closed with a password.".to_string()
    })?;
    let text = read(&xml).map_err(|err| format!("It can't be read: {err}"))?;
    if text.trim().is_empty() {
        return Err("There is no text in it.".into());
    }
    Ok(text)
}

fn unpack(bytes: &[u8], part: &str) -> Result<String, Box<dyn std::error::Error>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes))?;
    let mut xml = Vec::new();
    archive.by_name(part)?.take(MOST).read_to_end(&mut xml)?;
    Ok(String::from_utf8(xml)?)
}

fn read(xml: &str) -> Result<String, quick_xml::Error> {
    let mut reader = Reader::from_str(xml);
    let mut out = String::new();
    // How deep in text that is there, and in what isn't shown: what was deleted while
    // changes are tracked, and the older form of a drawing beside its newer one.
    let (mut inside, mut hidden, mut in_cell) = (0, 0, 0);
    let mut lists = 0;
    loop {
        let event = reader.read_event()?;
        match &event {
            Event::Eof => break,
            Event::Start(tag) | Event::Empty(tag) => {
                let opens = matches!(event, Event::Start(_)) as i32;
                match tag.name().as_ref() {
                    "w:t" | "text:span" | "text:a" => inside += opens,
                    "text:p" | "text:h" => {
                        inside += opens;
                        if opens == 0 && hidden == 0 && in_cell == 0 {
                            out.push('\n');
                        }
                    }
                    "w:del" | "mc:Fallback" | "text:tracked-changes" | "office:annotation" => {
                        hidden += opens;
                    }
                    "w:tab" | "text:tab" if hidden == 0 && inside + 1 > 0 => {
                        // In the settings of a paragraph it is a stop, not a tab.
                        if tag.try_get_attribute("w:pos")?.is_none() {
                            out.push('\t');
                        }
                    }
                    "w:br" | "w:cr" | "text:line-break" if hidden == 0 => out.push('\n'),
                    "text:s" if hidden == 0 => {
                        let count = tag.try_get_attribute("text:c")?;
                        let count = count.and_then(|count| count.value.parse::<usize>().ok());
                        out.extend(std::iter::repeat_n(' ', count.unwrap_or(1).min(100)));
                    }
                    "w:numPr" if hidden == 0 && in_cell == 0 => out += "- ",
                    "text:list-item" => {
                        lists += opens;
                        out += "- ";
                    }
                    "w:tc" | "table:table-cell" => in_cell += opens,
                    _ => {}
                }
            }
            Event::End(tag) => match tag.name().as_ref() {
                "w:t" | "text:span" | "text:a" => inside -= 1,
                "w:p" if hidden == 0 => out.push(if in_cell > 0 { ' ' } else { '\n' }),
                "text:p" | "text:h" => {
                    inside -= 1;
                    if hidden == 0 {
                        out.push(if in_cell > 0 { ' ' } else { '\n' });
                    }
                }
                "w:del" | "mc:Fallback" | "text:tracked-changes" | "office:annotation" => {
                    hidden -= 1;
                }
                "text:list-item" => lists -= 1,
                "w:tc" | "table:table-cell" => {
                    in_cell -= 1;
                    while out.ends_with(' ') {
                        out.pop();
                    }
                    out.push('\t');
                }
                "w:tr" | "table:table-row" => {
                    while out.ends_with(['\t', ' ']) {
                        out.pop();
                    }
                    out.push('\n');
                }
                _ => {}
            },
            Event::Text(text) if inside > 0 && hidden == 0 => {
                out += text;
            }
            Event::GeneralRef(name) if inside > 0 && hidden == 0 => {
                let letter = match name.resolve_char_ref()? {
                    Some(letter) => Some(letter),
                    None => match name.as_ref() {
                        "amp" => Some('&'),
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        _ => None,
                    },
                };
                out.extend(letter);
            }
            _ => {}
        }
    }
    let _ = lists;
    Ok(tidy(&out))
}

/// Without spaces at the ends of lines and more than one empty line together.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut empty = 0;
    for line in text.lines().map(str::trim_end) {
        empty = if line.is_empty() { empty + 1 } else { 0 };
        if empty < 2 {
            out += line;
            out.push('\n');
        }
    }
    let text = out.trim_matches('\n');
    format!("{text}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    fn packed(part: &str, xml: &str) -> Vec<u8> {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        zip.start_file(part, options).unwrap();
        zip.write_all(xml.as_bytes()).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn the_text_of_a_word_document() {
        let xml = r#"<?xml version="1.0"?><w:document xmlns:w="w"><w:body>
<w:p><w:pPr><w:tabs><w:tab w:val="left" w:pos="720"/></w:tabs></w:pPr><w:r><w:t>Tom &amp; Sam</w:t></w:r><w:r><w:tab/><w:t xml:space="preserve"> again</w:t></w:r></w:p>
<w:p><w:pPr><w:numPr/></w:pPr><w:r><w:t>one</w:t><w:br/><w:t>two &#x661;</w:t></w:r></w:p>
<w:p><w:del><w:r><w:delText>gone</w:delText><w:t>gone too</w:t></w:r></w:del><w:r><w:t>صباح الخير</w:t></w:r></w:p>
<w:tbl><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
</w:body></w:document>"#;
        assert_eq!(
            text(&packed("word/document.xml", xml), "docx").unwrap(),
            "Tom & Sam\t again\n- one\ntwo ١\nصباح الخير\na\tb\n"
        );
    }

    #[test]
    fn the_text_of_an_opendocument() {
        let xml = r#"<office:document-content><text:tracked-changes><text:p>gone</text:p></text:tracked-changes><text:h>Title</text:h><text:p>a<text:s text:c="2"/><text:span>b</text:span> c</text:p><text:p/><text:p/><text:p/><text:list><text:list-item><text:p>one</text:p></text:list-item></text:list></office:document-content>"#;
        assert_eq!(
            text(&packed("content.xml", xml), "odt").unwrap(),
            "Title\na  b c\n\n- one\n"
        );
        assert!(text(b"no document", "docx").is_err());
        assert!(text(&packed("content.xml", "<a/>"), "odt").is_err());
        assert!(text(&packed("other.xml", "<a/>"), "docx").is_err());
    }
}
