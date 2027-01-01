// SPDX-License-Identifier: GPL-3.0-or-later
//! Draft sources: other catalogues a cataloguer copies a record from (interface §17.1,
//! docs/specs/catalog/draft-sources.md). A draft lives only in the answer; nothing
//! is stored until it is approved.

use elzevir_domain::catalog::IdentifierKind;
use elzevir_marc::{Field, NoteBlock, Record, WriteError};
use jiff::Timestamp;

use crate::basic_records::{BasicAnswers, BasicIsbn};
use crate::catalog::{NewRecord, OriginalRecord, RecordItems};
use crate::marc_mapping::{MappingError, marc_to_bibframe};
use crate::rdf::ForeignRecord;
use crate::record_address::{AtAddress, RecordAddress};
use crate::source_search::{AskedServer, Listener, NoAnswer, Stop, gathered, one_by_one};
use crate::source_servers::{ServerId, ServerRecords};

pub use crate::received_record::{ReceivedRecord, is_unimarc};

/// Most characters of one query value.
pub const MAX_QUERY_VALUE_CHARS: usize = 256;
/// Records in one page of results, as in Koha (`hits_per_page`).
pub const DRAFTS_PER_PAGE: u32 = 20;
/// Last page that may be asked for.
pub const MAX_DRAFT_PAGE: u32 = 50;

/// The fields a draft search fills; at least one has a value.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftQuery {
    /// The filled fields, in the order Koha joins them.
    fields: Vec<(DraftField, String)>,
}

/// The fields of a draft search as typed.
#[derive(Debug, Clone, Copy, Default)]
pub struct TypedQuery<'a> {
    /// ISBN.
    pub isbn: &'a str,
    /// ISSN.
    pub issn: &'a str,
    /// Title words.
    pub title: &'a str,
    /// Author words.
    pub author: &'a str,
    /// Words in any field.
    pub any: &'a str,
    /// Year of publication.
    pub year: &'a str,
    /// Subject words.
    pub subject: &'a str,
    /// Library of Congress call number.
    pub lc_call_number: &'a str,
    /// Dewey number.
    pub dewey: &'a str,
    /// Number of the record at the other library.
    pub control_number: &'a str,
    /// Any standard number.
    pub standard_identifier: &'a str,
}

impl TypedQuery<'_> {
    /// What was typed for each field.
    const fn values(&self) -> [(DraftField, &str); 11] {
        [
            (DraftField::Isbn, self.isbn),
            (DraftField::Issn, self.issn),
            (DraftField::Title, self.title),
            (DraftField::Author, self.author),
            (DraftField::Any, self.any),
            (DraftField::Year, self.year),
            (DraftField::Subject, self.subject),
            (DraftField::LcCallNumber, self.lc_call_number),
            (DraftField::Dewey, self.dewey),
            (DraftField::ControlNumber, self.control_number),
            (DraftField::StandardIdentifier, self.standard_identifier),
        ]
    }
}

/// Why a draft query cannot be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DraftQueryError {
    /// Every field is empty.
    #[error("fill in at least one field")]
    Empty,
    /// A value is longer than [`MAX_QUERY_VALUE_CHARS`].
    #[error("a value is longer than {MAX_QUERY_VALUE_CHARS} characters")]
    TooLong,
}

impl DraftQuery {
    /// The query of what was typed: values trimmed, empty ones dropped, the ISBN without
    /// hyphens and spaces (item 7: a wrong check digit is sent as typed).
    ///
    /// # Errors
    ///
    /// When nothing is filled in or a value is too long.
    pub fn new(typed: &TypedQuery<'_>) -> Result<Self, DraftQueryError> {
        let mut fields = Vec::new();
        for (field, value) in typed.values() {
            let value = value.trim();
            if value.chars().count() > MAX_QUERY_VALUE_CHARS {
                return Err(DraftQueryError::TooLong);
            }
            let value: String = if field == DraftField::Isbn {
                let hyphen = |c: char| c == '-' || c.is_whitespace();
                value.chars().filter(|c| !hyphen(*c)).collect()
            } else {
                value.to_owned()
            };
            if !value.is_empty() {
                fields.push((field, value));
            }
        }
        if fields.is_empty() {
            return Err(DraftQueryError::Empty);
        }
        fields.sort_by_key(|(field, _)| field.koha_name());
        Ok(Self { fields })
    }

