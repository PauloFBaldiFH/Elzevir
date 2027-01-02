// SPDX-License-Identifier: GPL-3.0-or-later
//! Export of the authority file (docs/specs/catalog/authority-export.md).
//!
//! Every authority goes out once, read a batch at a time. In MARC21, one that came as a
//! record keeps its original's fields and only what changed here is rewritten; one the
//! catalog made is written from the model. In RDF, all are.

use elzevir_domain::authority_relation::AuthorityRelation;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::num::NonZeroUsize;

use elzevir_domain::catalog::SubjectKind;
use elzevir_marc::{MARCXML_COLLECTION_FOOTER, MARCXML_COLLECTION_HEADER, Record, WriteError};
use jiff::civil::Date;

use crate::authority_page::AuthorityNote;
use crate::authority_unlink::LinkedAuthority;
use crate::catalog::{AuthorityLink, CatalogReadError, NewSubject};
use crate::export::ExportError;
use crate::import::authority::ControlKey;
use crate::marc_mapping::authority_to_marc;
use crate::rdf::{IriBase, RdfFormat, authority_graph};

/// The agency that numbers the authorities made here when none is given (item 4).
pub const DEFAULT_AGENCY: &str = "Elzevir";

/// Where an authority is in the export's order: the records, then the agents without a
/// record, then the subjects without one (items 7 and 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AuthorityPosition {
    /// An independent authority record.
    Record(i64),
    /// An agent no record names.
    Agent(i64),
    /// A subject no record names.
    Subject(i64),
}

/// Which authorities to export, and how those made here are numbered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthoritySelection {
    /// The classes wanted; every class when empty (item 3).
    pub kinds: Vec<SubjectKind>,
    /// The MARC organization code of the authorities made here (item 4). RDF names them
    /// by their IRI instead.
    pub agency: String,
}

/// The MARC21 original an authority came with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Original {
    /// None: made here, or read from UNIMARC or a table (item 13).
    Missing,
    /// The record as it was read, decoded to UTF-8.
    Record(Record),
    /// Stored, but not readable any more, with the reason.
    Unreadable(String),
}

/// A link from one authority to another: a "see also", or a broader or narrower term.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityLinkOut {
    /// The one-based position of its `5XX` in the original; 0 when the library wrote it.
    pub field: usize,
    /// The agent the target names, or its subject.
    pub entity: LinkedAuthority,
    /// The key the target is exported under.
    pub target: ControlKey,
    /// The target's heading, as the link shows it.
    pub form: NewSubject,
    /// Whether the target changed here, so the original's heading is out of date.
    pub changed: bool,
    /// What the target is to the authority.
    pub relation: AuthorityRelation,
}

/// One authority, as the model holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredAuthority {
    /// Its place in the export.
    pub position: AuthorityPosition,
    /// The agent it names, or its subject when it names none: no two authorities have the
    /// same one, so it names the authority in RDF (item 19).
    pub entity: LinkedAuthority,
    /// Its key in the export, which no other record of the file has.
    pub key: ControlKey,
    /// The key it came with; `None` when made here. It differs from `key` when an earlier
    /// record has it (item 10).
    pub source_key: Option<ControlKey>,
    /// The authorized form, with the thesaurus of its subject and its identifiers: those
    /// of its record, or, for one made here, those its headings carry.
    pub form: NewSubject,
    /// The identifiers of its record the library took away: its original still has them,
    /// and the export does not (authorities.md, item 71).
    pub withdrawn: Vec<AuthorityLink>,
    /// Its variant forms, those of its record first.
    pub variants: Vec<NewSubject>,
    /// Its links to other authorities.
    pub links: Vec<AuthorityLinkOut>,
    /// The records a Koha `$9` of its original names, by that number (item 12).
    pub local_links: BTreeMap<String, ControlKey>,
    /// The sources of its record.
    pub sources: Vec<String>,
    /// The notes and facts of its record, then those the library wrote (authorities.md,
    /// item 115).
    pub notes: Vec<AuthorityNote>,
    /// The record it came as.
    pub original: Original,
}

/// Port: reads the authorities in the export's order. The store implements it.
pub trait AuthorityRecordSource {
    /// The code that numbers the authorities Elzevir made: the one the library signs its
    /// records with, or [`DEFAULT_AGENCY`] while it has none (authority-export.md, item 4a).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn agency(&self) -> Result<String, CatalogReadError>;

    /// Up to `limit` authorities of `selection` after `after` (from the first when
    /// `None`), in order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn authorities_after(
        &self,
        selection: &AuthoritySelection,
        after: Option<AuthorityPosition>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredAuthority>, CatalogReadError>;

    /// The authorities `wanted` names, in its order and whatever their class, numbered as
    /// `selection` says. One that is gone, or that is an uncontrolled term, is not there;
    /// one named both as an agent and as a subject comes twice.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn authorities_of(
        &self,
        selection: &AuthoritySelection,
        wanted: &[LinkedAuthority],
    ) -> Result<Vec<StoredAuthority>, CatalogReadError>;
}

