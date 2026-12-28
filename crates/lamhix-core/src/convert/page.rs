//! Word documents as a web page that prints like them: a browser makes the PDF of it. All
//! that belongs to it is in the page itself, and nothing in it is ever fetched.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Read as _};

use base64::Engine as _;

use super::markup::{Node, parse};

type Archive<'a> = zip::ZipArchive<Cursor<&'a [u8]>>;

/// No part of a document is larger; a file that unpacks to more is made to fill the memory.
const MOST: u64 = 100_000_000;
/// Styles built on others, and tables in tables: more than this is a mistake in the file.
const DEEP: usize = 20;

/// Of all pages, before what the document says.
pub(super) const BASE: &str = "*{box-sizing:border-box}body{margin:0}\
p{margin:0;white-space:pre-wrap;tab-size:36pt;overflow-wrap:break-word}\
table{border-collapse:collapse;table-layout:fixed;margin:0}td{vertical-align:top;padding:0 5.4pt}\
img{max-width:100%}a{color:inherit;text-decoration:none}.n{display:inline-block;text-indent:0;white-space:pre}\
.b{display:block;break-before:page}.f{float:inline-end;text-indent:0}\
hr{width:33%;margin:12pt auto 4pt 0;border:0;border-top:.5pt solid #000}";

/// Goes on to the next sheet.
const SHEET: &str = "<span class=\"b\"></span>";
/// Where a note has its number, which is known later.
const NOTE: &str = "<sup>\u{2020}</sup>";

/// Nothing outside of the page may be fetched, and no script run.
pub(super) const HEAD: &str = "<!doctype html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; img-src data:; style-src 'unsafe-inline'\">";

/// The page for a document with this `ending`.
pub fn page(bytes: &[u8], ending: &str) -> Result<String, String> {
    let unreadable = "It can't be read. It may be damaged, or closed with a password.";
    let archive = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|err| {
        log::warn!("could not open the document: {err}");
        unreadable.to_string()
    })?;
    let page = match ending {
        "odt" => super::opendocument::page(&Parts::new(archive)),
        _ => Document::open(Parts::new(archive)).and_then(|mut document| document.page()),
    };
    page.ok_or_else(|| unreadable.to_string())
}

/// The files in a document.
pub(super) struct Parts<'a>(RefCell<Archive<'a>>);

impl<'a> Parts<'a> {
    fn new(archive: Archive<'a>) -> Self {
        Self(RefCell::new(archive))
    }

    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let mut archive = self.0.borrow_mut();
        let file = archive.by_name(name.trim_start_matches('/')).ok()?;
        let mut bytes = Vec::new();
        file.take(MOST).read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    pub(super) fn xml(&self, name: &str) -> Option<Node> {
        let text = String::from_utf8(self.read(name)?).ok()?;
        parse(&text)
            .map_err(|err| log::warn!("could not read {name}: {err}"))
            .ok()
    }

    /// A picture as an address that has all of it, if browsers show its kind.
    pub(super) fn picture(&self, name: &str) -> Option<String> {
        let ending = name.rsplit('.').next().unwrap_or_default().to_lowercase();
        let kind = match ending.as_str() {
            "png" | "gif" | "bmp" | "webp" => ending.as_str(),
            "jpg" | "jpeg" | "jfif" => "jpeg",
            "svg" => "svg+xml",
            _ => {
                log::info!("a picture is left out: {ending}");
                return None;
            }
        };
        let bytes = base64::engine::general_purpose::STANDARD.encode(self.read(name)?);
        Some(format!("data:image/{kind};base64,{bytes}"))
    }
}

pub(super) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => out += "&amp;",
            '<' => out += "&lt;",
            '>' => out += "&gt;",
            '"' => out += "&quot;",
            letter => out.push(letter),
        }
    }
    out
}

/// Text between quotes in a style sheet.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for letter in text.chars() {
        match letter {
            '"' | '\\' | '<' | '>' | '&' | '\n' => {
                let _ = write!(out, "\\{:x} ", letter as u32);
            }
            letter if letter.is_control() => {}
            letter => out.push(letter),
        }
    }
    out + "\""
}

/// Twentieths of a point, as most lengths in Word are.
fn twips(node: &Node, name: &str) -> Option<f32> {
    let text = node.attr(name)?;
    match text.strip_suffix("pt") {
        Some(points) => points.parse().ok(),
        None => text.parse::<f32>().ok().map(|twips| twips / 20.),
    }
}

/// Whether something that is only there or not is on.
fn on(node: &Node) -> bool {
    !matches!(node.attr("w:val"), Some("0" | "false" | "off" | "none"))
}

fn colour(text: Option<&str>) -> Option<String> {
    let text = text?;
    let is_one = text.len() == 6 && text.bytes().all(|byte| byte.is_ascii_hexdigit());
    is_one.then(|| format!("#{text}"))
}

fn marker(name: &str) -> Option<&'static str> {
    Some(match name {
        "yellow" => "#ff0",
        "green" => "#0f0",
        "cyan" => "#0ff",
        "magenta" => "#f0f",
        "blue" => "#00f",
        "red" => "#f00",
        "darkBlue" => "#000080",
        "darkCyan" => "#008080",
        "darkGreen" => "#008000",
        "darkMagenta" => "#800080",
        "darkRed" => "#800000",
        "darkYellow" => "#808000",
        "darkGray" => "#808080",
        "lightGray" => "#c0c0c0",
        "black" => "#000",
        _ => return None,
    })
}

/// The shade behind something.
fn shade(node: &Node) -> Option<String> {
    colour(node.kid("w:shd")?.attr("w:fill"))
}

fn border(node: &Node) -> String {
    let kind = match node.attr("w:val").unwrap_or("nil") {
        "nil" | "none" => return "none".into(),
        "double" | "triple" => "double",
        "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => "dashed",
        "dotted" => "dotted",
        _ => "solid",
    };
    let eighths = node.attr("w:sz").and_then(|size| size.parse::<f32>().ok());
    let mut points = (eighths.unwrap_or(4.) / 8.).clamp(0.25, 12.);
    if kind == "double" {
        points *= 3.;
    }
    let colour = colour(node.attr("w:color")).unwrap_or("#000".into());
    format!("{points}pt {kind} {colour}")
}

/// Letters that Word sets with the font and size for scripts like Arabic.
fn is_complex(text: &str) -> bool {
    let is =
        |letter: char| matches!(letter as u32, 0x600..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfeff);
    text.chars().any(is)
}

#[derive(Default, Clone)]
struct Fonts {
    /// Of headings and of the rest: for Latin letters, and for Arabic ones.
    major: (Option<String>, Option<String>),
    minor: (Option<String>, Option<String>),
}

impl Fonts {
    fn read(theme: &Node) -> Self {
        let of = |name: &str| {
            let Some(fonts) = theme.find(name) else {
                return (None, None);
            };
            let face = |node: &Node| {
                let face = node.attr("typeface").filter(|face| !face.is_empty());
                face.map(str::to_string)
            };
            let arabic = || {
                let mut all = fonts.all("a:font");
                all.find(|font| font.attr("script") == Some("Arab"))
                    .and_then(face)
            };
            (
                fonts.kid("a:latin").and_then(face),
                fonts.kid("a:cs").and_then(face).or_else(arabic),
            )
        };
        Self {
            major: of("a:majorFont"),
            minor: of("a:minorFont"),
        }
    }

    fn named(&self, name: &str) -> Option<String> {
        let (latin, complex) = match name.starts_with("major") {
            true => &self.major,
            false => &self.minor,
        };
        match name.ends_with("Bidi") {
            true => complex.clone(),
            false => latin.clone(),
        }
    }
}

/// How letters look.
#[derive(Default, Clone)]
struct Letters {
    /// For Latin letters, and for Arabic ones.
    bold: [Option<bool>; 2],
    italic: [Option<bool>; 2],
    size: [Option<f32>; 2],
    font: [Option<String>; 2],
    underline: Option<&'static str>,
    strike: Option<bool>,
    colour: Option<String>,
    back: Option<String>,
    raised: Option<&'static str>,
    capitals: Option<&'static str>,
    right_to_left: Option<bool>,
    hidden: Option<bool>,
}