    /// The query of one ISBN already checked.
    #[must_use]
    pub fn of_isbn(isbn: &str) -> Self {
        Self {
            fields: vec![(DraftField::Isbn, isbn.to_owned())],
        }
    }

    /// The filled fields, in the order Koha joins them
    /// (`C4::Breeding::_build_query`): alphabetical by the name it gives each one.
    pub fn fields(&self) -> impl Iterator<Item = (DraftField, &str)> {
        self.fields
            .iter()
            .map(|(field, value)| (*field, value.as_str()))
    }
}

/// One field of a draft or authority query.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub enum DraftField {
    /// Any field (Koha `srchany`).
    Any,
    /// Author.
    Author,
    /// ISBN.
    Isbn,
    /// ISSN.
    Issn,
    /// Title.
    Title,
    /// A person's name heading (Koha `authorpersonal`), in authority searches.
    PersonalName,
    /// An organization's name heading (Koha `authorcorp`).
    CorporateName,
    /// A meeting's name heading (Koha `authormeetingcon`).
    MeetingName,
    /// Any name heading (Koha `nameany`).
    Name,
    /// A subject heading (Koha `subject`), in searches of both kinds.
    Subject,
    /// A uniform title (Koha `uniformtitle`).
    UniformTitle,
    /// Year of publication.
    Year,
    /// Library of Congress call number.
    LcCallNumber,
    /// Dewey number.
    Dewey,
    /// Number of the record at the other library.
    ControlNumber,
    /// Any standard number.
    StandardIdentifier,
}

impl DraftField {
    /// Every field.
    pub const ALL: [Self; 16] = [
        Self::Any,
        Self::Author,
        Self::Isbn,
        Self::Issn,
        Self::Title,
        Self::PersonalName,
        Self::CorporateName,
        Self::MeetingName,
        Self::Name,
        Self::Subject,
        Self::UniformTitle,
        Self::Year,
        Self::LcCallNumber,
        Self::Dewey,
        Self::ControlNumber,
        Self::StandardIdentifier,
    ];

    /// The field's name in the configuration.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Author => "author",
            Self::Isbn => "isbn",
            Self::Issn => "issn",
            Self::Title => "title",
            Self::PersonalName => "personal_name",
            Self::CorporateName => "corporate_name",
            Self::MeetingName => "meeting_name",
            Self::Name => "name",
            Self::Subject => "subject",
            Self::UniformTitle => "uniform_title",
            Self::Year => "year",
            Self::LcCallNumber => "lc_call_number",
            Self::Dewey => "dewey",
            Self::ControlNumber => "control_number",
            Self::StandardIdentifier => "standard_identifier",
        }
    }

    /// The name Koha gives the field, which its servers' indexes use and whose alphabetical
    /// order is the one of the terms of a search.
    ///
    /// Koha: `C4::Breeding::_bib_build_query` and `_auth_build_query`.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Any => "srchany",
            Self::Author => "author",
            Self::Isbn => "isbn",
            Self::Issn => "issn",
            Self::Title => "title",
            Self::PersonalName => "authorpersonal",
            Self::CorporateName => "authorcorp",
            Self::MeetingName => "authormeetingcon",
            Self::Name => "nameany",
            Self::Subject => "subject",
            Self::UniformTitle => "uniformtitle",
            Self::Year => "publicationyear",
            Self::LcCallNumber => "lccall",
            Self::Dewey => "dewey",
            Self::ControlNumber => "controlnumber",
            Self::StandardIdentifier => "stdid",
        }
    }

    /// The field with this name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.name() == name)
    }

    /// The records the field searches; `None` when it searches both kinds.
    #[must_use]
    pub const fn records(self) -> Option<ServerRecords> {
        match self {
            Self::Any | Self::Subject => None,
            Self::PersonalName
            | Self::CorporateName
            | Self::MeetingName
            | Self::Name
            | Self::UniformTitle => Some(ServerRecords::Authority),
            Self::Author
            | Self::Isbn
            | Self::Issn
            | Self::Title
            | Self::Year
            | Self::LcCallNumber
            | Self::Dewey
            | Self::ControlNumber
            | Self::StandardIdentifier => Some(ServerRecords::Bibliographic),
        }
    }

    /// Whether a search of `records` has the field.
    #[must_use]
    pub fn searches(self, records: ServerRecords) -> bool {
        self.records().is_none_or(|own| own == records)
    }
}

