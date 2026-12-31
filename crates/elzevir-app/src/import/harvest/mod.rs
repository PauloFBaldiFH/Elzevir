// SPDX-License-Identifier: GPL-3.0-or-later
//! Harvesting the records of another repository by OAI-PMH
//! (docs/specs/catalog/oai-harvesting.md): what is asked, what becomes of each record, and
//! the file of MARCXML that enters the import.
//!
//! Nothing here opens a connection; the [`Repository`] port does.
//!
//! Koha: `Koha::OAI::Client::Harvester`.

pub mod authorities;
pub mod dublin_core;

use std::collections::HashMap;
use std::ops::Range;
use std::time::Duration;

use elzevir_domain::catalog::MatchRule;
use elzevir_marc::{
    Field, Limits, MARCXML_COLLECTION_FOOTER, MARCXML_COLLECTION_HEADER, Record, RecordRef, Tag,
};
use jiff::civil::Date;

use super::edits::Recipe;
use crate::matching::{ItemAction, Matching, OnMatch, OnNoMatch};
use crate::record_address::{AddressProblem, RecordAddress};
use dublin_core::Element;

/// Most records of one harvest.
pub const MAX_RECORDS: usize = 100_000;
/// Most pages of one harvest.
pub const MAX_PAGES: usize = 10_000;
/// Most bytes of MARCXML one harvest keeps.
pub const MAX_BYTES: usize = 256 * 1024 * 1024;
/// The wait between two pages.
pub const PAUSE: Duration = Duration::from_secs(1);
/// Most characters of a set, a format or a token.
const MAX_ARGUMENT_CHARS: usize = 4_000;

/// What is asked of a repository (item 1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HarvestRequest {
    address: RecordAddress,
    format: String,
    set: Option<String>,
    from: Option<Date>,
}

/// Why a request cannot be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RequestProblem {
    /// Not a web address.
    #[error(transparent)]
    Address(#[from] AddressProblem),
    /// The address has a query or a fragment, which the requests write themselves.
    #[error("the address of a repository has no \"?\" and no \"#\"")]
    Query,
    /// The format is empty or not a name.
    #[error("the format is a name without spaces, such as marcxml or oai_dc")]
    Format,
    /// The set is empty or not a name.
    #[error("the set is a name without spaces")]
    Set,
}

impl HarvestRequest {
    /// The request for the records of `set`, or of the whole repository, in `format`,
    /// changed since `from`.
    ///
    /// # Errors
    ///
    /// [`RequestProblem`] when one of them cannot be asked.
    pub fn new(
        address: &str,
        format: &str,
        set: Option<&str>,
        from: Option<Date>,
    ) -> Result<Self, RequestProblem> {
        let address = RecordAddress::new(address)?;
        if address.as_str().contains(['?', '#']) {
            return Err(RequestProblem::Query);
        }
        let format = argument(format).ok_or(RequestProblem::Format)?;
        let set = set
            .map(|set| argument(set).ok_or(RequestProblem::Set))
            .transpose()?;
        Ok(Self {
            address,
            format,
            set,
            from,
        })
    }

    /// The host the records come from.
    #[must_use]
    pub fn host(&self) -> String {
        self.address.host().to_lowercase()
    }

    /// The address without the arguments.
    #[must_use]
    pub fn address(&self) -> &str {
        self.address.as_str()
    }

    /// The arguments of the first page, or of the one `token` continues, not encoded. A
    /// token goes alone, as the protocol asks.
    #[must_use]
    pub fn arguments(&self, token: Option<&str>) -> Vec<(&'static str, String)> {
        let mut arguments = vec![("verb", "ListRecords".to_owned())];
        if let Some(token) = token {
            arguments.push(("resumptionToken", token.to_owned()));
            return arguments;
        }
        arguments.push(("metadataPrefix", self.format.clone()));
        if let Some(set) = &self.set {
            arguments.push(("set", set.clone()));
        }
        if let Some(from) = self.from {
            arguments.push(("from", from.to_string()));
        }
        arguments
    }
}

fn argument(text: &str) -> Option<String> {
    let text = text.trim();
    let is_name = |c: char| !c.is_whitespace() && !c.is_control();
    (!text.is_empty() && text.chars().count() <= MAX_ARGUMENT_CHARS && text.chars().all(is_name))
        .then(|| text.to_owned())
}

/// What the `metadata` of a record holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Content {
    /// A MARC21 or UNIMARC record.
    Marc(Record),
    /// The elements of simple Dublin Core.
    DublinCore(Vec<Element>),
    /// Neither, or MARC beyond the limits of a record.
    Unknown,
}