impl Letters {
    fn read(&mut self, node: &Node, fonts: &Fonts) {
        for kid in node.nodes() {
            let value = kid.attr("w:val");
            let half = || Some(value?.parse::<f32>().ok()? / 2.);
            match kid.name.as_str() {
                "w:b" => self.bold[0] = Some(on(kid)),
                "w:bCs" => self.bold[1] = Some(on(kid)),
                "w:i" => self.italic[0] = Some(on(kid)),
                "w:iCs" => self.italic[1] = Some(on(kid)),
                "w:sz" => self.size[0] = half().or(self.size[0]),
                "w:szCs" => self.size[1] = half().or(self.size[1]),
                "w:rFonts" => {
                    for (at, name, theme) in
                        [(0, "w:ascii", "w:asciiTheme"), (1, "w:cs", "w:cstheme")]
                    {
                        let themed = kid.attr(theme).and_then(|name| fonts.named(name));
                        let font = themed.or_else(|| kid.attr(name).map(str::to_string));
                        if font.is_some() {
                            self.font[at] = font;
                        }
                    }
                }
                "w:u" => {
                    self.underline = Some(match value.unwrap_or("single") {
                        "none" => "none",
                        "double" => "underline double",
                        "wave" | "wavyHeavy" | "wavyDouble" => "underline wavy",
                        "dotted" | "dottedHeavy" => "underline dotted",
                        "dash" | "dashedHeavy" | "dashLong" => "underline dashed",
                        _ => "underline",
                    })
                }
                "w:strike" | "w:dstrike" => self.strike = Some(on(kid)),
                "w:color" => self.colour = colour(value).or(Some("inherit".into())),
                "w:highlight" => self.back = value.and_then(marker).map(str::to_string),
                "w:shd" => self.back = colour(kid.attr("w:fill")).or(self.back.take()),
                "w:vertAlign" => {
                    self.raised = match value {
                        Some("superscript") => Some("super"),
                        Some("subscript") => Some("sub"),
                        _ => None,
                    }
                }
                "w:caps" => self.capitals = on(kid).then_some("text-transform:uppercase"),
                "w:smallCaps" => self.capitals = on(kid).then_some("font-variant:small-caps"),
                "w:rtl" => self.right_to_left = Some(on(kid)),
                "w:vanish" => self.hidden = Some(on(kid)),
                _ => {}
            }
        }
    }

    fn family(&self, complex: bool) -> String {
        let Some(font) = &self.font[complex as usize] else {
            return String::new();
        };
        // The free ones have letters as wide as those of Word.
        let like = match font.as_str() {
            "Calibri" => "Carlito,",
            "Cambria" => "Caladea,",
            "Arial" => "'Liberation Sans',",
            "Times New Roman" => "'Liberation Serif',",
            "Courier New" => "'Liberation Mono',",
            _ => "",
        };
        let font: String = font
            .chars()
            .filter(|c| !"'\"\\<>;{}&".contains(*c))
            .collect();
        format!("font-family:'{font}',{like}Arial,sans-serif;")
    }

    fn style(&self, complex: bool) -> String {
        let at = complex as usize;
        let mut out = String::new();
        if self.bold[at] == Some(true) {
            out += "font-weight:bold;";
        }
        if self.italic[at] == Some(true) {
            out += "font-style:italic;";
        }
        let size = self.size[at].unwrap_or(10.);
        let shown = if self.raised.is_some() {
            size * 0.65
        } else {
            size
        };
        let _ = write!(out, "font-size:{shown}pt;");
        out += &self.family(complex);
        let line = match (self.underline.unwrap_or("none"), self.strike == Some(true)) {
            ("none", true) => "line-through".into(),
            ("none", false) => String::new(),
            (under, false) => under.to_string(),
            (under, true) => format!("{under} line-through"),
        };
        if !line.is_empty() {
            let _ = write!(out, "text-decoration:{line};");
        }
        if let Some(colour) = self.colour.as_ref().filter(|colour| *colour != "inherit") {
            let _ = write!(out, "color:{colour};");
        }
        if let Some(back) = &self.back {
            let _ = write!(out, "background:{back};");
        }
        if let Some(raised) = self.raised {
            let _ = write!(out, "vertical-align:{raised};");
        }
        if let Some(capitals) = self.capitals {
            let _ = write!(out, "{capitals};");
        }
        out
    }
}

/// How a paragraph is set.
#[derive(Default, Clone)]
struct Setting {
    align: Option<&'static str>,
    right_to_left: Option<bool>,
    before: Option<f32>,
    after: Option<f32>,
    line: Option<String>,
    start: Option<f32>,
    end: Option<f32>,
    /// Of the first line; less than nothing where it hangs out.
    first: Option<f32>,
    list: Option<String>,
    level: Option<usize>,
    back: Option<String>,
    borders: Vec<(&'static str, String)>,
    new_page: Option<bool>,
    with_next: Option<bool>,
    in_one: Option<bool>,
    /// No room between paragraphs of the same style.
    close: Option<bool>,
    /// The last place that Tab goes to is at the end of the line.
    tab_to_end: bool,
}

impl Setting {
    fn read(&mut self, node: &Node) {
        for kid in node.nodes() {
            match kid.name.as_str() {
                // "Left" is where lines start, also where that is at the right.
                "w:jc" => {
                    self.align = Some(match kid.attr("w:val").unwrap_or_default() {
                        "center" => "center",
                        "right" | "end" => "end",
                        "both" | "distribute" | "lowKashida" | "mediumKashida" | "highKashida" => {
                            "justify"
                        }
                        _ => "start",
                    })
                }
                "w:bidi" => self.right_to_left = Some(on(kid)),
                "w:spacing" => {
                    self.before = twips(kid, "w:before").or(self.before);
                    self.after = twips(kid, "w:after").or(self.after);
                    if let Some(line) = twips(kid, "w:line") {
                        self.line = match kid.attr("w:lineRule") {
                            Some("exact") => Some(format!("{line}pt")),
                            Some("atLeast") => None,
                            // In twelfths of a line; one is what the font says.
                            _ if (line - 12.).abs() < 0.1 => None,
                            _ => Some(format!("{:.3}", line / 12. * 1.2)),
                        };
                    }
                }
                "w:ind" => {
                    let either = |one, other| twips(kid, one).or(twips(kid, other));
                    self.start = either("w:start", "w:left").or(self.start);
                    self.end = either("w:end", "w:right").or(self.end);
                    let hangs = twips(kid, "w:hanging").map(|hangs| -hangs);
                    self.first = hangs.or(twips(kid, "w:firstLine")).or(self.first);
                }
                "w:numPr" => {
                    let value = |name| kid.kid(name).and_then(|node| node.attr("w:val"));
                    self.list = value("w:numId").map(str::to_string).or(self.list.take());
                    let level = value("w:ilvl").and_then(|level| level.parse().ok());
                    self.level = level.or(self.level);
                }
                "w:shd" => self.back = colour(kid.attr("w:fill")),
                "w:pBdr" => {
                    let sides = [
                        ("w:top", "top"),
                        ("w:bottom", "bottom"),
                        ("w:left", "left"),
                        ("w:right", "right"),
                    ];
                    let sides = sides
                        .iter()
                        .filter_map(|(name, side)| Some((*side, border(kid.kid(name)?))));
                    self.borders = sides.collect();
                }
                "w:pageBreakBefore" => self.new_page = Some(on(kid)),
                "w:keepNext" => self.with_next = Some(on(kid)),
                "w:keepLines" => self.in_one = Some(on(kid)),
                "w:contextualSpacing" => self.close = Some(on(kid)),
                "w:tabs" => {
                    let last = kid.all("w:tab").last().and_then(|tab| tab.attr("w:val"));
                    self.tab_to_end = matches!(last, Some("right" | "end"));
                }
                _ => {}
            }
        }
    }

