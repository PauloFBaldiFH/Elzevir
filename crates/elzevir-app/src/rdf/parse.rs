// SPDX-License-Identifier: GPL-3.0-or-later
//! Turtle and RDF/XML back into resources (bibframe-completo.md, item 28d;
//! docs/specs/catalog/copy-cataloging.md, item 32): the triples, read by a W3C-conformant
//! parser, regrouped as the trees the export writes.

use std::collections::{BTreeMap, BTreeSet};

use oxrdf::{NamedOrBlankNode, Term, Triple};
use oxrdfxml::RdfXmlParser;
use oxttl::TurtleParser;
use quick_xml::Reader;
use quick_xml::events::Event;

use super::{Node, Object, RDF};

/// Most nesting of blank nodes read; the export nests a few levels.
const MAX_DEPTH: usize = 32;
/// Most members of one list read; a name has a few elements.
const MAX_LIST: usize = 1_000;
/// Most bytes of an RDF/XML document.
pub const MAX_XML_BYTES: usize = 2 * 1024 * 1024;
/// Most elements of an RDF/XML document inside each other.
const MAX_XML_DEPTH: usize = 64;
/// Most elements of an RDF/XML document.
const MAX_XML_ELEMENTS: usize = 50_000;

/// Why a document could not be read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RdfReadError {
    /// The document is not valid Turtle or RDF/XML.
    #[error("invalid RDF: {0}")]
    Syntax(String),
    /// The document has a DTD, which could define entities that expand without bound.
    #[error("the document has a DTD")]
    Dtd,
    /// The document has too many bytes or elements.
    #[error("the document is too large")]
    TooLarge,
    /// Blank nodes or lists go deeper than any export writes, or do not form trees.
    #[error("blank nodes nested too deep or shared")]
    TooDeep,
}

/// Where an address with no host of its own is read from, in a document that says no base: a
/// name that never exists on the network (RFC 2606).
pub(super) const OWN_BASE: &str = "http://document.invalid/";

/// A resource's key: `<iri>` or `_:id`.
type Key = String;

/// The triples of one subject, in document order.
#[derive(Default)]
struct Described {
    types: Vec<String>,
    properties: Vec<(String, Term)>,
}

/// The resources of a Turtle document: each named resource with its blank nodes nested in
/// place and its lists as [`Object::List`], in the order they first appear. A named
/// resource met as a value is an [`Object::Iri`]; its description is its own node.
///
/// # Errors
///
/// [`RdfReadError`] when the document is not Turtle or its blank nodes do not form trees.
pub fn read_turtle(text: &str) -> Result<Vec<Node>, RdfReadError> {
    regrouped(
        TurtleParser::new()
            .for_slice(text.as_bytes())
            .map(|triple| triple.map_err(|e| RdfReadError::Syntax(e.to_string()))),
    )
}

/// The resources of an RDF/XML document, as [`read_turtle`] gives those of a Turtle one. The
/// document comes from another catalog, so its size is checked before it is read, and one
/// with a DTD is refused.
///
/// # Errors
///
/// [`RdfReadError`] when the document is not RDF/XML, goes over a limit, has a DTD, or its
/// blank nodes do not form trees.
pub fn read_rdf_xml(xml: &[u8]) -> Result<Vec<Node>, RdfReadError> {
    within_limits(xml)?;
    let parser = RdfXmlParser::new()
        .with_base_iri(OWN_BASE)
        .map_err(|e| RdfReadError::Syntax(e.to_string()))?;
    regrouped(
        parser
            .for_slice(xml)
            .map(|triple| triple.map_err(|e| RdfReadError::Syntax(e.to_string()))),
    )
}

/// Whether `document` is written in XML, and not in Turtle.
pub(crate) fn is_xml(document: &[u8]) -> bool {
    let start = document.strip_prefix(b"\xef\xbb\xbf").unwrap_or(document);
    // Turtle may start with an address between angle brackets, never with these.
    let start = start.trim_ascii_start();
    start.strip_prefix(b"<").is_some_and(|rest| {
        let name: Vec<u8> = rest
            .iter()
            .copied()
            .take_while(|byte| !matches!(byte, b'>' | b' ' | b'/' | b'\n' | b'\r' | b'\t'))
            .collect();
        name.starts_with(b"?") || name.starts_with(b"!") || !name.ends_with(b":")
    })
}