/// One record of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sent {
    /// The identifier of its header.
    pub identifier: Option<String>,
    /// Whether the repository says it deleted the record.
    pub deleted: bool,
    /// What came with it.
    pub content: Content,
}

/// One page of a repository.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    /// Its records, in order.
    pub records: Vec<Sent>,
    /// What asks for the next page; `None` on the last.
    pub token: Option<String>,
}

/// Why a page did not come.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageError {
    /// The repository refused the request, with its code and words.
    #[error("the repository answered {code}: {message}")]
    Refused {
        /// Such as `badArgument`.
        code: String,
        /// Its own words.
        message: String,
    },
    /// An HTTP status that is not a success.
    #[error("the repository answered with the HTTP status {0}")]
    Status(u16),
    /// What came is not an OAI-PMH answer.
    #[error("the address did not answer with OAI-PMH")]
    NotOai,
    /// Nothing usable came in time.
    #[error("the repository did not answer: {0}")]
    NoResponse(String),
}

/// A repository to ask, one page at a time.
pub trait Repository {
    /// The page `token` continues, or the first one.
    ///
    /// # Errors
    ///
    /// [`PageError`] when it did not come. No record at all is an empty page.
    fn page(&self, request: &HarvestRequest, token: Option<&str>) -> Result<Page, PageError>;
}

/// A limit of one harvest (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Limit {
    /// [`MAX_RECORDS`].
    Records,
    /// [`MAX_PAGES`].
    Pages,
    /// [`MAX_BYTES`].
    Bytes,
}

/// Why a harvest stopped. It keeps nothing (item 8).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HarvestError {
    /// A page did not come.
    #[error("page {page} did not come: {source}")]
    Page {
        /// Its number, from 1.
        page: usize,
        /// Why.
        source: PageError,
    },
    /// A token that was used already, so the harvest would never end.
    #[error("the repository sent page {page} pointing to one that was read already")]
    Loop {
        /// The number of the page, from 1.
        page: usize,
    },
    /// More than one harvest takes.
    #[error(
        "the harvest is larger than one import takes ({0:?}); ask for one set, or for a later first day"
    )]
    TooLarge(Limit),
    /// Whoever follows it said to stop.
    #[error("the harvest was stopped")]
    Stopped,
}

/// Who follows a harvest while it goes on.
pub trait Follower {
    /// Hears that `pages` came, with `records` in them, and waits before the next is asked
    /// for. `false` stops the harvest.
    fn next(&mut self, pages: usize, records: usize) -> bool;

    /// Whether the catalog has `record` as it came, so that it does not come again
    /// (item 16).
    fn has(&mut self, record: &Record) -> bool;
}

/// Follows a harvest that takes every record, calling the function between two pages.
#[derive(Debug)]
pub struct Every<F>(pub F);

impl<F: FnMut()> Follower for Every<F> {
    fn next(&mut self, _: usize, _: usize) -> bool {
        (self.0)();
        true
    }

    fn has(&mut self, _: &Record) -> bool {
        false
    }
}

/// Why a record did not enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeftOut {
    /// The repository deleted it.
    Deleted,
    /// Its content is neither MARC nor Dublin Core, or passes the limits of a record.
    Unknown,
    /// Dublin Core without a title.
    NoTitle,
    /// Its text cannot be written as UTF-8.
    NotText,
    /// Not an authority record of MARC21 that can enter (item 18d).
    NotAuthority,
    /// Another record of the same harvest has its number.
    SameNumber,
    /// It leads to an authority that neither came nor is here.
    Unresolved,
}

/// How a harvested batch starts (item 5): the number of the repository finds the record it
/// brought before, what arrives takes its place, and the copies of the other library do
/// not enter. The operator reviews it and may change it.
#[must_use]
pub fn first_recipe() -> Recipe {
    Recipe {
        matching: Some(Matching {
            rule: MatchRule::ControlNumber,
            on_match: OnMatch::Replace,
            on_no_match: OnNoMatch::CreateNew,
            items: ItemAction::Ignore,
        }),
        ..Recipe::default()
    }
}