    fn style(&self, hugs_last: bool, hugs_next: bool) -> String {
        let mut out = String::new();
        let mut points = |name: &str, value: Option<f32>| {
            if let Some(value) = value.filter(|value| *value != 0.) {
                let _ = write!(out, "{name}:{value}pt;");
            }
        };
        let close = self.close == Some(true);
        // As padding: margins that meet would become one.
        points("padding-top", self.before.filter(|_| !(close && hugs_last)));
        points(
            "margin-bottom",
            self.after.filter(|_| !(close && hugs_next)),
        );
        points("margin-inline-start", self.start);
        points("margin-inline-end", self.end);
        points("text-indent", self.first);
        if let Some(align) = self.align.filter(|align| *align != "start") {
            let _ = write!(out, "text-align:{align};");
        }
        if let Some(line) = &self.line {
            let _ = write!(out, "line-height:{line};");
        }
        if let Some(back) = &self.back {
            let _ = write!(out, "background:{back};");
        }
        for (side, border) in &self.borders {
            let _ = write!(out, "border-{side}:{border};");
        }
        for (is, says) in [
            (self.new_page, "break-before:page;"),
            (self.with_next, "break-after:avoid;"),
            (self.in_one, "break-inside:avoid;"),
        ] {
            if is == Some(true) {
                out += says;
            }
        }
        out
    }
}

#[derive(Default, Clone)]
struct Look {
    setting: Setting,
    letters: Letters,
}

#[derive(Default)]
struct Style {
    based_on: Option<String>,
    node: Option<Node>,
}

/// One level of a list.
#[derive(Default, Clone)]
struct Level {
    starts: u32,
    counts: String,
    text: String,
    setting: Option<Node>,
    letters: Option<Node>,
    /// What comes after the number.
    after: String,
}

#[derive(Default, Clone)]
struct List {
    /// Lists that go on counting together have the same.
    counter: String,
    levels: HashMap<usize, Level>,
}

/// What is said of a table besides its own cells.
#[derive(Default, Clone)]
struct Sheet {
    borders: HashMap<String, String>,
    first_row: Option<Node>,
    banded: Option<Node>,
    look: Look,
}

/// A paragraph on its way.
#[derive(Default)]
struct Line {
    html: String,
    /// What Tab moved to the end of the line.
    at_end: Option<String>,
    /// Boxes that are held by it, and come after it.
    boxes: String,
}

impl Line {
    fn put(&mut self, html: &str) {
        self.at_end
            .as_mut()
            .unwrap_or(&mut self.html)
            .push_str(html);
    }
}

struct Document<'a> {
    parts: Parts<'a>,
    styles: HashMap<String, Style>,
    /// The styles of paragraphs and of tables that say none.
    usual: (Option<String>, Option<String>),
    defaults: Look,
    fonts: Fonts,
    lists: HashMap<String, List>,
    counted: HashMap<String, Vec<u32>>,
    /// Where the pictures and links of a part lead.
    links: HashMap<String, String>,
    notes: HashMap<String, Node>,
    noted: Vec<String>,
    sheet: String,
}

fn links(parts: &Parts, part: &str) -> HashMap<String, String> {
    let (folder, name) = part.rsplit_once('/').unwrap_or(("", part));
    let node = parts.xml(&format!("{folder}/_rels/{name}.rels"));
    let mut all = HashMap::new();
    for link in node.iter().flat_map(|node| node.all("Relationship")) {
        let (Some(id), Some(target)) = (link.attr("Id"), link.attr("Target")) else {
            continue;
        };
        let target = match link.attr("TargetMode") {
            Some("External") => target.to_string(),
            _ if target.starts_with('/') => target.to_string(),
            _ => match target.strip_prefix("../") {
                Some(target) => target.to_string(),
                None => format!("{folder}/{target}"),
            },
        };
        all.insert(id.to_string(), target);
    }
    all
}

impl<'a> Document<'a> {
    fn open(parts: Parts<'a>) -> Option<Self> {
        let theme = parts.xml("word/theme/theme1.xml");
        let fonts = theme.as_ref().map(Fonts::read).unwrap_or_default();
        let mut document = Self {
            links: links(&parts, "word/document.xml"),
            fonts,
            parts,
            styles: HashMap::new(),
            usual: (None, None),
            defaults: Look::default(),
            lists: HashMap::new(),
            counted: HashMap::new(),
            notes: HashMap::new(),
            noted: Vec::new(),
            sheet: String::new(),
        };
        if let Some(styles) = document.parts.xml("word/styles.xml") {
            document.read_styles(styles);
        }
        if let Some(lists) = document.parts.xml("word/numbering.xml") {
            document.read_lists(&lists);
        }
        if let Some(notes) = document.parts.xml("word/footnotes.xml") {
            for note in notes.into_nodes() {
                if let Some(id) = note.attr("w:id") {
                    document.notes.insert(id.to_string(), note);
                }
            }
        }
        Some(document)
    }

    fn read_styles(&mut self, styles: Node) {
        if let Some(defaults) = styles.kid("w:docDefaults") {
            if let Some(node) = defaults.find("w:rPr") {
                self.defaults.letters.read(node, &self.fonts);
            }
            if let Some(node) = defaults.find("w:pPr") {
                self.defaults.setting.read(node);
            }
        }
        for node in styles.into_nodes().filter(|node| node.name == "w:style") {
            let Some(id) = node.attr("w:styleId").map(str::to_string) else {
                continue;
            };
            if matches!(node.attr("w:default"), Some("1" | "true")) {
                match node.attr("w:type") {
                    Some("paragraph") => self.usual.0 = Some(id.clone()),
                    Some("table") => self.usual.1 = Some(id.clone()),
                    _ => {}
                }
            }
            let based_on = node.kid("w:basedOn").and_then(|node| node.attr("w:val"));
            let based_on = based_on.map(str::to_string);
            let node = Some(node);
            self.styles.insert(id, Style { based_on, node });
        }
    }

    /// The style `id` and those it is built on, those first.
    fn chain(&self, id: Option<&str>) -> Vec<&Node> {
        let mut chain = Vec::new();
        let mut next = id;
        while let Some(style) = next.and_then(|id| self.styles.get(id)) {
            chain.extend(&style.node);
            next = style.based_on.as_deref();
            if chain.len() > DEEP {
                break;
            }
        }
        chain.reverse();
        chain
    }

    fn apply(&self, look: &mut Look, id: Option<&str>) {
        for style in self.chain(id) {
            if let Some(node) = style.kid("w:pPr") {
                look.setting.read(node);
            }
            if let Some(node) = style.kid("w:rPr") {
                look.letters.read(node, &self.fonts);
            }
        }
    }

    fn read_lists(&mut self, node: &Node) {
        let value = |node: &Node, name| {
            let value = node.kid(name).and_then(|kid| kid.attr("w:val"));
            value.map(str::to_string)
        };
        let level = |node: &Node| {
            let at = node.attr("w:ilvl")?.parse::<usize>().ok()?;
            let starts = value(node, "w:start").and_then(|starts| starts.parse().ok());
            let level = Level {
                starts: starts.unwrap_or(1),
                counts: value(node, "w:numFmt").unwrap_or("decimal".into()),
                text: value(node, "w:lvlText").unwrap_or_default(),
                setting: node.kid("w:pPr").cloned(),
                letters: node.kid("w:rPr").cloned(),
                after: value(node, "w:suff").unwrap_or("tab".into()),
            };
            Some((at, level))
        };
        let mut kinds = HashMap::new();
        for kind in node.all("w:abstractNum") {
            if let Some(id) = kind.attr("w:abstractNumId") {
                let levels: HashMap<_, _> = kind.all("w:lvl").filter_map(level).collect();
                kinds.insert(id.to_string(), levels);
            }
        }
        for list in node.all("w:num") {
            let (Some(id), Some(kind)) = (list.attr("w:numId"), value(list, "w:abstractNumId"))
            else {
                continue;
            };
            let mut levels = kinds.get(&kind).cloned().unwrap_or_default();
            let mut counter = kind;
            for other in list.all("w:lvlOverride") {
                // It counts for itself.
                counter = format!("of {id}");
                let at = other.attr("w:ilvl").and_then(|at| at.parse::<usize>().ok());
                if let Some(own) = other.kid("w:lvl").and_then(level) {
                    levels.insert(own.0, own.1);
                }
                let starts = value(other, "w:startOverride").and_then(|at| at.parse().ok());
                if let (Some(at), Some(starts)) = (at, starts) {
                    levels.entry(at).or_default().starts = starts;
                }
            }
            self.lists.insert(id.to_string(), List { counter, levels });
        }
    }

    /// The number of the next paragraph of a list.
    fn count(&mut self, list: &List, at: usize) -> Option<String> {
        let level = list.levels.get(&at)?;
        let starts = |at: usize| list.levels.get(&at).map_or(1, |level| level.starts);
        let counted = self.counted.entry(list.counter.clone()).or_default();
        counted.truncate(at + 1);
        while counted.len() < at {
            counted.push(starts(counted.len()));
        }
        match counted.get_mut(at) {
            Some(number) => *number += 1,
            None => counted.push(level.starts),
        }
        if level.counts == "bullet" {
            return Some(level.text.chars().map(sign).collect());
        }
        let mut text = level.text.clone();
        for (at, number) in counted.iter().enumerate() {
            let how = list
                .levels
                .get(&at)
                .map_or("decimal", |level| &level.counts);
            text = text.replace(&format!("%{}", at + 1), &number_as(*number, how));
        }
        Some(text)
    }

