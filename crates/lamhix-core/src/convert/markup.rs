//! XML as a tree, for documents whose parts refer to each other.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};

/// More in each other than this is no document, but made to bring a reader down.
const DEEP: usize = 256;

#[derive(Debug, Default, Clone)]
pub struct Node {
    pub name: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Kid>,
}

#[derive(Debug, Clone)]
pub enum Kid {
    Node(Node),
    Text(String),
}

impl Node {
    fn new(tag: &BytesStart) -> Result<Self, quick_xml::Error> {
        let mut attrs = Vec::new();
        for attr in tag.attributes() {
            let attr = attr?;
            let value = quick_xml::escape::unescape(&attr.value)?.into_owned();
            attrs.push((attr.key.as_ref().to_string(), value));
        }
        Ok(Self {
            name: tag.name().as_ref().to_string(),
            attrs,
            kids: Vec::new(),
        })
    }

    pub fn attr(&self, name: &str) -> Option<&str> {
        let mut all = self.attrs.iter();
        all.find(|(own, _)| own == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn kids(&self) -> &[Kid] {
        &self.kids
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.kids.iter().filter_map(|kid| match kid {
            Kid::Node(node) => Some(node),
            Kid::Text(_) => None,
        })
    }

    pub fn into_nodes(self) -> impl Iterator<Item = Node> {
        self.kids.into_iter().filter_map(|kid| match kid {
            Kid::Node(node) => Some(node),
            Kid::Text(_) => None,
        })
    }

    pub fn all(&self, name: &str) -> impl Iterator<Item = &Node> {
        self.nodes().filter(move |node| node.name == name)
    }

    pub fn kid(&self, name: &str) -> Option<&Node> {
        self.all(name).next()
    }

    /// The first with this name, however deep in it.
    pub fn find(&self, name: &str) -> Option<&Node> {
        self.nodes().find_map(|node| match node.name == name {
            true => Some(node),
            false => node.find(name),
        })
    }

    /// Each with this name, however deep in it.
    pub fn each<'a>(&'a self, name: &str, f: &mut impl FnMut(&'a Node)) {
        for node in self.nodes() {
            if node.name == name {
                f(node);
            }
            node.each(name, f);
        }
    }

    /// The text that is directly in it.
    pub fn text(&self) -> String {
        let texts = self.kids.iter().filter_map(|kid| match kid {
            Kid::Text(text) => Some(text.as_str()),
            Kid::Node(_) => None,
        });
        texts.collect()
    }
}

pub fn parse(xml: &str) -> Result<Node, String> {
    read(xml)
        .map_err(|err| err.to_string())?
        .ok_or_else(|| "it has no end".into())
}

fn read(xml: &str) -> Result<Option<Node>, quick_xml::Error> {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<Node> = Vec::new();
    fn put(open: &mut [Node], text: &str) {
        let Some(node) = open.last_mut() else { return };
        match node.kids.last_mut() {
            Some(Kid::Text(all)) => all.push_str(text),
            _ => node.kids.push(Kid::Text(text.into())),
        }
    }
    loop {
        let done = match reader.read_event()? {
            Event::Eof => return Ok(None),
            Event::Start(tag) => {
                if open.len() > DEEP {
                    return Ok(None);
                }
                open.push(Node::new(&tag)?);
                continue;
            }
            Event::Empty(tag) => Node::new(&tag)?,
            Event::End(_) => match open.pop() {
                Some(node) => node,
                None => return Ok(None),
            },
            Event::Text(text) => {
                put(&mut open, &text);
                continue;
            }
            Event::CData(text) => {
                put(&mut open, &text);
                continue;
            }
            Event::GeneralRef(name) => {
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
                let mut bytes = [0; 4];
                if let Some(letter) = letter {
                    put(&mut open, letter.encode_utf8(&mut bytes));
                }
                continue;
            }
            _ => continue,
        };
        match open.last_mut() {
            Some(parent) => parent.kids.push(Kid::Node(done)),
            None => return Ok(Some(done)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_read() {
        let tree = parse("<?xml version=\"1.0\"?><a b=\"1 &amp; 2\"><c>x &lt; <d/>y</c><c/></a>");
        let tree = tree.unwrap();
        assert_eq!(tree.attr("b"), Some("1 & 2"));
        assert_eq!(tree.all("c").count(), 2);
        assert_eq!(tree.kid("c").unwrap().text(), "x < y");
        assert!(tree.find("d").is_some() && tree.kid("d").is_none());
        assert!(parse("<a><b></a>").is_err());
        assert!(parse(&"<a>".repeat(5000)).is_err());
    }
}