/// What a harvest brought.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Harvested {
    /// A MARCXML collection with the records; empty when there is none.
    pub marcxml: String,
    /// How many records it has.
    pub brought: usize,
    /// The records that did not enter, by identifier, in order.
    pub left_out: Vec<(String, LeftOut)>,
    /// Records without an identifier.
    pub unidentified: usize,
    /// Earlier copies of records that came again.
    pub repeated: usize,
    /// Where each record is in `marcxml`, by identifier, in order.
    pub places: Vec<(String, Range<usize>)>,
    /// The authorities that changed there and stay here as they are (item 18e).
    pub changed: Vec<ChangedThere>,
    /// How many pages came.
    pub pages: usize,
    /// Records the follower had already.
    pub unchanged: usize,
    /// The number of each record that came, new or not: its identifier, its `001` and its
    /// `003`.
    pub numbers: Vec<Numbered>,
}

/// The number of a record that came.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Numbered {
    /// Its identifier in the repository.
    pub identifier: String,
    /// Its `001`.
    pub number: String,
    /// Its `003`.
    pub agency: String,
}

/// An authority of this library that the repository changed.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ChangedThere {
    /// Which one.
    #[serde(flatten)]
    pub numbered: Numbered,
    /// Its heading there now.
    pub heading: String,
    /// The fingerprint of what it says now, to know a further change from the same one.
    pub said: String,
}

/// Asks `repository` for everything `request` names, telling `follower` of each page.
///
/// Koha: `Koha::OAI::Client::Harvester::start`.
///
/// # Errors
///
/// [`HarvestError`]; then nothing of what came is kept.
pub fn harvest<R: Repository + ?Sized>(
    repository: &R,
    request: &HarvestRequest,
    follower: &mut impl Follower,
) -> Result<Harvested, HarvestError> {
    let mut gathering = Gathering::new(request.host());
    let mut asked: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut token: Option<String> = None;
    for page in 1..=MAX_PAGES {
        let answer = repository
            .page(request, token.as_deref())
            .map_err(|source| HarvestError::Page { page, source })?;
        gathering.pages = page;
        for sent in answer.records {
            gathering.take(sent, follower)?;
        }
        let Some(next) = answer.token else {
            return Ok(gathering.finish());
        };
        if !asked.insert(next.clone()) {
            return Err(HarvestError::Loop { page });
        }
        token = Some(next);
        if !follower.next(page, gathering.kept.len()) {
            return Err(HarvestError::Stopped);
        }
    }
    Err(HarvestError::TooLarge(Limit::Pages))
}

/// What came of one record.
enum Came {
    /// The record, for the batch.
    New(String, Option<Numbered>),
    /// One the catalog has as it came.
    Known(Option<Numbered>),
    /// None.
    Out(LeftOut),
}

impl Came {
    fn len(&self) -> usize {
        match self {
            Self::New(record, _) => record.len(),
            Self::Known(_) | Self::Out(_) => 0,
        }
    }
}

/// The records as they come, the last of each identifier.
struct Gathering {
    host: String,
    /// In the order they first came.
    kept: Vec<(String, Came)>,
    places: HashMap<String, usize>,
    bytes: usize,
    unidentified: usize,
    repeated: usize,
    pages: usize,
}

impl Gathering {
    fn new(host: String) -> Self {
        Self {
            host,
            kept: Vec::new(),
            places: HashMap::new(),
            bytes: 0,
            unidentified: 0,
            repeated: 0,
            pages: 0,
        }
    }

    fn take(&mut self, sent: Sent, follower: &mut impl Follower) -> Result<(), HarvestError> {
        let identifier = sent
            .identifier
            .as_deref()
            .map(str::trim)
            .unwrap_or_default();
        if identifier.is_empty() {
            self.unidentified += 1;
            return Ok(());
        }
        let outcome = if sent.deleted {
            Came::Out(LeftOut::Deleted)
        } else {
            self.read(sent.content, identifier, follower)
                .unwrap_or_else(Came::Out)
        };
        self.bytes += outcome.len();
        if let Some((_, earlier)) = self
            .places
            .get(identifier)
            .and_then(|place| self.kept.get_mut(*place))
        {
            self.repeated += 1;
            self.bytes -= earlier.len();
            *earlier = outcome;
        } else {
            self.places.insert(identifier.to_owned(), self.kept.len());
            self.kept.push((identifier.to_owned(), outcome));
        }
        if self.kept.len() > MAX_RECORDS {
            return Err(HarvestError::TooLarge(Limit::Records));
        }
        if self.bytes > MAX_BYTES {
            return Err(HarvestError::TooLarge(Limit::Bytes));
        }
        Ok(())
    }