    fn page(&mut self) -> Option<String> {
        let document = self.parts.xml("word/document.xml")?;
        let body = document.kid("w:body")?;
        let mut sections: Vec<(String, Option<&Node>)> = Vec::new();
        let mut blocks = Vec::new();
        let usual = Look::default();
        for node in body.nodes() {
            if node.name == "w:sectPr" {
                sections.push((self.blocks(&blocks, &usual, 0), Some(node)));
                blocks.clear();
                continue;
            }
            blocks.push(node);
            let ends = node.kid("w:pPr").and_then(|node| node.kid("w:sectPr"));
            if let Some(ends) = ends {
                sections.push((self.blocks(&blocks, &usual, 0), Some(ends)));
                blocks.clear();
            }
        }
        if !blocks.is_empty() {
            sections.push((self.blocks(&blocks, &usual, 0), None));
        }
        let notes = self.written_notes();
        // They are on the sheets of the last one.
        if let Some((blocks, _)) = sections.last_mut() {
            *blocks += &notes;
        }
        let mut html = String::new();
        let mut on = 0;
        for (at, (blocks, node)) in sections.iter().enumerate() {
            let kind = node.and_then(|node| node.kid("w:type"));
            let goes_on = kind.and_then(|kind| kind.attr("w:val")) == Some("continuous");
            if at == 0 || !goes_on {
                on = at;
                self.paper(at, *node);
            }
            let columns = node.and_then(|node| node.kid("w:cols"));
            let count = columns.and_then(|node| node.attr("w:num")?.parse::<u32>().ok());
            let mut style = format!("page:s{on};");
            if let Some(count) = count.filter(|count| (2..10).contains(count)) {
                let gap = columns
                    .and_then(|node| twips(node, "w:space"))
                    .unwrap_or(36.);
                let _ = write!(style, "columns:{count};column-gap:{gap}pt;");
            }
            let _ = write!(html, "<section style=\"{style}\">{blocks}</section>");
        }
        let sheet = &self.sheet;
        Some(format!(
            "{HEAD}<style>{BASE}{sheet}</style></head><body>{html}</body></html>"
        ))
    }

    /// The size of the sheets of a section, and what is at the top and bottom of each.
    fn paper(&mut self, at: usize, node: Option<&Node>) {
        let length = |part: &str, name: &str, usual: f32| {
            let part = node.and_then(|node| node.kid(part));
            let length = part.and_then(|part| twips(part, name)).unwrap_or(usual);
            length.abs().clamp(0., 5000.)
        };
        let (width, height) = (
            length("w:pgSz", "w:w", 595.3),
            length("w:pgSz", "w:h", 841.9),
        );
        let side = |name| length("w:pgMar", name, 72.);
        let mut sheet = format!(
            "size:{width}pt {height}pt;margin:{}pt {}pt {}pt {}pt;",
            side("w:top"),
            side("w:right"),
            side("w:bottom"),
            side("w:left")
        );
        let node = node.cloned().unwrap_or_default();
        let other_first = node.kid("w:titlePg").is_some_and(on);
        let mut first = String::new();
        for (name, edge) in [
            ("w:headerReference", "top"),
            ("w:footerReference", "bottom"),
        ] {
            let of = |links: &HashMap<String, String>, kind: &str| {
                let mut all = node.all(name);
                let one = all.find(|node| node.attr("w:type").unwrap_or("default") == kind)?;
                links.get(one.attr("r:id")?).cloned()
            };
            if let Some(part) = of(&self.links, "default") {
                sheet += &self.edge(&part, edge);
            }
            if other_first {
                for place in ["left", "center", "right"] {
                    let _ = write!(first, "@{edge}-{place}{{content:none}}");
                }
                if let Some(part) = of(&self.links, "first") {
                    first += &self.edge(&part, edge);
                }
            }
        }
        let _ = write!(self.sheet, "@page s{at}{{{sheet}}}");
        if !first.is_empty() {
            let _ = write!(self.sheet, "@page s{at}:first{{{first}}}");
        }
    }

    /// What is at the top or the bottom of each sheet. Browsers have three boxes there.
    fn edge(&mut self, part: &str, edge: &str) -> String {
        let Some(node) = self.parts.xml(part) else {
            return String::new();
        };
        let own = links(&self.parts, part);
        let body = std::mem::replace(&mut self.links, own);
        // At the left, in the middle, at the right.
        let mut boxes: [Vec<String>; 3] = Default::default();
        let mut style = String::new();
        let mut rows: Vec<(Vec<&Node>, bool)> = Vec::new();
        node.each("w:p", &mut |line| rows.push((vec![line], false)));
        let mut tables = Vec::new();
        node.each("w:tr", &mut |row| tables.push(row));
        let in_tables = tables.iter().map(|row| {
            let mut lines = Vec::new();
            row.all("w:tc")
                .for_each(|cell| lines.extend(cell.kid("w:p")));
            (lines, true)
        });
        if !tables.is_empty() {
            rows = in_tables.collect();
        }
        for (lines, is_row) in rows {
            let mut place = 0;
            let mut turned = false;
            let mut pieces: [String; 3] = Default::default();
            for (at, line) in lines.iter().enumerate() {
                let look = self.look_of(line, &Look::default());
                turned = look.setting.right_to_left == Some(true);
                place = match look.setting.align {
                    _ if is_row => (at * 2 / (lines.len() - 1).max(1)).min(2),
                    Some("center") => 1,
                    Some("end") => 2,
                    _ => 0,
                };
                let mut field = Field::default();
                self.edge_pieces(line, &look, &mut place, &mut pieces, &mut field, &mut style);
            }
            let _ = place;
            if turned {
                pieces.swap(0, 2);
            }
            for (all, piece) in boxes.iter_mut().zip(pieces) {
                if !piece.is_empty() {
                    all.push(piece);
                }
            }
        }
        self.links = body;
        let mut out = String::new();
        for (place, lines) in ["left", "center", "right"].iter().zip(boxes) {
            if !lines.is_empty() {
                let lines = lines.join(" \"\\a \" ");
                let _ = write!(
                    out,
                    "@{edge}-{place}{{white-space:pre;{style}content:{lines}}}"
                );
            }
        }
        out
    }

    fn edge_pieces(
        &self,
        node: &Node,
        look: &Look,
        place: &mut usize,
        pieces: &mut [String; 3],
        field: &mut Field,
        style: &mut String,
    ) {
        for kid in node.nodes() {
            let mut put = |piece: String| {
                pieces[*place].push(' ');
                pieces[*place] += &piece;
            };
            match kid.name.as_str() {
                "w:pPr" | "w:rPr" | "mc:Fallback" | "w:del" => {}
                "w:fldChar" => match kid.attr("w:fldCharType") {
                    Some("begin") => *field = Field::Says(String::new()),
                    Some("separate") => {
                        if let Field::Says(says) = &*field {
                            let counter = counter(says);
                            *field = match counter {
                                Some(counter) => {
                                    put(counter.into());
                                    Field::Counts
                                }
                                None => Field::Out,
                            }
                        }
                    }
                    _ => *field = Field::Out,
                },
                "w:instrText" => {
                    if let Field::Says(says) = field {
                        *says += &kid.text();
                    }
                }
                "w:fldSimple" if counter(kid.attr("w:instr").unwrap_or_default()).is_some() => {
                    put(counter(kid.attr("w:instr").unwrap_or_default())
                        .unwrap_or("")
                        .into());
                }
                "w:t" if matches!(field, Field::Out) => {
                    let text = kid.text();
                    if style.is_empty() && !text.trim().is_empty() {
                        let mut letters = look.letters.clone();
                        if let Some(own) = node.kid("w:rPr") {
                            letters.read(own, &self.fonts);
                        }
                        *style = letters.style(is_complex(&text));
                    }
                    put(quoted(&text));
                }
                "w:tab" | "w:ptab" => *place = (*place + 1).min(2),
                "w:drawing" => {
                    let picture = kid.find("a:blip").and_then(|blip| self.picture(blip));
                    if let (Some(picture), Some((width, height))) = (picture, extent(kid)) {
                        // Browsers show it here as large as it says it is.
                        let drawing = format!(
                            "<svg xmlns='http://www.w3.org/2000/svg' width='{width}pt' height='{height}pt'>\
                             <image href='{picture}' width='100%' height='100%' preserveAspectRatio='none'/></svg>"
                        );
                        let bytes = base64::engine::general_purpose::STANDARD.encode(drawing);
                        put(format!("url(data:image/svg+xml;base64,{bytes})"));
                    }
                }
                _ => self.edge_pieces(kid, look, place, pieces, field, style),
            }
        }
    }

