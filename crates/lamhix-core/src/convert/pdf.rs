//! PDF files: their text, several made into one, one for each page, and pictures as pages.

use std::collections::BTreeMap;

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};

const LOCKED: &str = "It is closed with a password.";

fn load(bytes: &[u8]) -> Result<Document, String> {
    let document = Document::load_mem(bytes).map_err(|err| {
        log::warn!("could not read the PDF: {err}");
        match err {
            lopdf::Error::InvalidPassword => LOCKED.to_string(),
            _ => "It can't be read. It may be damaged.".to_string(),
        }
    })?;
    match document.is_encrypted() {
        true => Err(LOCKED.into()),
        false => Ok(document),
    }
}

/// The text of all pages, with an empty line between them.
pub fn text(bytes: &[u8]) -> Result<String, String> {
    load(bytes)?;
    let pages = pdf_extract::extract_text_from_mem_by_pages(bytes).map_err(|err| {
        log::warn!("could not read the text: {err}");
        "Its text can't be read.".to_string()
    })?;
    let mut out = String::new();
    for page in pages {
        let mut empty = 0;
        for line in page.trim().lines().map(str::trim_end) {
            empty = if line.is_empty() { empty + 1 } else { 0 };
            if empty < 2 {
                out += line;
                out.push('\n');
            }
        }
        out.push('\n');
    }
    let text = out.trim();
    if text.is_empty() {
        return Err("There is no text in it: its pages are pictures.".into());
    }
    Ok(format!("{text}\n"))
}

/// A document that is put together from pages of others.
struct Book {
    document: Document,
    pages: ObjectId,
    list: Vec<Object>,
}

/// What of a source is in the new document already, under which number.
type Taken = BTreeMap<ObjectId, ObjectId>;

impl Book {
    fn new() -> Self {
        let mut document = Document::with_version("1.7");
        let pages = document.new_object_id();
        Self {
            document,
            pages,
            list: Vec::new(),
        }
    }

    /// Add these pages of `source`. Links between them stay; one to a page that isn't there
    /// goes nowhere.
    fn add(&mut self, source: &Document, pages: &[ObjectId]) -> Result<(), String> {
        let mut taken = Taken::new();
        for page in pages {
            taken.insert(*page, self.document.new_object_id());
        }
        for page in pages {
            let mut found = source.get_dictionary(*page).map_err(broken)?.clone();
            // These may stand once above all pages.
            for key in [&b"Resources"[..], b"MediaBox", b"CropBox", b"Rotate"] {
                if !found.has(key)
                    && let Some(value) = inherited(source, &found, key)
                {
                    found.set(key, value);
                }
            }
            for key in [&b"Parent"[..], b"StructParents", b"B"] {
                found.remove(key);
            }
            let mut copy = self.copied_dictionary(source, &found, &mut taken);
            copy.set("Parent", self.pages);
            let id = taken[page];
            self.document.objects.insert(id, Object::Dictionary(copy));
            self.list.push(id.into());
        }
        Ok(())
    }

    fn copied(&mut self, source: &Document, object: &Object, taken: &mut Taken) -> Object {
        match object {
            Object::Reference(id) => {
                if let Some(id) = taken.get(id) {
                    return (*id).into();
                }
                let Ok(object) = source.get_object(*id) else {
                    return Object::Null;
                };
                let is_page = object
                    .as_dict()
                    .is_ok_and(|it| it.has_type(b"Page") || it.has_type(b"Pages"));
                if is_page {
                    return Object::Null;
                }
                let new = self.document.new_object_id();
                // Before it is copied: it may lead back to itself.
                taken.insert(*id, new);
                let object = self.copied(source, object, taken);
                self.document.objects.insert(new, object);
                new.into()
            }
            Object::Array(list) => {
                let list = list.iter();
                Object::Array(list.map(|it| self.copied(source, it, taken)).collect())
            }
            Object::Dictionary(dictionary) => {
                Object::Dictionary(self.copied_dictionary(source, dictionary, taken))
            }
            Object::Stream(stream) => {
                let mut copy = stream.clone();
                copy.dict = self.copied_dictionary(source, &stream.dict, taken);
                Object::Stream(copy)
            }
            other => other.clone(),
        }
    }

    fn copied_dictionary(
        &mut self,
        source: &Document,
        dictionary: &Dictionary,
        taken: &mut Taken,
    ) -> Dictionary {
        let mut copy = Dictionary::new();
        for (key, value) in dictionary {
            copy.set(key.clone(), self.copied(source, value, taken));
        }
        copy
    }

    fn finish(mut self) -> Result<Vec<u8>, String> {
        let count = self.list.len() as i64;
        let pages = dictionary! { "Type" => "Pages", "Kids" => self.list, "Count" => count };
        self.document.objects.insert(self.pages, pages.into());
        let root = self
            .document
            .add_object(dictionary! { "Type" => "Catalog", "Pages" => self.pages });
        self.document.trailer.set("Root", root);
        self.document.compress();
        let mut out = Vec::new();
        self.document.save_to(&mut out).map_err(broken)?;
        Ok(out)
    }
}

fn broken(err: impl std::fmt::Display) -> String {
    log::warn!("could not make the PDF: {err}");
    "It can't be read. It may be damaged.".into()
}

/// What a page has from one of the lists it is in.
fn inherited(source: &Document, page: &Dictionary, key: &[u8]) -> Option<Object> {
    let mut above = page.get(b"Parent").ok()?.as_reference().ok()?;
    // A damaged file may lead in a circle.
    for _ in 0..50 {
        let list = source.get_dictionary(above).ok()?;
        if let Ok(value) = list.get(key) {
            return Some(value.clone());
        }
        above = list.get(b"Parent").ok()?.as_reference().ok()?;
    }
    None
}

