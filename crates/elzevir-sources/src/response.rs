// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading a searchRetrieve response: the total, the records and the diagnostics (spec items
//! 13 to 14b). Names are matched by local name, so SRU 1.2 and 2.0 read alike; only a MARC
//! record must carry a namespace of its layout, or none at all, and a BIBFRAME one those of
//! RDF and BIBFRAME (docs/specs/catalog/copy-cataloging.md, item 32).

use elzevir_app::drafts::DRAFTS_PER_PAGE;
use elzevir_app::rdf::{BF, RDF};
use elzevir_marc::{MARC21_SLIM, MARCXCHANGE, MarcXmlReader, Record, XmlLimits};
use quick_xml::events::{BytesStart, Event};
use quick_xml::name::{PrefixDeclaration, ResolveResult};
use quick_xml::reader::NsReader;

/// Largest response body read.
pub const MAX_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
/// The diagnostics of a query whose index the server does not have: its context set, itself,
/// or the two together.
const UNKNOWN_INDEX: [&str; 3] = [
    "info:srw/diagnostic/1/15",
    "info:srw/diagnostic/1/16",
    "info:srw/diagnostic/1/18",
];
/// Most characters of a diagnostic kept.
const MAX_DIAGNOSTIC_CHARS: usize = 300;

/// A record as the response carries it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SentRecord {
    /// A MARC21 or UNIMARC record.
    Marc(Record),
    /// An RDF/XML document of its own, not read yet.
    Rdf(Vec<u8>),
}

/// What a response says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedResponse {
    /// The server's total, the records read and how many were left out.
    Records {
        /// `numberOfRecords`.
        total: u64,
        /// Readable MARC21 or UNIMARC records and RDF documents, at most one page.
        records: Vec<SentRecord>,
        /// Records that were not valid MARC, or beyond one page.
        skipped: u32,
    },
    /// The server's diagnostic.
    Diagnostic {
        /// Its message and details.
        message: String,
        /// Whether it is that the server does not have an index it was asked for.
        unknown_index: bool,
    },
}

/// Why a response cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ResponseError {
    /// Longer than [`MAX_RESPONSE_BYTES`].
    #[error("response too large")]
    TooLarge,
    /// Not well-formed XML, or with a DTD.
    #[error("unreadable SRU response")]
    Unreadable,
    /// No `numberOfRecords` and no diagnostic.
    #[error("not an SRU searchRetrieve response")]
    NotSru,
}

#[derive(Default)]
struct Reading {
    total: Option<u64>,
    records: Vec<SentRecord>,
    skipped: u32,
    /// The RDF of the `recordData` being read, without its end.
    rdf: Option<Vec<u8>>,
    diagnostic: Vec<String>,
    unknown_index: bool,
    text: String,
}

