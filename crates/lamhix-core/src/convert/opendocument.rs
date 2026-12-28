//! OpenDocument texts as a web page, for [`super::page`]. Their styles are named almost as
//! those of web pages are.

use std::collections::HashMap;
use std::fmt::Write as _;

use super::markup::{Kid, Node};
use super::page::{BASE, HEAD, Parts, escaped};

const DEEP: usize = 40;

struct Document<'a, 'b> {
    parts: &'a Parts<'b>,
    /// By family and name.
    styles: HashMap<(String, String), Node>,
    lists: HashMap<String, bool>,
    notes: String,
    noted: usize,
}

pub(super) fn page(parts: &Parts) -> Option<String> {
    let content = parts.xml("content.xml")?;
    let shared = parts.xml("styles.xml");
    let mut document = Document {
        parts,
        styles: HashMap::new(),
        lists: HashMap::new(),
        notes: String::new(),
        noted: 0,
    };
    for part in shared.iter().chain([&content]) {
        document.read(part);
    }
    let text = content.find("office:text")?;
    let mut html = String::new();
    document.blocks(text, false, &mut html, 0);
    if document.noted > 0 {
        html += "<hr>";
        html += &document.notes;
    }
    let paper = shared
        .as_ref()
        .and_then(|shared| shared.find("style:page-layout-properties"));
    let mut sheet = String::new();
    if let Some(paper) = paper {
        let of = |name| paper.attr(name).filter(|value| is_plain(value));
        if let (Some(width), Some(height)) = (of("fo:page-width"), of("fo:page-height")) {
            let _ = write!(sheet, "size:{width} {height};");
        }
        for side in ["top", "right", "bottom", "left"] {
            let name = format!("fo:margin-{side}");
            if let Some(margin) = paper.attr(&name).filter(|value| is_plain(value)) {
                let _ = write!(sheet, "margin-{side}:{margin};");
            }
        }
    }
    Some(format!(
        "{HEAD}<style>{BASE}li>p{{display:inline}}@page{{{sheet}}}</style></head><body>{html}</body></html>"
    ))
}

/// Whether a value can go into a style as it is.
fn is_plain(value: &str) -> bool {
    let is = |letter: char| letter.is_alphanumeric() || " .#%-".contains(letter);
    !value.is_empty() && value.chars().all(is)
}

impl Document<'_, '_> {
    fn read(&mut self, part: &Node) {
        part.each("style:style", &mut |style| {
            if let (Some(family), Some(name)) =
                (style.attr("style:family"), style.attr("style:name"))
            {
                self.styles
                    .insert((family.into(), name.into()), style.clone());
            }
        });
        part.each("style:default-style", &mut |style| {
            if let Some(family) = style.attr("style:family") {
                self.styles
                    .insert((family.into(), String::new()), style.clone());
            }
        });
        part.each("text:list-style", &mut |style| {
            let numbered = style.nodes().next();
            let numbered = numbered.is_some_and(|level| level.name.ends_with("-number"));
            if let Some(name) = style.attr("style:name") {
                self.lists.insert(name.into(), numbered);
            }
        });
    }