    fn picture(&self, node: &Node) -> Option<String> {
        let id = node.attr("r:embed").or(node.attr("r:id"))?;
        self.parts.picture(self.links.get(id)?)
    }

    fn written_notes(&mut self) -> String {
        if self.noted.is_empty() {
            return String::new();
        }
        let own = links(&self.parts, "word/footnotes.xml");
        let body = std::mem::replace(&mut self.links, own);
        let mut html = String::from("<hr>");
        // One note may have another.
        let mut at = 0;
        while let Some(note) = self
            .noted
            .get(at)
            .and_then(|id| self.notes.get(id))
            .cloned()
        {
            at += 1;
            let blocks: Vec<&Node> = note.nodes().collect();
            let blocks = self.blocks(&blocks, &Look::default(), 0);
            let blocks = blocks.replacen(NOTE, &format!("<sup>{at}</sup>"), 1);
            let _ = write!(html, "<div id=\"note{at}\">{blocks}</div>");
        }
        self.links = body;
        html
    }

    /// Paragraphs and tables, one below the other.
    fn blocks(&mut self, nodes: &[&Node], base: &Look, depth: usize) -> String {
        let mut html = String::new();
        if depth > DEEP {
            return html;
        }
        // What only holds others is opened.
        let mut all = Vec::new();
        fn open<'n>(node: &'n Node, all: &mut Vec<&'n Node>, depth: usize) {
            match node.name.as_str() {
                "w:p" | "w:tbl" => all.push(node),
                "w:sdt" | "w:sdtContent" | "w:ins" | "w:moveTo" | "w:customXml" if depth < DEEP => {
                    node.nodes().for_each(|node| open(node, all, depth + 1));
                }
                _ => {}
            }
        }
        nodes.iter().for_each(|node| open(node, &mut all, 0));
        fn style(node: Option<&Node>) -> Option<&str> {
            let node = node.filter(|node| node.name == "w:p")?;
            let style = node.kid("w:pPr").and_then(|node| node.kid("w:pStyle"));
            Some(style.and_then(|style| style.attr("w:val")).unwrap_or(""))
        }
        for (at, node) in all.iter().enumerate() {
            if node.name == "w:tbl" {
                html += &self.table(node, depth);
                continue;
            }
            let own = style(Some(*node));
            let last = at.checked_sub(1).and_then(|at| style(all.get(at).copied()));
            let next = style(all.get(at + 1).copied());
            html += &self.paragraph(node, base, (last == own, next == own), depth);
        }
        html
    }

    fn look_of(&self, node: &Node, base: &Look) -> Look {
        let mut look = self.defaults.clone();
        // What the style of a table says of what is in it.
        look.setting.after = base.setting.after.or(look.setting.after);
        look.setting.before = base.setting.before.or(look.setting.before);
        if base.setting.after.is_some() {
            look.setting.line = base.setting.line.clone();
        }
        for at in 0..2 {
            look.letters.bold[at] = base.letters.bold[at].or(look.letters.bold[at]);
        }
        look.letters.colour = base.letters.colour.clone().or(look.letters.colour);
        let own = node.kid("w:pPr");
        let style = own.and_then(|own| own.kid("w:pStyle")?.attr("w:val"));
        self.apply(&mut look, style.or(self.usual.0.as_deref()));
        let list = |setting: &Setting| {
            let list = self.lists.get(setting.list.as_ref()?)?;
            list.levels.get(&setting.level.unwrap_or(0)).cloned()
        };
        let mut told = look.setting.clone();
        if let Some(own) = own {
            told.read(own);
        }
        // The list says where its lines start, unless the paragraph itself does.
        if let Some(node) = list(&told).and_then(|level| level.setting) {
            look.setting.read(&node);
        }
        if let Some(own) = own {
            look.setting.read(own);
        }
        look
    }

    fn paragraph(
        &mut self,
        node: &Node,
        base: &Look,
        (hugs_last, hugs_next): (bool, bool),
        depth: usize,
    ) -> String {
        let look = self.look_of(node, base);
        let setting = &look.setting;
        let mut line = Line::default();
        let list = setting.list.as_ref().and_then(|id| self.lists.get(id));
        if let Some(list) = list.cloned() {
            let at = setting.level.unwrap_or(0);
            if let Some(number) = self.count(&list, at).filter(|number| !number.is_empty()) {
                let level = &list.levels[&at];
                let mut letters = look.letters.clone();
                let own = node.kid("w:pPr").and_then(|own| own.kid("w:rPr"));
                for node in own.into_iter().chain(&level.letters) {
                    letters.read(node, &self.fonts);
                }
                // Its font may be one of signs, which are letters here.
                letters.font = look.letters.font.clone();
                let mut style = letters.style(setting.right_to_left == Some(true));
                let hangs = -setting.first.unwrap_or(0.);
                match level.after.as_str() {
                    "tab" if hangs > 0. => {
                        let _ = write!(style, "min-width:{hangs}pt;");
                    }
                    "nothing" => {}
                    _ => {}
                }
                if level.after != "nothing" {
                    style += "padding-inline-end:.3em;";
                }
                let number = escaped(&number);
                line.put(&format!(
                    "<span class=\"n\" style=\"{style}\">{number}</span>"
                ));
            }
        }
        self.inline(node, &look, &mut line, depth);
        let mut html = line.html;
        if let Some(at_end) = line.at_end {
            html = format!("<span class=\"f\">{at_end}</span>{html}");
        }
        let complex = setting.right_to_left == Some(true);
        // With nothing after it, what goes on to the next sheet is the next paragraph.
        let mut boxes = line.boxes;
        if let Some(before) = html.strip_suffix(SHEET) {
            boxes += "<div class=\"b\"></div>";
            if before.is_empty() {
                return boxes;
            }
            html.truncate(before.len());
        }
        if html.is_empty() {
            // It is as high as a line.
            let mut letters = look.letters.clone();
            let own = node.kid("w:pPr").and_then(|own| own.kid("w:rPr"));
            if let Some(own) = own {
                letters.read(own, &self.fonts);
            }
            html = format!("<span style=\"{}\">&#8203;</span>", letters.style(complex));
        }
        let turned = if complex { " dir=\"rtl\"" } else { "" };
        // The size is that of the room around its letters.
        let size = look.letters.size[complex as usize].unwrap_or(10.);
        let style = look.letters.family(complex) + &setting.style(hugs_last, hugs_next);
        format!("<p{turned} style=\"font-size:{size}pt;{style}\">{html}</p>{boxes}")
    }

    /// What is in a paragraph, or in a part of it.
    fn inline(&mut self, node: &Node, look: &Look, line: &mut Line, depth: usize) {
        if depth > DEEP * 2 {
            return;
        }
        for kid in node.nodes() {
            match kid.name.as_str() {
                "w:pPr" | "w:del" | "w:moveFrom" | "w:sdtPr" => {}
                "w:r" => self.run(kid, look, line, depth),
                "w:hyperlink" => {
                    let address = kid.attr("r:id").and_then(|id| self.links.get(id)).cloned();
                    let inside = kid.attr("w:anchor").map(|anchor| format!("#{anchor}"));
                    let address = address.or(inside).filter(|address| {
                        let known = ["http://", "https://", "mailto:", "#"];
                        known.iter().any(|known| address.starts_with(known))
                    });
                    if let Some(address) = &address {
                        line.put(&format!("<a href=\"{}\">", escaped(address)));
                    }
                    let was_at_end = line.at_end.is_some();
                    self.inline(kid, look, line, depth + 1);
                    if address.is_some() {
                        match line.at_end.is_some() == was_at_end {
                            true => line.put("</a>"),
                            false => line.html += "</a>",
                        }
                    }
                }
                "w:bookmarkStart" => {
                    if let Some(name) = kid.attr("w:name").filter(|name| *name != "_GoBack") {
                        line.put(&format!("<a id=\"{}\"></a>", escaped(name)));
                    }
                }
                "m:t" => line.put(&escaped(&kid.text())),
                _ => self.inline(kid, look, line, depth + 1),
            }
        }
    }

    fn run(&mut self, node: &Node, look: &Look, line: &mut Line, depth: usize) {
        let mut letters = look.letters.clone();
        if let Some(own) = node.kid("w:rPr") {
            let style = own.kid("w:rStyle").and_then(|style| style.attr("w:val"));
            for style in self.chain(style) {
                if let Some(style) = style.kid("w:rPr") {
                    letters.read(style, &self.fonts);
                }
            }
            letters.read(own, &self.fonts);
        }
        if letters.hidden == Some(true) {
            return;
        }
        let turned = letters.right_to_left == Some(true);
        self.pieces(node, look, &letters, turned, line, depth);
    }

    fn pieces(
        &mut self,
        node: &Node,
        look: &Look,
        letters: &Letters,
        turned: bool,
        line: &mut Line,
        depth: usize,
    ) {
        let text = |line: &mut Line, text: &str| {
            if text.is_empty() {
                return;
            }
            let style = letters.style(turned || is_complex(text));
            let text = escaped(text);
            line.put(&format!("<span style=\"{style}\">{text}</span>"));
        };
        for kid in node.nodes() {
            match kid.name.as_str() {
                "w:t" => text(line, &kid.text()),
                "w:noBreakHyphen" => text(line, "\u{2011}"),
                "w:softHyphen" => text(line, "\u{ad}"),
                "w:sym" => {
                    let code = kid.attr("w:char").unwrap_or_default();
                    let letter = u32::from_str_radix(code, 16).ok().and_then(char::from_u32);
                    text(line, &letter.map(sign).unwrap_or('•').to_string());
                }
                "w:tab" => match look.setting.tab_to_end && line.at_end.is_none() {
                    true => line.at_end = Some(String::new()),
                    false => text(line, "\t"),
                },
                "w:br" | "w:cr" => line.put(match kid.attr("w:type") {
                    Some("page") => SHEET,
                    Some("column") => "<span style=\"display:block;break-before:column\"></span>",
                    _ => "<br>",
                }),
                "w:footnoteReference" => {
                    let id = kid.attr("w:id").unwrap_or_default();
                    if self.notes.contains_key(id) {
                        self.noted.push(id.into());
                        let at = self.noted.len();
                        let raised = Letters {
                            raised: Some("super"),
                            ..letters.clone()
                        };
                        let style = raised.style(turned);
                        line.put(&format!("<a href=\"#note{at}\" style=\"{style}\">{at}</a>"));
                    }
                }
                "w:footnoteRef" => {
                    line.put(NOTE);
                }
                "w:drawing" => self.drawing(kid, line, depth),
                "w:pict" | "w:object" => self.old_drawing(kid, line, depth),
                "mc:AlternateContent" => {
                    let newer = kid.kid("mc:Choice").or(kid.kid("mc:Fallback"));
                    if let Some(newer) = newer {
                        self.pieces(newer, look, letters, turned, line, depth);
                    }
                }
                _ => {}
            }
        }
    }

    fn drawing(&mut self, node: &Node, line: &mut Line, depth: usize) {
        self.boxed(node, line, depth);
        let (Some(blip), Some((width, height))) = (node.find("a:blip"), extent(node)) else {
            return;
        };
        let Some(picture) = self.picture(blip) else {
            return;
        };
        let mut style = format!("width:{width}pt;height:{height}pt;");
        // One that text flows around.
        if let Some(anchor) = node.kid("wp:anchor") {
            let place = anchor.kid("wp:positionH");
            let align = place.and_then(|place| Some(place.kid("wp:align")?.text()));
            let around = anchor.kid("wp:wrapTopAndBottom").is_none();
            style += match align.as_deref() {
                Some("center") => "display:block;margin:0 auto;",
                Some("right" | "outside") if around => "float:right;margin-left:9pt;",
                Some("left" | "inside") if around => "float:left;margin-right:9pt;",
                _ => "",
            };
        }
        let about = node.find("wp:docPr").and_then(|node| node.attr("descr"));
        let about = escaped(about.unwrap_or_default());
        line.put(&format!(
            "<img alt=\"{about}\" style=\"{style}\" src=\"{picture}\">"
        ));
    }

    fn old_drawing(&mut self, node: &Node, line: &mut Line, depth: usize) {
        self.boxed(node, line, depth);
        let Some(picture) = node.find("v:imagedata").and_then(|data| self.picture(data)) else {
            return;
        };
        let says = node.find("v:shape").and_then(|shape| shape.attr("style"));
        let mut style = String::new();
        for part in says.unwrap_or_default().split(';') {
            let Some((name, value)) = part.split_once(':') else {
                continue;
            };
            let points = value.trim().strip_suffix("pt").map(str::parse::<f32>);
            if let (Some(Ok(points)), "width" | "height") = (points, name.trim()) {
                let _ = write!(style, "{}:{points}pt;", name.trim());
            }
        }
        line.put(&format!(
            "<img alt=\"\" style=\"{style}\" src=\"{picture}\">"
        ));
    }

    /// Text in a box of its own.
    fn boxed(&mut self, node: &Node, line: &mut Line, depth: usize) {
        let Some(content) = node.find("w:txbxContent") else {
            return;
        };
        let blocks: Vec<&Node> = content.nodes().collect();
        let blocks = self.blocks(&blocks, &Look::default(), depth + 1);
        let width = extent(node).map(|(width, _)| format!("width:{width}pt;"));
        let width = width.unwrap_or_default();
        let _ = write!(
            line.boxes,
            "<div style=\"{width}max-width:100%;padding:3.6pt 7.2pt\">{blocks}</div>"
        );
    }

    fn sheet_of(&self, node: Option<&Node>) -> Sheet {
        let mut sheet = Sheet::default();
        let id = node.and_then(|node| node.kid("w:tblStyle")?.attr("w:val"));
        let mut borders = |node: Option<&Node>| {
            for side in node.iter().flat_map(|node| node.nodes()) {
                let name = side.name.trim_start_matches("w:");
                let name = name.replace("start", "left").replace("end", "right");
                sheet.borders.insert(name, border(side));
            }
        };
        for style in self.chain(id.or(self.usual.1.as_deref())) {
            let own = style.kid("w:tblPr");
            borders(own.and_then(|own| own.kid("w:tblBorders")));
            if let Some(own) = style.kid("w:pPr") {
                sheet.look.setting.read(own);
            }
            for part in style.all("w:tblStylePr") {
                match part.attr("w:type") {
                    Some("firstRow") => sheet.first_row = Some(part.clone()),
                    Some("band1Horz") => sheet.banded = Some(part.clone()),
                    _ => {}
                }
            }
        }
        borders(node.and_then(|node| node.kid("w:tblBorders")));
        // Which of these are wanted here.
        if let Some(wanted) = node.and_then(|node| node.kid("w:tblLook")) {
            let bits = wanted.attr("w:val");
            let bits = bits.and_then(|bits| u32::from_str_radix(bits, 16).ok());
            let is = |name: &str, bit: u32| match (wanted.attr(name), bits) {
                (Some(says), _) => says == "1" || says == "true",
                (None, Some(bits)) => bits & bit != 0,
                (None, None) => false,
            };
            if !is("w:firstRow", 0x20) {
                sheet.first_row = None;
            }
            if is("w:noHBand", 0x200) {
                sheet.banded = None;
            }
        }
        sheet
    }

    fn table(&mut self, node: &Node, depth: usize) -> String {
        let own = node.kid("w:tblPr");
        let sheet = self.sheet_of(own);
        let widths: Vec<f32> = node
            .kid("w:tblGrid")
            .iter()
            .flat_map(|grid| grid.all("w:gridCol"))
            .map(|column| twips(column, "w:w").unwrap_or(0.))
            .collect();
        let rows = rows(node);
        // How many rows below go on with a cell, by its row and column.
        let mut spans: HashMap<(usize, usize), usize> = HashMap::new();
        let mut open: HashMap<usize, (usize, usize)> = HashMap::new();
        for (at, row) in rows.iter().enumerate() {
            for (column, _, cell) in cells(row) {
                let merged = cell.kid("w:tcPr").and_then(|own| own.kid("w:vMerge"));
                match merged.map(|merged| merged.attr("w:val")) {
                    None => {
                        open.remove(&column);
                    }
                    Some(Some("restart")) => {
                        open.insert(column, (at, column));
                    }
                    Some(_) => {
                        if let Some(first) = open.get(&column) {
                            *spans.entry(*first).or_insert(1) += 1;
                        }
                    }
                }
            }
        }
        let turned = own.and_then(|own| own.kid("w:bidiVisual")).is_some_and(on);
        let mut style = String::new();
        let all: f32 = widths.iter().sum();
        let wide = own.and_then(|own| own.kid("w:tblW"));
        match wide.and_then(|wide| Some((wide.attr("w:type")?, wide.attr("w:w")?))) {
            Some(("pct", part)) => {
                let part = match part.strip_suffix('%') {
                    Some(part) => part.parse::<f32>().ok(),
                    None => part.parse::<f32>().ok().map(|part| part / 50.),
                };
                let _ = write!(style, "width:{}%;", part.unwrap_or(100.).clamp(1., 100.));
            }
            _ if all > 0. => {
                let _ = write!(style, "width:{all}pt;");
            }
            _ => style += "table-layout:auto;",
        }
        let place = own.and_then(|own| own.kid("w:jc")?.attr("w:val"));
        match place {
            Some("center") => style += "margin:0 auto;",
            Some("right" | "end") => style += "margin-inline-start:auto;",
            _ => {
                let from = own.and_then(|own| twips(own.kid("w:tblInd")?, "w:w"));
                if let Some(from) = from.filter(|from| *from != 0.) {
                    let _ = write!(style, "margin-inline-start:{from}pt;");
                }
            }
        }
        let turned = if turned { " dir=\"rtl\"" } else { "" };
        let mut html = format!("<table{turned} style=\"{style}\"><colgroup>");
        for width in widths.iter().filter(|_| all > 0.) {
            let _ = write!(html, "<col style=\"width:{:.2}%\">", width / all * 100.);
        }
        html += "</colgroup>";
        let is_head = |row: &Node| {
            let own = row.kid("w:trPr").and_then(|own| own.kid("w:tblHeader"));
            own.is_some_and(on)
        };
        let heads = rows.iter().take_while(|row| is_head(row)).count();
        let heads = if heads < rows.len() { heads } else { 0 };
        let columns = widths.len();
        for (at, row) in rows.iter().enumerate() {
            if at == 0 && heads > 0 {
                html += "<thead>";
            }
            if at == heads {
                html += if heads > 0 {
                    "</thead><tbody>"
                } else {
                    "<tbody>"
                };
            }
            let own = row.kid("w:trPr");
            let height = own.and_then(|own| twips(own.kid("w:trHeight")?, "w:val"));
            let mut style = String::new();
            if let Some(height) = height {
                let _ = write!(style, "height:{height}pt;");
            }
            if own.and_then(|own| own.kid("w:cantSplit")).is_some_and(on) {
                style += "break-inside:avoid;";
            }
            let _ = write!(html, "<tr style=\"{style}\">");
            let special = match &sheet.first_row {
                Some(first) if at == 0 => Some(first),
                first => sheet
                    .banded
                    .as_ref()
                    .filter(|_| (at + first.is_some() as usize).is_multiple_of(2)),
            };
            let mut look = sheet.look.clone();
            if let Some(letters) = special.and_then(|special| special.kid("w:rPr")) {
                look.letters.read(letters, &self.fonts);
            }
            for (column, wide, cell) in cells(row) {
                let own = cell.kid("w:tcPr");
                let merged = own.and_then(|own| own.kid("w:vMerge"));
                if merged.is_some_and(|merged| merged.attr("w:val") != Some("restart")) {
                    continue;
                }
                let high = spans.get(&(at, column)).copied().unwrap_or(1);
                let mut style = String::new();
                let theirs = special.and_then(|special| special.kid("w:tcPr"));
                if let Some(back) = own.and_then(shade).or(theirs.and_then(shade)) {
                    let _ = write!(style, "background:{back};");
                }
                let last = (at + high >= rows.len(), column + wide >= columns.max(1));
                for (side, outer) in [
                    ("top", at == 0),
                    ("bottom", last.0),
                    ("left", column == 0),
                    ("right", last.1),
                ] {
                    let inner = match side {
                        "top" | "bottom" => "insideH",
                        _ => "insideV",
                    };
                    let said = |node: &Node| {
                        let borders = node.kid("w:tcBorders")?;
                        let other = if side == "left" { "w:start" } else { "w:end" };
                        let is_side = side == "left" || side == "right";
                        let own = borders.kid(&format!("w:{side}"));
                        own.or(borders.kid(other).filter(|_| is_side)).map(border)
                    };
                    let usual = sheet.borders.get(if outer { side } else { inner }).cloned();
                    let border = own.and_then(said).or(theirs.and_then(said)).or(usual);
                    if let Some(border) = border.filter(|border| border != "none") {
                        // Left is where lines start.
                        let side = match side {
                            "left" => "inline-start",
                            "right" => "inline-end",
                            side => side,
                        };
                        let _ = write!(style, "border-{side}:{border};");
                    }
                }
                if let Some(place) = own.and_then(|own| own.kid("w:vAlign")?.attr("w:val")) {
                    style += match place {
                        "center" => "vertical-align:middle;",
                        "bottom" => "vertical-align:bottom;",
                        _ => "",
                    };
                }
                let blocks: Vec<&Node> = cell.nodes().collect();
                let blocks = self.blocks(&blocks, &look, depth + 1);
                let _ = write!(
                    html,
                    "<td colspan=\"{wide}\" rowspan=\"{high}\" style=\"{style}\">{blocks}</td>"
                );
            }
            html += "</tr>";
        }
        html + "</tbody></table>"
    }
}

