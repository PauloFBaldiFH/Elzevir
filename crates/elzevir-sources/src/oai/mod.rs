// SPDX-License-Identifier: GPL-3.0-or-later
//! The OAI-PMH 2.0 client (docs/specs/catalog/oai-harvesting.md, section 1): one
//! `ListRecords` page at a time, over the same transport as every other source.
//!
//! Koha: `Koha::OAI::Client::Harvester`, over `HTTP::OAI::Harvester`.

use std::time::Duration;

use elzevir_app::import::harvest::dublin_core::Element;
use elzevir_app::import::harvest::{Content, HarvestRequest, Page, PageError, Repository, Sent};
use quick_xml::events::{BytesRef, BytesStart, Event};
use quick_xml::reader::NsReader;

use crate::response::{marc_record, position};
use crate::{HttpAnswer, Transport, cql};

/// The time one page has.
const TIME_LIMIT: Duration = Duration::from_mins(1);
/// The longest `Retry-After` obeyed.
const MOST_WAIT: Duration = Duration::from_mins(2);
/// The wait when the repository is busy and does not say for how long.
const DEFAULT_WAIT: Duration = Duration::from_secs(10);
/// How many times a busy repository is asked again for one page.
const MOST_RETRIES: u32 = 3;
/// Most characters kept of what the repository says of an error.
const MAX_MESSAGE_CHARS: usize = 300;

/// A repository asked over `transport`; `wait` is how the time it asks for passes.
#[derive(Debug, Clone)]
pub struct OaiRepository<T, W> {
    transport: T,
    wait: W,
    own_network: bool,
}

impl<T: Transport, W: Fn(Duration)> OaiRepository<T, W> {
    /// A repository asked over `transport`, at public addresses alone.
    pub const fn new(transport: T, wait: W) -> Self {
        Self {
            transport,
            wait,
            own_network: false,
        }
    }

    /// The same, which may also be inside the library's own network (item 9).
    #[must_use]
    pub fn in_own_network(mut self, own_network: bool) -> Self {
        self.own_network = own_network;
        self
    }

    /// The answer of the repository, asked again while it is busy (item 7).
    fn answer(&self, url: &str) -> Result<HttpAnswer, PageError> {
        let mut retries = 0;
        loop {
            let answer = if self.own_network {
                self.transport.get(url, None, true, TIME_LIMIT)
            } else {
                self.transport
                    .get_as(url, "text/xml, application/xml", TIME_LIMIT)
            }
            .map_err(|error| PageError::NoResponse(error.to_string()))?;
            let wait = answer.retry_after.unwrap_or(DEFAULT_WAIT);
            if !matches!(answer.status, 429 | 503) || retries == MOST_RETRIES || wait > MOST_WAIT {
                return Ok(answer);
            }
            retries += 1;
            (self.wait)(wait);
        }
    }
}

impl<T: Transport, W: Fn(Duration)> Repository for OaiRepository<T, W> {
    fn page(&self, request: &HarvestRequest, token: Option<&str>) -> Result<Page, PageError> {
        let query: Vec<String> = request
            .arguments(token)
            .iter()
            .map(|(name, value)| format!("{name}={}", cql::encode(value)))
            .collect();
        let answer = self.answer(&format!("{}?{}", request.address(), query.join("&")))?;
        if !(200..300).contains(&answer.status) {
            return Err(PageError::Status(answer.status));
        }
        read_page(&answer.body)
    }
}

/// Reads one answer to `ListRecords`.
fn read_page(body: &[u8]) -> Result<Page, PageError> {
    let mut reader = NsReader::from_reader(body);
    let mut path: Vec<Vec<u8>> = Vec::new();
    let mut reading = Reading::default();
    loop {
        let start = position(&reader);
        match reader.read_event().map_err(|_| PageError::NotOai)? {
            Event::Start(element) => {
                let local = element.local_name().as_ref().to_vec();
                if local == b"record" && path.iter().any(|name| name == b"metadata") {
                    reader
                        .read_to_end(element.name())
                        .map_err(|_| PageError::NotOai)?;
                    let slice = body
                        .get(start..position(&reader))
                        .ok_or(PageError::NotOai)?;
                    let prefix = element.name().prefix();
                    reading.marc(slice, prefix.as_ref().map(AsRef::as_ref));
                    continue;
                }
                reading.open(&local, &element, &path);
                path.push(local);
            }
            Event::Empty(element) => {
                let local = element.local_name().as_ref().to_vec();
                reading.open(&local, &element, &path);
                reading.close(&local, &path);
            }
            Event::End(_) => {
                if let Some(name) = path.pop() {
                    reading.close(&name, &path);
                }
            }
            Event::Text(text) => {
                reading
                    .text
                    .push_str(&text.decode().map_err(|_| PageError::NotOai)?);
            }
            Event::CData(text) => {
                reading
                    .text
                    .push_str(&text.decode().map_err(|_| PageError::NotOai)?);
            }
            Event::GeneralRef(reference) => reading.reference(&reference),
            Event::Eof if path.is_empty() => break,
            // A body cut in the middle is not a page, and nobody sends a DTD.
            Event::Eof | Event::DocType(_) => return Err(PageError::NotOai),
            _ => {}
        }
    }
    reading.finish()
}