/// What a list of results shows of a draft.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DraftSummary {
    /// Title proper.
    pub title: String,
    /// The primary contribution's heading, if any.
    pub author: Option<String>,
    /// Edition statement.
    pub edition: Option<String>,
    /// Place, publisher and date, the parts it has.
    pub publication: Option<String>,
    /// ISBNs as recorded.
    pub isbns: Vec<String>,
}

/// The record of another catalog, in the form its server sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FoundRecord {
    /// MARC21 in UTF-8.
    Marc(Record),
    /// BIBFRAME, already read into the model (docs/specs/catalog/copy-cataloging.md, item
    /// 33).
    Bibframe(Box<ForeignRecord>),
}

impl From<Record> for FoundRecord {
    fn from(record: Record) -> Self {
        Self::Marc(record)
    }
}

impl FoundRecord {
    /// The MARC record, when it came in MARC.
    #[must_use]
    pub const fn marc(&self) -> Option<&Record> {
        match self {
            Self::Marc(record) => Some(record),
            Self::Bibframe(_) => None,
        }
    }
}

/// The ordinary native mapping of an external description, excluding local holdings.
pub(crate) fn draft_description(record: &FoundRecord) -> Result<NewRecord, MappingError> {
    match record {
        FoundRecord::Marc(record) => marc_to_bibframe(&without_local_fields(record), None),
        FoundRecord::Bibframe(found) => Ok(found.record.clone()),
    }
}

impl DraftSummary {
    /// The summary of a record, a MARC21 one by the same mapping as the import, without the
    /// source library's `9XX` fields. A record the mapping refuses has no summary.
    #[must_use]
    pub fn of(record: &FoundRecord) -> Option<Self> {
        let mapped = draft_description(record).ok()?;
        let instance = mapped.instance;
        let publication = [&instance.place, &instance.publisher, &instance.date]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" · ");
        Some(Self {
            author: mapped
                .contributions
                .iter()
                .find(|contribution| contribution.primary)
                .or_else(|| mapped.contributions.first())
                .map(|contribution| contribution.heading.clone()),
            edition: instance.edition,
            publication: (!publication.is_empty()).then_some(publication),
            isbns: instance
                .identifiers
                .into_iter()
                .filter(|identifier| identifier.kind == IdentifierKind::Isbn)
                .map(|identifier| identifier.value)
                .collect(),
            title: instance.title,
        })
    }
}

/// A record found in a source, with where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    /// `sru:<server name>`, kept as the source record's origin on approval.
    pub origin: String,
    /// The record.
    pub record: FoundRecord,
    /// The UNIMARC record `record` is the projection of, or the BIBFRAME document it was read
    /// from, as the source sent it.
    pub original: Option<OriginalRecord>,
    /// What the list shows.
    pub summary: DraftSummary,
}

impl Draft {
    /// The properties of a BIBFRAME record that have no place in the model, by local name.
    #[must_use]
    pub fn left_out(&self) -> &[String] {
        match &self.record {
            FoundRecord::Marc(_) => &[],
            FoundRecord::Bibframe(found) => &found.left_out,
        }
    }
}