/// The rows of a table, also those in something that only holds them.
fn rows(node: &Node) -> Vec<&Node> {
    let mut rows = Vec::new();
    for kid in node.nodes() {
        match kid.name.as_str() {
            "w:tr" => rows.push(kid),
            "w:sdt" | "w:sdtContent" | "w:ins" | "w:customXml" => rows.extend(self::rows(kid)),
            _ => {}
        }
    }
    rows
}

/// The cells of a row: the column each starts at, how many it is wide, and itself.
fn cells(row: &Node) -> Vec<(usize, usize, &Node)> {
    fn open<'n>(node: &'n Node, all: &mut Vec<&'n Node>) {
        for kid in node.nodes() {
            match kid.name.as_str() {
                "w:tc" => all.push(kid),
                "w:sdt" | "w:sdtContent" | "w:customXml" => open(kid, all),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    open(row, &mut all);
    let mut column = 0;
    let place = |cell: &'_ Node| {
        let span = cell.kid("w:tcPr").and_then(|own| own.kid("w:gridSpan"));
        let span = span.and_then(|span| span.attr("w:val")?.parse::<usize>().ok());
        span.unwrap_or(1).clamp(1, 100)
    };
    let mut placed = Vec::new();
    for cell in all {
        let wide = place(cell);
        placed.push((column, wide, cell));
        column += wide;
    }
    placed
}

/// How large a drawing is, in points.
fn extent(node: &Node) -> Option<(f32, f32)> {
    let extent = node.find("wp:extent")?;
    let side = |name| Some(extent.attr(name)?.parse::<f32>().ok()? / 12700.);
    Some((side("cx")?, side("cy")?))
}

/// Something in a text that Word works out, like the number of the page.
#[derive(Default)]
enum Field {
    #[default]
    Out,
    Says(String),
    /// The browser counts, so what Word had there is left out.
    Counts,
}

fn counter(says: &str) -> Option<&'static str> {
    match says.split_whitespace().next()?.to_uppercase().as_str() {
        "PAGE" => Some("counter(page)"),
        "NUMPAGES" | "SECTIONPAGES" => Some("counter(pages)"),
        _ => None,
    }
}