/// Reads a searchRetrieve response.
///
/// # Errors
///
/// When the body is too large, not XML, or not an SRU response.
pub fn parse(body: &[u8]) -> Result<ParsedResponse, ResponseError> {
    if body.len() > MAX_RESPONSE_BYTES {
        return Err(ResponseError::TooLarge);
    }
    let mut reader = NsReader::from_reader(body);
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut reading = Reading::default();
    loop {
        let start = position(&reader);
        let (namespace, event) = reader
            .read_resolved_event()
            .map_err(|_| ResponseError::Unreadable)?;
        match event {
            Event::Start(element) => {
                let local = element.local_name().as_ref().to_vec();
                if local == b"record" && is_marc(&namespace, &path) {
                    reader
                        .read_to_end(element.name())
                        .map_err(|_| ResponseError::Unreadable)?;
                    let prefix = element
                        .name()
                        .prefix()
                        .map(|prefix| prefix.as_ref().to_vec());
                    let end = position(&reader);
                    let slice = body.get(start..end).ok_or(ResponseError::Unreadable)?;
                    reading.record(slice, prefix.as_deref());
                    continue;
                }
                if let Some(space) = rdf_space(&namespace, &path) {
                    if reading.rdf.is_none() {
                        reading.rdf = Some(rdf_start(&reader, &element));
                    }
                    let inner = reader
                        .read_to_end(element.name())
                        .map_err(|_| ResponseError::Unreadable)?;
                    // Of an `rdf:RDF` only what is in it, of anything else the whole.
                    let slice = if space == RDF && local == b"RDF" {
                        let at = |at| usize::try_from(at).unwrap_or(usize::MAX);
                        body.get(at(inner.start)..at(inner.end))
                    } else {
                        body.get(start..position(&reader))
                    };
                    let slice = slice.ok_or(ResponseError::Unreadable)?;
                    if let Some(rdf) = &mut reading.rdf {
                        rdf.extend_from_slice(slice);
                    }
                    continue;
                }
                reading.text.clear();
                path.push(local);
            }
            // A resource without content says nothing, and the record it is counts as one.
            Event::Empty(element) if rdf_space(&namespace, &path).is_some() => {
                if reading.rdf.is_none() {
                    reading.rdf = Some(rdf_start(&reader, &element));
                }
            }
            Event::End(_) => {
                if let Some(name) = path.pop() {
                    reading.close(&name, &path);
                }
            }
            Event::Text(text) => {
                let text = text.decode().map_err(|_| ResponseError::Unreadable)?;
                reading.text.push_str(&text);
            }
            Event::GeneralRef(reference) => {
                if let Ok(Some(character)) = reference.resolve_char_ref() {
                    reading.text.push(character);
                } else if let Some(value) = reference
                    .decode()
                    .ok()
                    .and_then(|name| quick_xml::escape::resolve_xml_entity(&name))
                {
                    reading.text.push_str(value);
                }
            }
            Event::DocType(_) => return Err(ResponseError::Unreadable),
            Event::Eof => break,
            _ => {}
        }
    }
    if !reading.diagnostic.is_empty() && reading.records.is_empty() {
        let message: String = reading
            .diagnostic
            .join(": ")
            .chars()
            .take(MAX_DIAGNOSTIC_CHARS)
            .collect();
        return Ok(ParsedResponse::Diagnostic {
            message,
            unknown_index: reading.unknown_index,
        });
    }
    let total = reading.total.ok_or(ResponseError::NotSru)?;
    Ok(ParsedResponse::Records {
        total,
        records: reading.records,
        skipped: reading.skipped,
    })
}

/// Whether a `record` under `path` holds MARC: by its namespace, or, as Sudoc sends it,
/// with none and directly in `recordData`.
fn is_marc(namespace: &ResolveResult<'_>, path: &[Vec<u8>]) -> bool {
    match namespace {
        ResolveResult::Bound(ns) => {
            (ns.as_ref() == MARC21_SLIM || MARCXCHANGE.contains(&ns.as_ref()))
                && path.iter().any(|name| name == b"recordData")
        }
        ResolveResult::Unbound => path.last().is_some_and(|name| name == b"recordData"),
        ResolveResult::Unknown(_) => false,
    }
}