/// What one server answered: bibliographic [`Draft`]s, or authority drafts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceOutcome<D = Draft> {
    /// The server's total and the drafts of the page, with what is not among them.
    Found {
        /// Records the server says it has.
        total: u64,
        /// The page's drafts.
        drafts: Vec<D>,
        /// Records of the page left out because they could not be read.
        skipped: u32,
        /// Records of the page the server announced and did not send.
        missing: u32,
        /// When the server sent it, for an answer kept from an earlier search
        /// (docs/specs/catalog/copy-cataloging.md, item 16).
        kept: Option<Timestamp>,
        /// The fields the server does not search by, whose words were looked for in any
        /// field (item 16e there).
        loosened: Vec<DraftField>,
    },
    /// No answer within the time limit, or the connection failed.
    NoResponse(NoAnswer),
    /// The server answered with a refusal: its diagnostic or the HTTP status.
    Refused(String),
}

/// One server's answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceResult<D = Draft> {
    /// The server's name in the library's list.
    pub source: String,
    /// What it answered.
    pub outcome: SourceOutcome<D>,
}

/// The servers a search asks, from the library's list.
pub trait DraftSource: Send + Sync {
    /// The servers in use, in the order of the list.
    fn sources(&self) -> Vec<AskedServer>;

    /// Asks one server for page `page` (from 1) of `query`. `None` when it is not among
    /// those in use.
    fn search_one(&self, server: ServerId, query: &DraftQuery, page: u32) -> Option<SourceResult>;

    /// As [`Self::search_one`], from the server itself even when its answer is kept. A source
    /// that keeps none has nothing else to do.
    fn search_again(
        &self,
        server: ServerId,
        query: &DraftQuery,
        page: u32,
    ) -> Option<SourceResult> {
        self.search_one(server, query, page)
    }

    /// What is at `address`, the address of one record of any catalog (docs/specs/catalog/
    /// copy-cataloging.md, item 34). `None` when this source reads none.
    fn record_at(&self, address: &RecordAddress) -> Option<AtAddress> {
        let _ = address;
        None
    }

    /// What the services asked last know of `isbn`, when no server had it (item 35 there).
    /// Nothing when this source asks none.
    fn basic_records(&self, isbn: &BasicIsbn) -> BasicAnswers {
        let _ = isbn;
        BasicAnswers::new()
    }

    /// Asks every server in use for page `page` of `query`, and tells `hear` each answer as
    /// it comes, until the last one or `stop` (docs/specs/catalog/copy-cataloging.md, items
    /// 13 to 15). One by one, unless the source knows better.
    fn search_each(&self, query: &DraftQuery, page: u32, stop: &Stop, hear: &Listener<'_>) {
        one_by_one(self.sources(), stop, hear, |server| {
            self.search_one(server, query, page)
        });
    }

    /// Asks every server in use, and answers in the order of the list once each one
    /// answered or will not.
    fn search(&self, query: &DraftQuery, page: u32) -> Vec<SourceResult> {
        gathered(|hear| self.search_each(query, page, &Stop::default(), hear))
    }
}

