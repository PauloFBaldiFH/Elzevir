// SPDX-License-Identifier: GPL-3.0-or-later
//! The `layout_xml` document of a Koha card layout, read as a small tree.
//!
//! Koha writes it with `XML::Simple`'s `XMLout` and reads it back with `XMLin`, so the
//! document is plain: a root element whose scalars are attributes, one element per nested
//! hash, and the text lines as elements with only content. The reader keeps elements,
//! attributes and text, refuses a DTD, and stops at a depth and an element count far past
//! what Koha's editor writes (3 texts, 2 images).

use quick_xml::XmlVersion;
use quick_xml::events::{BytesRef, BytesStart, Event};

/// The deepest element read: Koha's documents are three deep.
const MAX_DEPTH: usize = 8;
/// The most elements read: Koha's editor writes at most 10.
const MAX_NODES: usize = 200;

/// One element: its name, attributes in document order, text and child elements.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Node {
    /// The element's name.
    pub(super) name: String,
    /// Its attributes, as written.
    pub(super) attributes: Vec<(String, String)>,
    /// Its text, with character and entity references resolved.
    pub(super) text: String,
    /// Its child elements, in order.
    pub(super) children: Vec<Self>,
}

impl Node {
    /// The value of attribute `name`, if any.
    pub(super) fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(each, _)| each == name)
            .map(|(_, value)| value.as_str())
    }

    /// The first child element called `name`, if any.
    pub(super) fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|child| child.name == name)
    }

    /// The child elements called `name`, in order.
    pub(super) fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a Self> {
        self.children.iter().filter(move |child| child.name == name)
    }
}

fn element(start: &BytesStart<'_>) -> Option<Node> {
    let name = std::str::from_utf8(start.name().as_ref()).ok()?.to_owned();
    let mut attributes = Vec::new();
    for attribute in start.attributes() {
        let attribute = attribute.ok()?;
        let key = std::str::from_utf8(attribute.key.as_ref()).ok()?.to_owned();
        let value = attribute
            .normalized_value(XmlVersion::Explicit1_0)
            .ok()?
            .into_owned();
        attributes.push((key, value));
    }
    Some(Node {
        name,
        attributes,
        ..Node::default()
    })
}

fn reference(reference: &BytesRef<'_>) -> Option<String> {
    if let Some(character) = reference.resolve_char_ref().ok()? {
        return Some(character.to_string());
    }
    quick_xml::escape::resolve_xml_entity(&reference.decode().ok()?).map(str::to_owned)
}

/// Closes the innermost open element into its parent, or into `root`; `None` when no
/// element is open.
fn close(open: &mut Vec<Node>, root: &mut Option<Node>) -> Option<()> {
    let node = open.pop()?;
    match open.last_mut() {
        Some(parent) => parent.children.push(node),
        None => *root = Some(node),
    }
    Some(())
}

/// The document's root element; `None` when it is not well-formed XML, has a DTD, an
/// entity other than XML's five, or passes the limits.
pub(super) fn parse(document: &str) -> Option<Node> {
    let mut reader = quick_xml::Reader::from_str(document);
    let mut open: Vec<Node> = Vec::new();
    let mut nodes = 0_usize;
    let mut root = None;
    loop {
        let event = reader.read_event().ok()?;
        let opened = match &event {
            Event::Start(start) | Event::Empty(start) => Some(element(start)?),
            _ => None,
        };
        if let Some(node) = opened {
            nodes += 1;
            if root.is_some() || nodes > MAX_NODES || open.len() >= MAX_DEPTH {
                return None;
            }
            open.push(node);
            if matches!(event, Event::Empty(_)) {
                close(&mut open, &mut root)?;
            }
            continue;
        }
        match event {
            Event::End(_) => close(&mut open, &mut root)?,
            Event::Text(text) => {
                let text = text.decode().ok()?;
                match open.last_mut() {
                    Some(node) => node.text.push_str(&text),
                    // `XMLout` ends the document with a line break.
                    None if text.trim().is_empty() => {}
                    None => return None,
                }
            }
            Event::CData(text) => open.last_mut()?.text.push_str(&text.decode().ok()?),
            Event::GeneralRef(found) => open.last_mut()?.text.push_str(&reference(&found)?),
            Event::DocType(_) => return None,
            Event::Eof => return if open.is_empty() { root } else { None },
            // Declarations, comments and processing instructions carry nothing Koha reads.
            _ => {}
        }
    }
}