/// The resources of a `document` of another catalog, in RDF/XML or Turtle; `None` when it is
/// neither, or goes over a limit.
pub(crate) fn foreign_nodes(document: &[u8]) -> Option<Vec<Node>> {
    if is_xml(document) {
        return read_rdf_xml(document).ok();
    }
    if document.len() > MAX_XML_BYTES {
        return None;
    }
    read_turtle(std::str::from_utf8(document).ok()?).ok()
}

/// Reads the elements alone, to count them before anything is built from them.
fn within_limits(xml: &[u8]) -> Result<(), RdfReadError> {
    if xml.len() > MAX_XML_BYTES {
        return Err(RdfReadError::TooLarge);
    }
    let mut reader = Reader::from_reader(xml);
    let (mut depth, mut elements) = (0_usize, 0_usize);
    loop {
        match reader.read_event() {
            Ok(Event::DocType(_)) => return Err(RdfReadError::Dtd),
            Ok(Event::Start(_)) => {
                depth += 1;
                elements += 1;
            }
            Ok(Event::Empty(_)) => elements += 1,
            Ok(Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(Event::Eof) => return Ok(()),
            Ok(_) => {}
            Err(e) => return Err(RdfReadError::Syntax(e.to_string())),
        }
        if depth > MAX_XML_DEPTH {
            return Err(RdfReadError::TooDeep);
        }
        if elements > MAX_XML_ELEMENTS {
            return Err(RdfReadError::TooLarge);
        }
    }
}

/// The triples as the trees of their subjects.
fn regrouped(
    triples: impl Iterator<Item = Result<Triple, RdfReadError>>,
) -> Result<Vec<Node>, RdfReadError> {
    let mut subjects: BTreeMap<Key, Described> = BTreeMap::new();
    let mut order: Vec<Key> = Vec::new();
    let mut objects: BTreeSet<Key> = BTreeSet::new();
    for triple in triples {
        let triple = triple?;
        let subject = match &triple.subject {
            NamedOrBlankNode::NamedNode(node) => format!("<{}>", node.as_str()),
            NamedOrBlankNode::BlankNode(node) => format!("_:{}", node.as_str()),
        };
        // A blank node written in place is the value of one property only; one shared by
        // many would be read once for each, and a chain of them grows without bound.
        if let Term::BlankNode(node) = &triple.object
            && !objects.insert(format!("_:{}", node.as_str()))
        {
            return Err(RdfReadError::TooDeep);
        }
        let described = subjects.entry(subject.clone()).or_insert_with(|| {
            order.push(subject);
            Described::default()
        });
        let predicate = triple.predicate.as_str();
        match &triple.object {
            Term::NamedNode(class) if predicate == RDF_TYPE => {
                described.types.push(class.as_str().to_owned());
            }
            object => described
                .properties
                .push((predicate.to_owned(), object.clone())),
        }
    }
    let graph = Graph { subjects };
    order
        .iter()
        .filter(|key| !objects.contains(*key))
        .map(|key| graph.node(key, 0))
        .collect()
}

const RDF_TYPE: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#type";

struct Graph {
    subjects: BTreeMap<Key, Described>,
}

impl Graph {
    fn node(&self, key: &str, depth: usize) -> Result<Node, RdfReadError> {
        if depth > MAX_DEPTH {
            return Err(RdfReadError::TooDeep);
        }
        let mut node = Node {
            iri: key
                .strip_prefix('<')
                .and_then(|iri| iri.strip_suffix('>'))
                .map(str::to_owned),
            ..Node::default()
        };
        let Some(described) = self.subjects.get(key) else {
            return Ok(node);
        };
        node.types.clone_from(&described.types);
        for (predicate, object) in &described.properties {
            let value = match object {
                Term::NamedNode(iri) => Object::Iri(iri.as_str().to_owned()),
                Term::Literal(literal) => Object::Literal {
                    text: literal.value().to_owned(),
                    language: literal.language().map(str::to_owned),
                },
                Term::BlankNode(blank) => {
                    let key = format!("_:{}", blank.as_str());
                    match self.list(&key, depth + 1)? {
                        Some(members) => Object::List(members),
                        None => Object::Node(Box::new(self.node(&key, depth + 1)?)),
                    }
                }
            };
            node.properties.push((predicate.clone(), value));
        }
        Ok(node)
    }

    /// The members of the `rdf:List` that starts at `key`, or `None` when it is no list.
    fn list(&self, key: &str, depth: usize) -> Result<Option<Vec<Node>>, RdfReadError> {
        let first = format!("{RDF}first");
        let rest = format!("{RDF}rest");
        let nil = format!("{RDF}nil");
        let mut members = Vec::new();
        let mut at = key.to_owned();
        loop {
            if members.len() > MAX_LIST {
                return Err(RdfReadError::TooDeep);
            }
            let Some(cell) = self.subjects.get(&at) else {
                return Ok(None);
            };
            let value = |name: &str| {
                cell.properties
                    .iter()
                    .find(|(predicate, _)| predicate == name)
                    .map(|(_, object)| object)
            };
            let (Some(member), Some(next)) = (value(&first), value(&rest)) else {
                return Ok(None);
            };
            members.push(match member {
                Term::BlankNode(blank) => self.node(&format!("_:{}", blank.as_str()), depth + 1)?,
                Term::NamedNode(iri) => Node {
                    iri: Some(iri.as_str().to_owned()),
                    ..Node::default()
                },
                Term::Literal(_) => return Ok(None),
            });
            match next {
                Term::NamedNode(end) if end.as_str() == nil => return Ok(Some(members)),
                Term::BlankNode(blank) => at = format!("_:{}", blank.as_str()),
                _ => return Ok(None),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rdf::write_turtle;

    #[test]
    fn what_the_writer_writes_is_read_as_the_same_trees() {
        let mut agent = Node::labelled("Person", "Assis, Machado de");
        agent.iri = Some("http://viaf.example/1".to_owned());
        let mut name = Node::mads("FullNameElement");
        name.add_mads("elementValue", crate::rdf::literal("Assis"));
        let mut work = Node::blank("Work");
        work.iri = Some("http://elzevir.example/works/1".to_owned());
        work.add("agent", Object::Node(Box::new(agent.clone())));
        work.node("note", Node::labelled("Note", "Nota \"citada\"\n"));
        work.add(
            "summary",
            Object::Literal {
                text: "Resumo".to_owned(),
                language: Some("pt".to_owned()),
            },
        );
        work.add_mads("elementList", Object::List(vec![name]));
        let read = read_turtle(&write_turtle(std::slice::from_ref(&work))).unwrap();
        let mut expected = work;
        expected.properties[0].1 = Object::Iri("http://viaf.example/1".to_owned());
        assert_eq!(read, [expected, agent]);
        assert!(read_turtle("<a> <b> .").is_err());
        assert_eq!(read_turtle("").unwrap(), []);
    }

    #[test]
    fn nesting_and_lists_past_the_limits_are_refused() {
        let deep = format!(
            "<x:a> <x:p> {}<x:b>{} .",
            "[ <x:p> ".repeat(40),
            " ]".repeat(40)
        );
        assert_eq!(read_turtle(&deep), Err(RdfReadError::TooDeep));
        let endless = format!("<x:a> <x:p> _:l . _:l <{RDF}first> <x:b> ; <{RDF}rest> _:l .");
        assert_eq!(read_turtle(&endless), Err(RdfReadError::TooDeep));
        // Blank nodes that only refer to each other are no resource of their own.
        assert_eq!(read_turtle("_:a <x:p> _:b . _:b <x:p> _:a .").unwrap(), []);
        let shared = "<x:a> <x:p> _:b ; <x:q> _:b . _:b <x:p> <x:c> .";
        assert_eq!(read_turtle(shared), Err(RdfReadError::TooDeep));
    }
}