/// The letters that fonts of signs have in places of their own.
fn sign(letter: char) -> char {
    match letter as u32 {
        0xf0b7 | 0xf09f | 0xf06c => '•',
        0xf0a7 | 0xf06e => '▪',
        0xf0a8 | 0xf071 | 0xf06f => '□',
        0xf0d8 => '➢',
        0xf0e0 | 0xf0ae => '→',
        0xf0fc | 0xf0fe => '✓',
        0xf0fb | 0xf0fd => '✗',
        0xf076 => '❖',
        0xf02d => '–',
        0xf000..=0xf0ff => '•',
        _ => letter,
    }
}

fn number_as(number: u32, how: &str) -> String {
    let letters = |all: &str| {
        let all: Vec<char> = all.chars().collect();
        let at = (number.max(1) - 1) as usize;
        let times = (at / all.len() + 1).min(20);
        all[at % all.len()].to_string().repeat(times)
    };
    match how {
        "none" => String::new(),
        "decimalZero" => format!("{number:02}"),
        "lowerLetter" => letters("abcdefghijklmnopqrstuvwxyz"),
        "upperLetter" => letters("ABCDEFGHIJKLMNOPQRSTUVWXYZ"),
        "lowerRoman" => roman(number).to_lowercase(),
        "upperRoman" => roman(number),
        "arabicAlpha" => letters("أبتثجحخدذرزسشصضطظعغفقكلمنهوي"),
        "arabicAbjad" => letters("أبجدهوزحطيكلمنسعفصقرشتثخذضظغ"),
        "hindiNumbers" => number
            .to_string()
            .chars()
            .filter_map(|digit| char::from_u32(digit as u32 - 0x30 + 0x660))
            .collect(),
        _ => number.to_string(),
    }
}