#[derive(Default)]
struct Reading {
    is_oai: bool,
    page: Page,
    /// The record being read.
    record: Option<Sent>,
    /// The code of the error being read.
    code: String,
    error: Option<(String, String)>,
    text: String,
}

impl Reading {
    fn open(&mut self, name: &[u8], element: &BytesStart<'_>, parents: &[Vec<u8>]) {
        // An element inside one of Dublin Core adds to its text.
        if within_dublin_core(parents).is_none_or(|depth| depth == 0) {
            self.text.clear();
        }
        match name {
            b"OAI-PMH" if parents.is_empty() => self.is_oai = true,
            b"record" if is_last(parents, b"ListRecords") => {
                self.record = Some(Sent {
                    identifier: None,
                    deleted: false,
                    content: Content::Unknown,
                });
            }
            b"header" if is_last(parents, b"record") => {
                if let Some(record) = &mut self.record {
                    record.deleted = attribute(element, "status").is_some_and(|s| s == "deleted");
                }
            }
            b"dc" if is_last(parents, b"metadata") => {
                if let Some(record) = &mut self.record {
                    record.content = Content::DublinCore(Vec::new());
                }
            }
            b"error" if is_last(parents, b"OAI-PMH") => {
                self.code = attribute(element, "code").unwrap_or_default();
            }
            _ => {}
        }
    }

    fn close(&mut self, name: &[u8], parents: &[Vec<u8>]) {
        if let Some(depth) = within_dublin_core(parents) {
            if depth == 0
                && let Some(Sent {
                    content: Content::DublinCore(elements),
                    ..
                }) = &mut self.record
            {
                elements.push(Element {
                    name: String::from_utf8_lossy(name).into_owned(),
                    text: self.text.trim().to_owned(),
                });
                self.text.clear();
            }
            return;
        }
        let text = self.text.trim();
        match name {
            b"identifier" if is_last(parents, b"header") => {
                if let Some(record) = &mut self.record {
                    record.identifier = Some(text.to_owned());
                }
            }
            b"record" if is_last(parents, b"ListRecords") => {
                self.page.records.extend(self.record.take());
            }
            b"resumptionToken" if is_last(parents, b"ListRecords") => {
                self.page.token = (!text.is_empty()).then(|| text.to_owned());
            }
            b"error" if is_last(parents, b"OAI-PMH") && self.error.is_none() => {
                let message = text.chars().take(MAX_MESSAGE_CHARS).collect();
                self.error = Some((std::mem::take(&mut self.code), message));
            }
            _ => {}
        }
        self.text.clear();
    }

    fn marc(&mut self, slice: &[u8], prefix: Option<&[u8]>) {
        if let Some(record) = &mut self.record
            && let Some(marc) = marc_record(slice, prefix)
        {
            record.content = Content::Marc(marc);
        }
    }

    fn reference(&mut self, reference: &BytesRef<'_>) {
        if let Ok(Some(character)) = reference.resolve_char_ref() {
            self.text.push(character);
        } else if let Some(value) = reference
            .decode()
            .ok()
            .and_then(|name| quick_xml::escape::resolve_xml_entity(&name))
        {
            self.text.push_str(value);
        }
    }

    fn finish(self) -> Result<Page, PageError> {
        if !self.is_oai {
            return Err(PageError::NotOai);
        }
        match self.error {
            // Nothing changed since the day asked for (item 6).
            Some((code, _)) if code == "noRecordsMatch" => Ok(Page::default()),
            Some((code, message)) => Err(PageError::Refused { code, message }),
            None => Ok(self.page),
        }
    }
}

fn is_last(path: &[Vec<u8>], name: &[u8]) -> bool {
    path.last().is_some_and(|last| last == name)
}

/// How many elements stand between the `dc` of a record and what `path` holds; `None`
/// outside of it.
fn within_dublin_core(path: &[Vec<u8>]) -> Option<usize> {
    let metadata = path.iter().position(|name| name == b"metadata")?;
    (path.get(metadata + 1)? == b"dc").then(|| path.len() - metadata - 2)
}

fn attribute(element: &BytesStart<'_>, name: &str) -> Option<String> {
    let attribute = element.try_get_attribute(name).ok()??;
    Some(String::from_utf8_lossy(&attribute.value).into_owned())
}

#[cfg(test)]
mod tests;