    /// The style of something, and whether it goes from right to left.
    fn style(&self, family: &str, name: Option<&str>) -> (String, bool) {
        let mut chain = Vec::new();
        let mut next = name;
        while let Some(style) = next.and_then(|name| self.styles.get(&(family.into(), name.into())))
        {
            chain.push(style);
            next = style.attr("style:parent-style-name");
            if chain.len() > DEEP {
                break;
            }
        }
        chain.extend(self.styles.get(&(family.into(), String::new())));
        let mut all: Vec<(&str, String)> = Vec::new();
        let mut turned = false;
        let properties = chain.iter().rev().flat_map(|style| style.nodes());
        for properties in properties.filter(|node| node.name.ends_with("-properties")) {
            for name in [
                "fo:font-weight",
                "fo:font-style",
                "fo:font-size",
                "fo:color",
                "fo:background-color",
                "fo:text-align",
                "fo:text-indent",
                "fo:line-height",
                "fo:margin-top",
                "fo:margin-bottom",
                "fo:margin-left",
                "fo:margin-right",
                "fo:padding",
                "fo:border",
                "fo:border-top",
                "fo:border-bottom",
                "fo:border-left",
                "fo:border-right",
                "fo:break-before",
                "style:vertical-align",
            ] {
                let Some(value) = properties.attr(name).filter(|value| is_plain(value)) else {
                    continue;
                };
                let name = name.split_once(':').map_or(name, |(_, name)| name);
                all.push((name, value.to_string()));
            }
            let font = properties
                .attr("style:font-name")
                .or(properties.attr("fo:font-family"));
            if let Some(font) = font
                .map(|font| font.trim_matches('\''))
                .filter(|font| is_plain(font))
            {
                all.push(("font-family", format!("'{font}',Arial,sans-serif")));
            }
            let under = properties.attr("style:text-underline-style");
            let through = properties.attr("style:text-line-through-style");
            for (style, line) in [(under, "underline"), (through, "line-through")] {
                if style.is_some_and(|style| style != "none") {
                    all.push(("text-decoration", line.into()));
                }
            }
            match properties.attr("style:text-position") {
                Some(place) if place.starts_with("super") => {
                    all.push(("vertical-align", "super".into()))
                }
                Some(place) if place.starts_with("sub") => {
                    all.push(("vertical-align", "sub".into()))
                }
                _ => {}
            }
            if let Some(mode) = properties.attr("style:writing-mode") {
                turned = mode.starts_with("rl");
            }
        }
        let mut out = String::new();
        for (name, value) in all {
            let _ = write!(out, "{name}:{value};");
        }
        (out, turned)
    }

    fn blocks(&mut self, node: &Node, numbered: bool, html: &mut String, depth: usize) {
        if depth > DEEP {
            return;
        }
        for kid in node.nodes() {
            match kid.name.as_str() {
                "text:p" | "text:h" => {
                    let (style, turned) = self.style("paragraph", kid.attr("text:style-name"));
                    let turned = if turned { "rtl" } else { "ltr" };
                    let _ = write!(html, "<p dir=\"{turned}\" style=\"{style}\">");
                    let before = html.len();
                    self.inline(kid, html, depth + 1);
                    if html.len() == before {
                        *html += "&#8203;";
                    }
                    *html += "</p>";
                }
                "text:list" => {
                    let own = kid
                        .attr("text:style-name")
                        .and_then(|name| self.lists.get(name));
                    let numbered = own.copied().unwrap_or(numbered);
                    let tag = if numbered { "ol" } else { "ul" };
                    let _ = write!(html, "<{tag} style=\"margin:0\">");
                    for item in kid.nodes() {
                        *html += "<li>";
                        self.blocks(item, numbered, html, depth + 1);
                        *html += "</li>";
                    }
                    let _ = write!(html, "</{tag}>");
                }
                "table:table" => self.table(kid, html, depth),
                "text:section"
                | "text:index-body"
                | "text:table-of-content"
                | "text:index-title" => {
                    self.blocks(kid, numbered, html, depth + 1);
                }
                "draw:frame" => self.frame(kid, html, depth),
                _ => {}
            }
        }
    }