    /// The record as one `<record>` of the collection, unless `follower` has it.
    fn read(
        &self,
        content: Content,
        identifier: &str,
        follower: &mut impl Follower,
    ) -> Result<Came, LeftOut> {
        let mut record = match content {
            Content::Marc(record) => record,
            Content::DublinCore(elements) => {
                dublin_core::marc21(&elements).ok_or(LeftOut::NoTitle)?
            }
            Content::Unknown => return Err(LeftOut::Unknown),
        };
        let unimarc = crate::unimarc::recognizes(&record);
        self.identify(&mut record, identifier, unimarc);
        let numbered = numbered(&record, identifier);
        if follower.has(&record) {
            return Ok(Came::Known(numbered));
        }
        let mut xml = String::new();
        let written = if unimarc {
            // XML is always text, whatever set the record was made in.
            crate::unimarc::declare_utf8(&mut record);
            record.write_unimarc_xml_collection_record(&mut xml)
        } else {
            record.leader[9] = b'a';
            record.write_marcxml_collection_record(&mut xml)
        };
        written.map_err(|_| LeftOut::NotText)?;
        Ok(Came::New(xml, numbered))
    }

    /// Gives a record without a number the one of the repository, and a number without an
    /// agency the host it came from (item 4), so that the next harvest finds it again.
    /// UNIMARC has no field that says whose the number is.
    fn identify(&self, record: &mut Record, identifier: &str, unimarc: bool) {
        let numbered = fill(record, *b"001", identifier);
        if unimarc {
            return;
        }
        if numbered {
            // The agency of a number that was not there says nothing.
            record
                .fields
                .retain(|field| field.tag().as_bytes() != b"003");
        }
        fill(record, *b"003", &self.host);
    }

    fn finish(self) -> Harvested {
        let mut harvested = Harvested {
            unidentified: self.unidentified,
            repeated: self.repeated,
            pages: self.pages,
            ..Harvested::default()
        };
        let mut xml = MARCXML_COLLECTION_HEADER.to_owned();
        for (identifier, outcome) in self.kept {
            match outcome {
                Came::New(record, numbered) => {
                    harvested.brought += 1;
                    let start = xml.len();
                    xml.push_str(&record);
                    harvested.places.push((identifier, start..xml.len()));
                    harvested.numbers.extend(numbered);
                }
                Came::Known(numbered) => {
                    harvested.unchanged += 1;
                    harvested.numbers.extend(numbered);
                }
                Came::Out(reason) => harvested.left_out.push((identifier, reason)),
            }
        }
        if harvested.brought > 0 {
            xml.push_str(MARCXML_COLLECTION_FOOTER);
            harvested.marcxml = xml;
        }
        harvested
    }
}

/// The number of `record` and whose it is; none when it does not say one of them.
#[must_use]
pub fn numbered(record: &Record, identifier: &str) -> Option<Numbered> {
    let said = |tag: &[u8; 3]| {
        record.fields.iter().find_map(|field| match field {
            Field::Control { tag: of, value } if of.as_bytes() == tag => {
                let value = String::from_utf8_lossy(value).trim().to_owned();
                (!value.is_empty()).then_some(value)
            }
            _ => None,
        })
    };
    Some(Numbered {
        identifier: identifier.to_owned(),
        number: said(b"001")?,
        agency: said(b"003")?,
    })
}

/// Whether `stored`, a record of the catalog as it came, in ISO 2709, says what `record`
/// says.
#[must_use]
pub fn same(stored: &[u8], record: &Record) -> bool {
    let Ok(stored) = RecordRef::parse(stored, &Limits::default()) else {
        return false;
    };
    let stored = Record::from_ref(&stored);
    // The writer fills in the lengths and the constants, and everything stored is UTF-8.
    let said = |leader: &[u8; 24]| {
        (
            leader.get(5..9).map(<[u8]>::to_vec),
            leader.get(17..20).map(<[u8]>::to_vec),
        )
    };
    said(&stored.leader) == said(&record.leader) && stored.fields == record.fields
}

/// Puts `value` in the control field `tag` of a record that has none, or a blank one, and
/// says whether it did.
fn fill(record: &mut Record, tag: [u8; 3], value: &str) -> bool {
    let is_tag = |field: &Field| *field.tag().as_bytes() == tag;
    let filled = record.fields.iter().any(|field| {
        is_tag(field)
            && matches!(field, Field::Control { value, .. } if !value.trim_ascii().is_empty())
    });
    if filled {
        return false;
    }
    record.fields.retain(|field| !is_tag(field));
    let place = record
        .fields
        .iter()
        .position(|field| *field.tag().as_bytes() > tag)
        .unwrap_or(record.fields.len());
    let field = Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    record.fields.insert(place, field);
    true
}

#[cfg(test)]
mod tests;