/// The file an export of authorities writes (item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AuthorityFormat {
    /// MARC21 as ISO 2709, UTF-8.
    Iso2709,
    /// MARC21 as a MARCXML collection.
    MarcXml,
    /// MADS/RDF.
    Rdf {
        /// Its syntax.
        syntax: RdfFormat,
        /// Where the IRIs of the library's own resources start.
        base: IriBase,
    },
}

impl AuthorityFormat {
    /// What opens the file.
    fn header(&self) -> String {
        match self {
            Self::Iso2709 => String::new(),
            Self::MarcXml => MARCXML_COLLECTION_HEADER.to_owned(),
            Self::Rdf { syntax, .. } => syntax.header(),
        }
    }

    /// What closes it.
    const fn footer(&self) -> &'static str {
        match self {
            Self::Iso2709 => "",
            Self::MarcXml => MARCXML_COLLECTION_FOOTER,
            Self::Rdf { syntax, .. } => syntax.footer(),
        }
    }
}

/// Settings of one export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityExportOptions {
    /// Which authorities.
    pub selection: AuthoritySelection,
    /// Only these, in this order, whatever their class (item 27); all of the selection
    /// when `None`.
    pub only: Option<Vec<LinkedAuthority>>,
    /// The file's format.
    pub format: AuthorityFormat,
    /// The day of the export, which dates the records made by it (`008/00-05`).
    pub today: Date,
    /// Authorities read from storage at a time.
    pub batch: NonZeroUsize,
}

/// Why one authority was not exported.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthorityExportFailure {
    /// Its stored original cannot be read.
    #[error("the stored original is unreadable: {0}")]
    Original(String),
    /// The record does not fit the format.
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// What an export of authorities did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuthorityExportReport {
    /// Records written.
    pub written: u64,
    /// The authorities left out, by key, in order.
    pub failures: Vec<(ControlKey, AuthorityExportFailure)>,
}

/// Whether `agency` can number a record: a `$0` puts it between parentheses.
#[must_use]
pub fn valid_agency(agency: &str) -> bool {
    !agency.is_empty()
        && agency.trim() == agency
        && agency.len() <= 256
        && !agency.contains(['(', ')'])
        && !agency.chars().any(char::is_control)
}

/// Writes the authorities of the selection to `out`, one record each.
///
/// Koha: `Koha::Exporter::Record::export` with `record_type` `auths`.
///
/// # Errors
///
/// [`ExportError`] when reading the authorities or writing the output fails.
pub fn export_authorities<W: Write, S: AuthorityRecordSource + ?Sized>(
    source: &S,
    out: &mut W,
    options: &AuthorityExportOptions,
) -> Result<AuthorityExportReport, ExportError> {
    let mut report = AuthorityExportReport::default();
    out.write_all(options.format.header().as_bytes())?;
    if let Some(only) = &options.only {
        let mut seen = BTreeSet::new();
        for wanted in only.chunks(options.batch.get()) {
            let mut batch = source.authorities_of(&options.selection, wanted)?;
            batch.retain(|authority| seen.insert(authority.position));
            write_batch(batch, out, options, &mut report)?;
        }
    } else {
        let mut after = None;
        loop {
            let batch = source.authorities_after(&options.selection, after, options.batch)?;
            let Some(last) = batch.last() else {
                break;
            };
            after = Some(last.position);
            write_batch(batch, out, options, &mut report)?;
        }
    }
    out.write_all(options.format.footer().as_bytes())?;
    out.flush()?;
    Ok(report)
}

/// Writes one batch, and notes the authorities that cannot go out.
fn write_batch<W: Write>(
    batch: Vec<StoredAuthority>,
    out: &mut W,
    options: &AuthorityExportOptions,
    report: &mut AuthorityExportReport,
) -> Result<(), ExportError> {
    for authority in batch {
        match record_bytes(&authority, options) {
            Ok(bytes) => {
                out.write_all(&bytes)?;
                report.written = report.written.saturating_add(1);
            }
            Err(failure) => report.failures.push((authority.key, failure)),
        }
    }
    Ok(())
}

/// One authority in the export's format.
fn record_bytes(
    authority: &StoredAuthority,
    options: &AuthorityExportOptions,
) -> Result<Vec<u8>, AuthorityExportFailure> {
    Ok(match &options.format {
        // RDF says what the model holds, whatever became of the original (item 18).
        AuthorityFormat::Rdf { syntax, base } => syntax
            .blocks(&[authority_graph(authority, base)])
            .into_bytes(),
        AuthorityFormat::Iso2709 => {
            let mut bytes = Vec::new();
            marc_of(authority, options.today)?.write_iso2709(&mut bytes)?;
            bytes
        }
        AuthorityFormat::MarcXml => {
            let mut xml = String::new();
            marc_of(authority, options.today)?.write_marcxml_collection_record(&mut xml)?;
            xml.into_bytes()
        }
    })
}

/// One authority as a MARC21 record.
fn marc_of(authority: &StoredAuthority, today: Date) -> Result<Record, AuthorityExportFailure> {
    if let Original::Unreadable(why) = &authority.original {
        return Err(AuthorityExportFailure::Original(why.clone()));
    }
    Ok(authority_to_marc(authority, today))
}