    fn table(&mut self, node: &Node, html: &mut String, depth: usize) {
        let (_, turned) = self.style("table", node.attr("table:style-name"));
        let turned = if turned { " dir=\"rtl\"" } else { "" };
        let _ = write!(html, "<table{turned} style=\"width:100%\"><colgroup>");
        for column in node.all("table:table-column") {
            let style = column.attr("table:style-name");
            let style =
                style.and_then(|name| self.styles.get(&("table-column".into(), name.into())));
            let width = style.and_then(|style| style.kid("style:table-column-properties"));
            let width = width.and_then(|width| width.attr("style:column-width"));
            let width = width.filter(|width| is_plain(width)).unwrap_or("auto");
            let times = column.attr("table:number-columns-repeated");
            let times = times
                .and_then(|times| times.parse::<usize>().ok())
                .unwrap_or(1);
            for _ in 0..times.min(100) {
                let _ = write!(html, "<col style=\"width:{width}\">");
            }
        }
        *html += "</colgroup>";
        let mut rows = Vec::new();
        for kid in node.nodes() {
            match kid.name.as_str() {
                "table:table-row" => rows.push(kid),
                "table:table-header-rows" | "table:table-rows" => {
                    rows.extend(kid.all("table:table-row"));
                }
                _ => {}
            }
        }
        for row in rows {
            *html += "<tr>";
            for cell in row.all("table:table-cell") {
                let (style, _) = self.style("table-cell", cell.attr("table:style-name"));
                let span = |name| {
                    let span = cell.attr(name).and_then(|span| span.parse::<usize>().ok());
                    span.unwrap_or(1).clamp(1, 1000)
                };
                let wide = span("table:number-columns-spanned");
                let high = span("table:number-rows-spanned");
                let _ = write!(
                    html,
                    "<td colspan=\"{wide}\" rowspan=\"{high}\" style=\"{style}\">"
                );
                self.blocks(cell, false, html, depth + 1);
                *html += "</td>";
            }
            *html += "</tr>";
        }
        *html += "</table>";
    }

    fn frame(&mut self, node: &Node, html: &mut String, depth: usize) {
        let side = |name| {
            node.attr(name)
                .filter(|side| is_plain(side))
                .unwrap_or("auto")
        };
        let (width, height) = (side("svg:width"), side("svg:height"));
        let picture = node.all("draw:image").find_map(|image| {
            let name = image.attr("xlink:href")?;
            self.parts.picture(name.trim_start_matches("./"))
        });
        if let Some(picture) = picture {
            let _ = write!(
                html,
                "<img alt=\"\" style=\"width:{width};height:{height}\" src=\"{picture}\">"
            );
        } else if let Some(text) = node.kid("draw:text-box") {
            let mut inside = String::new();
            self.blocks(text, false, &mut inside, depth + 1);
            let _ = write!(
                html,
                "<span style=\"display:inline-block;width:{width}\">{inside}</span>"
            );
        }
    }

    fn inline(&mut self, node: &Node, html: &mut String, depth: usize) {
        if depth > DEEP {
            return;
        }
        for kid in node.kids() {
            let kid = match kid {
                Kid::Text(text) => {
                    *html += &escaped(text);
                    continue;
                }
                Kid::Node(kid) => kid,
            };
            match kid.name.as_str() {
                "text:span" => {
                    // Only what it says itself: the rest is that of the paragraph.
                    let name = kid.attr("text:style-name").map(str::to_string);
                    let (style, _) = self.style("text", name.as_deref());
                    let _ = write!(html, "<span style=\"{style}\">");
                    self.inline(kid, html, depth + 1);
                    *html += "</span>";
                }
                "text:a" => {
                    let address = kid.attr("xlink:href").unwrap_or_default();
                    let known = ["http://", "https://", "mailto:"];
                    match known.iter().any(|known| address.starts_with(known)) {
                        true => {
                            let _ = write!(html, "<a href=\"{}\">", escaped(address));
                        }
                        false => *html += "<a>",
                    }
                    self.inline(kid, html, depth + 1);
                    *html += "</a>";
                }
                "text:s" => {
                    let count = kid
                        .attr("text:c")
                        .and_then(|count| count.parse::<usize>().ok());
                    html.extend(std::iter::repeat_n(' ', count.unwrap_or(1).min(100)));
                }
                "text:tab" => html.push('\t'),
                "text:line-break" => *html += "<br>",
                "draw:frame" => self.frame(kid, html, depth + 1),
                "text:note" => {
                    self.noted += 1;
                    let at = self.noted;
                    let _ = write!(html, "<sup>{at}</sup>");
                    if let Some(body) = kid.kid("text:note-body") {
                        let mut inside = String::new();
                        self.blocks(body, false, &mut inside, depth + 1);
                        let _ = write!(
                            self.notes,
                            "<div style=\"display:flex;gap:.4em\"><sup>{at}</sup><div>{inside}</div></div>"
                        );
                    }
                }
                "office:annotation" | "text:tracked-changes" => {}
                _ => self.inline(kid, html, depth + 1),
            }
        }
    }
}