/// The namespace of an element directly in `recordData` that is of RDF or BIBFRAME.
fn rdf_space(namespace: &ResolveResult<'_>, path: &[Vec<u8>]) -> Option<&'static str> {
    let ResolveResult::Bound(ns) = namespace else {
        return None;
    };
    [RDF, BF]
        .into_iter()
        .find(|space| ns.as_ref() == space.as_bytes())
        .filter(|_| path.last().is_some_and(|name| name == b"recordData"))
}

/// The start of an RDF document cut out of the envelope at `element`: the namespaces known
/// there are declared again, and its base address is kept.
fn rdf_start(reader: &NsReader<&[u8]>, element: &BytesStart<'_>) -> Vec<u8> {
    let mut start = format!("<{RDF_PREFIX}:RDF xmlns:{RDF_PREFIX}=\"{RDF}\"").into_bytes();
    let mut attribute = |name: &[u8], value: &[u8]| {
        start.push(b' ');
        start.extend_from_slice(name);
        start.extend_from_slice(b"=\"");
        for byte in value {
            match byte {
                b'"' => start.extend_from_slice(b"&quot;"),
                byte => start.push(*byte),
            }
        }
        start.push(b'"');
    };
    for (prefix, namespace) in reader.resolver().bindings() {
        match prefix {
            PrefixDeclaration::Default => attribute(b"xmlns", namespace.as_ref()),
            PrefixDeclaration::Named(prefix) if !matches!(prefix, b"xml" | b"xmlns") => {
                attribute(&[b"xmlns:", prefix].concat(), namespace.as_ref());
            }
            PrefixDeclaration::Named(_) => {}
        }
    }
    if let Ok(Some(base)) = element.try_get_attribute("xml:base") {
        attribute(b"xml:base", &base.value);
    }
    start.push(b'>');
    start
}

/// The prefix of the element around an RDF document, which no server uses.
const RDF_PREFIX: &str = "elzevir-rdf";

/// One MARC record, cut out of the envelope and read by the MARCXML reader with its limits.
/// The namespace may have been declared on an ancestor, so the prefix is declared again
/// around the record, as MARCXML whichever the layout's namespace was.
pub(crate) fn marc_record(slice: &[u8], prefix: Option<&[u8]>) -> Option<Record> {
    let mut xml = b"<collection xmlns=\"http://www.loc.gov/MARC21/slim\"".to_vec();
    if let Some(prefix) = prefix {
        xml.extend_from_slice(b" xmlns:");
        xml.extend_from_slice(prefix);
        xml.extend_from_slice(b"=\"http://www.loc.gov/MARC21/slim\"");
    }
    xml.push(b'>');
    xml.extend_from_slice(slice);
    xml.extend_from_slice(b"</collection>");
    let limits = XmlLimits {
        max_input_bytes: MAX_RESPONSE_BYTES,
        max_records: 1,
        // Authority servers answer with authority records; a bibliographic search
        // leaves them out when no summary can be made of them.
        authorities: true,
        marcxchange: true,
        ..XmlLimits::default()
    };
    MarcXmlReader::new(xml.as_slice(), limits)
        .next()
        .and_then(Result::ok)
}

pub(crate) fn position(reader: &NsReader<&[u8]>) -> usize {
    usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
}

impl Reading {
    fn close(&mut self, name: &[u8], parents: &[Vec<u8>]) {
        let text = self.text.trim();
        match name {
            b"numberOfRecords" => self.total = text.parse().ok(),
            b"message" | b"details"
                if parents.iter().any(|parent| parent == b"diagnostic") && !text.is_empty() =>
            {
                self.diagnostic.push(text.to_owned());
            }
            b"uri" if UNKNOWN_INDEX.contains(&text) => self.unknown_index = true,
            b"recordData" => {
                if let Some(mut rdf) = self.rdf.take() {
                    rdf.extend_from_slice(format!("</{RDF_PREFIX}:RDF>").as_bytes());
                    self.keep(Some(SentRecord::Rdf(rdf)));
                }
            }
            _ => {}
        }
        self.text.clear();
    }

    /// Keeps a record up to a page of them, and counts one that is over or unreadable.
    fn keep(&mut self, record: Option<SentRecord>) {
        let page = usize::try_from(DRAFTS_PER_PAGE).unwrap_or(usize::MAX);
        match record {
            Some(record) if self.records.len() < page => self.records.push(record),
            _ => self.skipped = self.skipped.saturating_add(1),
        }
    }

    /// One MARC record of the page.
    fn record(&mut self, slice: &[u8], prefix: Option<&[u8]>) {
        self.keep(marc_record(slice, prefix).map(SentRecord::Marc));
    }
}