/// Why an approved draft cannot become a new record.
#[derive(Debug, thiserror::Error)]
pub enum ApprovalError {
    /// The mapping refuses the record.
    #[error(transparent)]
    Mapping(#[from] MappingError),
    /// The record cannot be written as ISO 2709.
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// The new family an approved draft starts (estacao-de-captura.md, items 11 and 13): the
/// record's mapping without the source library's local `9XX` fields and without Items,
/// with the record, also without `9XX`, as its source and the draft's origin as the
/// Instance's. A UNIMARC record is kept beside its projection, as in the import. A BIBFRAME
/// record has no MARC source: the document it came in is kept as the original.
///
/// # Errors
///
/// When the mapping refuses the record, or it cannot be written as ISO 2709.
pub fn approved(draft: &Draft) -> Result<NewRecord, ApprovalError> {
    let mut new = match &draft.record {
        FoundRecord::Marc(record) => {
            let mut record = without_local_fields(record);
            record.split_long_notes(NoteBlock::Marc21);
            let mut source = Vec::new();
            record.write_iso2709(&mut source)?;
            marc_to_bibframe(&record, Some(source))?
        }
        FoundRecord::Bibframe(found) => found.record.clone(),
    };
    new.items = RecordItems::default();
    new.instance.origin = Some(draft.origin.clone());
    new.instance.original.clone_from(&draft.original);
    Ok(new)
}

/// `record` without its `9XX` fields: the holdings, types and record number of the
/// library the draft came from, which describe its collection rather than the book (and
/// whose incomplete `952` would make the mapping refuse the record).
pub(crate) fn without_local_fields(record: &Record) -> Record {
    let mut record = record.clone();
    record
        .fields
        .retain(|field: &Field| field.tag().as_bytes().first() != Some(&b'9'));
    record
}

#[cfg(test)]
mod tests {
    use elzevir_marc::{Subfield, Tag};

    use super::*;

    fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
        Field::Data {
            tag: Tag::new(tag),
            indicators: *b"  ",
            subfields: subfields
                .iter()
                .map(|(code, value)| Subfield {
                    code: *code,
                    value: value.as_bytes().to_vec(),
                })
                .collect(),
        }
    }

    #[test]
    fn an_approved_draft_leaves_the_source_librarys_local_fields_behind() {
        let record = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields: vec![
                data(*b"020", &[(b'a', "9780000000002")]),
                data(*b"245", &[(b'a', "O rio das águas claras")]),
                data(*b"942", &[(b'c', "BK")]),
                data(*b"952", &[(b'p', "000123"), (b'y', "BK")]),
                data(*b"999", &[(b'c', "4321")]),
            ],
        };
        let record = FoundRecord::Marc(record);
        let summary = DraftSummary::of(&record).unwrap();
        let draft = Draft {
            origin: "sru:Exemplo".to_owned(),
            record,
            original: None,
            summary,
        };
        let new = approved(&draft).unwrap();
        assert_eq!(new.instance.origin.as_deref(), Some("sru:Exemplo"));
        assert!(new.items.is_empty());
        assert_eq!(new.instance.title, "O rio das águas claras");
        let source = new.source.unwrap();
        let kept =
            elzevir_marc::RecordRef::parse(&source, &elzevir_marc::Limits::default()).unwrap();
        let tags: Vec<_> = kept.fields().map(|field| *field.tag().as_bytes()).collect();
        assert_eq!(tags, [*b"020", *b"245"]);
    }

    #[test]
    fn a_query_keeps_filled_fields_in_koha_order_and_normalises_the_isbn() {
        let query = DraftQuery::new(&TypedQuery {
            isbn: " 978-85-359-0277-1 ",
            title: "Dom Casmurro",
            author: "  ",
            ..TypedQuery::default()
        })
        .unwrap();
        assert_eq!(
            query.fields().collect::<Vec<_>>(),
            [
                (DraftField::Isbn, "9788535902771"),
                (DraftField::Title, "Dom Casmurro")
            ]
        );
        // The whole form of Koha, in its order, whatever the names here.
        let whole = DraftQuery::new(&TypedQuery {
            isbn: "1",
            issn: "2",
            title: "3",
            author: "4",
            any: "5",
            year: "6",
            subject: "7",
            lc_call_number: "8",
            dewey: "9",
            control_number: "10",
            standard_identifier: "11",
        })
        .unwrap();
        let order: Vec<_> = whole.fields().map(|(_, value)| value).collect();
        assert_eq!(
            order,
            ["4", "10", "9", "1", "2", "8", "6", "5", "11", "7", "3"]
        );
        assert_eq!(
            DraftQuery::new(&TypedQuery {
                isbn: " ",
                ..TypedQuery::default()
            }),
            Err(DraftQueryError::Empty)
        );
        assert_eq!(
            DraftQuery::new(&TypedQuery {
                isbn: "- -",
                ..TypedQuery::default()
            }),
            Err(DraftQueryError::Empty)
        );
        let long = "a".repeat(MAX_QUERY_VALUE_CHARS + 1);
        assert_eq!(
            DraftQuery::new(&TypedQuery {
                title: &long,
                ..TypedQuery::default()
            }),
            Err(DraftQueryError::TooLong)
        );
    }
}