fn roman(mut number: u32) -> String {
    let all = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let mut out = String::new();
    number = number.min(3999);
    for (value, letters) in all {
        while number >= value {
            out += letters;
            number -= value;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    const W: &str = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";

    fn made(parts: &[(&str, String)], ending: &str) -> String {
        let mut file = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, text) in parts {
            let options = zip::write::SimpleFileOptions::default();
            file.start_file(*name, options).unwrap();
            file.write_all(text.as_bytes()).unwrap();
        }
        page(&file.finish().unwrap().into_inner(), ending).unwrap()
    }

    fn word(body: &str, more: &[(&str, String)]) -> String {
        let body = format!("<w:document {W}><w:body>{body}</w:body></w:document>");
        let mut parts = vec![("word/document.xml", body)];
        parts.extend(more.iter().cloned());
        made(&parts, "docx")
    }

    #[test]
    fn styles_are_built_on_others() {
        let styles = format!(
            "<w:styles {W}><w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val='22'/></w:rPr></w:rPrDefault></w:docDefaults>\
             <w:style w:type='paragraph' w:styleId='A'><w:rPr><w:b/><w:color w:val='112233'/></w:rPr></w:style>\
             <w:style w:type='paragraph' w:styleId='B'><w:basedOn w:val='A'/><w:pPr><w:jc w:val='center'/></w:pPr></w:style>\
             <w:style w:type='paragraph' w:styleId='C'><w:basedOn w:val='C'/></w:style></w:styles>"
        );
        let html = word(
            "<w:p><w:pPr><w:pStyle w:val='B'/></w:pPr><w:r><w:t>One</w:t></w:r><w:r><w:rPr><w:b w:val='0'/></w:rPr><w:t>Two</w:t></w:r></w:p>\
             <w:p><w:pPr><w:pStyle w:val='C'/></w:pPr><w:r><w:t>Three</w:t></w:r></w:p>",
            &[("word/styles.xml", styles)],
        );
        assert!(html.contains("text-align:center;"));
        assert!(html.contains("font-weight:bold;font-size:11pt;color:#112233;\">One<"));
        assert!(html.contains("\"font-size:11pt;color:#112233;\">Two<"));
        assert!(html.contains(">Three<"));
    }

    #[test]
    fn lists_are_counted() {
        let level = |at: u32, how: &str, text: &str| {
            format!(
                "<w:lvl w:ilvl='{at}'><w:start w:val='1'/><w:numFmt w:val='{how}'/><w:lvlText w:val='{text}'/></w:lvl>"
            )
        };
        let lists = format!(
            "<w:numbering {W}><w:abstractNum w:abstractNumId='0'>{}{}</w:abstractNum>\
             <w:num w:numId='1'><w:abstractNumId w:val='0'/></w:num></w:numbering>",
            level(0, "decimal", "%1."),
            level(1, "lowerRoman", "%1.%2)")
        );
        let line = |at: u32| {
            format!(
                "<w:p><w:pPr><w:numPr><w:ilvl w:val='{at}'/><w:numId w:val='1'/></w:numPr></w:pPr><w:r><w:t>x</w:t></w:r></w:p>"
            )
        };
        let body: String = [0, 1, 1, 0, 1].map(line).concat();
        let html = word(&body, &[("word/numbering.xml", lists)]);
        let numbers: Vec<&str> = html
            .split("class=\"n\"")
            .skip(1)
            .map(|rest| rest.split(['>', '<']).nth(1).unwrap())
            .collect();
        assert_eq!(numbers, ["1.", "1.i)", "1.ii)", "2.", "2.i)"]);
    }

    #[test]
    fn cells_can_be_wide_and_high() {
        let cell = |own: &str, text: &str| {
            format!("<w:tc><w:tcPr>{own}</w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>")
        };
        let table = format!(
            "<w:tbl><w:tblPr><w:bidiVisual/></w:tblPr><w:tr>{}{}</w:tr><w:tr>{}{}{}</w:tr></w:tbl>",
            cell("<w:vMerge w:val='restart'/>", "High"),
            cell("<w:gridSpan w:val='2'/>", "Wide"),
            cell("<w:vMerge/>", "gone"),
            cell("", "B"),
            cell("", "C")
        );
        let html = word(&table, &[]);
        assert!(html.contains("<table dir=\"rtl\""));
        assert!(html.contains("colspan=\"1\" rowspan=\"2\""));
        assert!(html.contains("colspan=\"2\" rowspan=\"1\""));
        assert_eq!(html.matches("<td").count(), 4);
        assert!(!html.contains("gone"));
    }

    #[test]
    fn nothing_in_it_gets_out() {
        let html = word(
            "<w:p><w:r><w:rPr><w:rFonts w:ascii='x&quot;&gt;&lt;script&gt;'/></w:rPr><w:t>&lt;script&gt;</w:t></w:r>\
             <w:hyperlink r:id='a'><w:r><w:t>one</w:t></w:r></w:hyperlink><w:hyperlink r:id='b'><w:r><w:t>two</w:t></w:r></w:hyperlink></w:p>",
            &[(
                "word/_rels/document.xml.rels",
                "<Relationships><Relationship Id='a' TargetMode='External' Target='javascript:x'/>\
                 <Relationship Id='b' TargetMode='External' Target='https://example.com/?a=1&amp;b=2'/></Relationships>".into(),
            )],
        );
        assert!(!html.contains("<script") && !html.contains("javascript"));
        assert!(html.contains("href=\"https://example.com/?a=1&amp;b=2\""));
    }

    #[test]
    fn sheets_have_their_size() {
        let html = word(
            "<w:p><w:r><w:br w:type='page'/></w:r></w:p><w:p><w:r><w:t>x</w:t></w:r></w:p>\
             <w:sectPr><w:footerReference w:type='default' r:id='f'/><w:pgSz w:w='11900' w:h='16840'/></w:sectPr>",
            &[
                (
                    "word/_rels/document.xml.rels",
                    "<Relationships><Relationship Id='f' Target='footer1.xml'/></Relationships>"
                        .into(),
                ),
                (
                    "word/footer1.xml",
                    format!(
                        "<w:ftr {W}><w:p><w:pPr><w:jc w:val='center'/></w:pPr><w:r><w:t>\"Page\"</w:t></w:r><w:fldSimple w:instr=' PAGE '/></w:p></w:ftr>"
                    ),
                ),
            ],
        );
        assert!(html.contains("size:595pt 842pt;"));
        assert!(html.contains("@bottom-center{"));
        assert!(html.contains("\"\\22 Page\\22 \" counter(page)"));
        assert_eq!(html.matches("class=\"b\"").count(), 1);
    }

    #[test]
    fn open_documents_too() {
        let content = "<office:document-content><office:automatic-styles>\
             <style:style style:name='T1' style:family='text'><style:text-properties fo:font-weight='bold'/></style:style>\
             <style:style style:name='P1' style:family='paragraph'><style:paragraph-properties style:writing-mode='rl-tb'/></style:style>\
             </office:automatic-styles><office:body><office:text><text:p text:style-name='P1'>One <text:span text:style-name='T1'>two</text:span></text:p>\
             <table:table><table:table-row><table:table-cell><text:p>A</text:p></table:table-cell></table:table-row></table:table>\
             </office:text></office:body></office:document-content>";
        let html = made(&[("content.xml", content.into())], "odt");
        assert!(html.contains("<p dir=\"rtl\""));
        assert!(html.contains("<span style=\"font-weight:bold;\">two</span>"));
        assert!(html.contains("<td"));
        assert!(page(b"not one", "docx").is_err());
    }
}