/// Several documents as one, in this order.
pub fn merge(files: &[Vec<u8>]) -> Result<Vec<u8>, (usize, String)> {
    let mut book = Book::new();
    for (at, bytes) in files.iter().enumerate() {
        let add = |book: &mut Book| {
            let source = load(bytes)?;
            let pages: Vec<ObjectId> = source.get_pages().into_values().collect();
            book.add(&source, &pages)
        };
        add(&mut book).map_err(|problem| (at, problem))?;
    }
    book.finish().map_err(|problem| (0, problem))
}

/// A document for each page.
pub fn split(bytes: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let source = load(bytes)?;
    let one = |page: ObjectId| {
        let mut book = Book::new();
        book.add(&source, &[page])?;
        book.finish()
    };
    source.get_pages().into_values().map(one).collect()
}

/// A picture for a page.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

pub enum Pixels {
    /// A whole JPEG file of this many colours, 1 or 3, taken as it is.
    Jpeg(Vec<u8>, u8),
    /// Three bytes for each point.
    Rgb(Vec<u8>),
}

/// Pictures as pages as wide as a sheet of paper, or as high where they lie on their side.
pub fn pictures(
    pictures: impl Iterator<Item = Result<Picture, String>>,
) -> Result<Vec<u8>, String> {
    let mut book = Book::new();
    for picture in pictures {
        let Picture {
            width,
            height,
            pixels,
        } = picture?;
        let (w, h) = (f64::from(width.max(1)), f64::from(height.max(1)));
        // A4, in seventy-seconds of an inch.
        let page_width = if w > h { 842. } else { 595. };
        let (page_width, page_height) = (page_width as f32, (page_width * h / w) as f32);
        let mut about = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => i64::from(width),
            "Height" => i64::from(height),
            "BitsPerComponent" => 8,
        };
        let colours = |count| match count {
            1 => "DeviceGray",
            _ => "DeviceRGB",
        };
        let stream = match pixels {
            Pixels::Jpeg(bytes, count) => {
                about.set("ColorSpace", colours(count));
                about.set("Filter", "DCTDecode");
                Stream::new(about, bytes).with_compression(false)
            }
            Pixels::Rgb(bytes) => {
                about.set("ColorSpace", colours(3));
                Stream::new(about, bytes)
            }
        };
        let document = &mut book.document;
        let image = document.add_object(stream);
        let draw = format!("q {page_width} 0 0 {page_height} 0 0 cm /P Do Q");
        let content = document.add_object(Stream::new(dictionary! {}, draw.into_bytes()));
        let page = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => book.pages,
            "MediaBox" => vec![0.into(), 0.into(), page_width.into(), page_height.into()],
            "Contents" => content,
            "Resources" => dictionary! { "XObject" => dictionary! { "P" => image } },
        });
        book.list.push(page.into());
    }
    book.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page for each text, with the size and the font above all of them.
    fn written(texts: &[&str]) -> Vec<u8> {
        let mut document = Document::with_version("1.5");
        let pages = document.new_object_id();
        let font =
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" };
        let font = document.add_object(font);
        let list = texts.iter().map(|text| {
            let draw = format!("BT /F1 24 Tf 72 700 Td ({text}) Tj ET");
            let content = document.add_object(Stream::new(dictionary! {}, draw.into_bytes()));
            let page = dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => content };
            document.add_object(page).into()
        });
        let list: Vec<Object> = list.collect();
        let above = dictionary! {
            "Type" => "Pages",
            "Count" => list.len() as i64,
            "Kids" => list,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        };
        document.objects.insert(pages, above.into());
        let root = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", root);
        let mut out = Vec::new();
        document.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn documents_are_joined_and_taken_apart() {
        let (one, two) = (written(&["First", "Second"]), written(&["Third"]));
        assert_eq!(text(&one).unwrap(), "First\n\nSecond\n");
        let all = merge(&[one, two.clone()]).unwrap();
        assert_eq!(text(&all).unwrap(), "First\n\nSecond\n\nThird\n");
        let pages = split(&all).unwrap();
        assert_eq!(pages.len(), 3);
        assert_eq!(text(&pages[1]).unwrap(), "Second\n");
        // Nothing of the other pages goes along.
        let page = Document::load_mem(&pages[1]).unwrap();
        assert!(page.objects.len() <= 6, "{}", page.objects.len());
        let (at, problem) = merge(&[two, b"no document".to_vec()]).unwrap_err();
        assert_eq!(at, 1);
        assert!(problem.contains("damaged"));
    }

    #[test]
    fn pictures_become_pages() {
        let picture = |width, height| Picture {
            width,
            height,
            pixels: Pixels::Rgb(vec![200; (width * height * 3) as usize]),
        };
        let made = pictures([Ok(picture(100, 50)), Ok(picture(10, 40))].into_iter()).unwrap();
        let document = Document::load_mem(&made).unwrap();
        assert_eq!(document.get_pages().len(), 2);
        let first = document.get_pages()[&1];
        let size = document
            .get_dictionary(first)
            .unwrap()
            .get(b"MediaBox")
            .unwrap();
        assert_eq!(size.as_array().unwrap()[3].as_float().unwrap(), 421.);
        assert!(text(&made).unwrap_err().contains("pictures"));
        assert!(pictures([Err("no".into())].into_iter()).is_err());
    }
}
