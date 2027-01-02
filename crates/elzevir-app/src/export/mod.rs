// SPDX-License-Identifier: GPL-3.0-or-later
//! Export of the catalog as MARC21 (docs/specs/catalog/command-line.md).
//!
//! Records are read in Instance order, a batch at a time, and written back with
//! `bibframe_to_marc` starting from the stored source record: a record nobody edited comes
//! out as it came in.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::num::NonZeroUsize;

use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_marc::{
    Limits, MARCXML_COLLECTION_FOOTER, MARCXML_COLLECTION_HEADER, MarcReader, NoteBlock, Record,
    RecordRef, WriteError,
};

/// The MARC21 record an export writes.
pub use elzevir_marc::Record as MarcRecord;

use crate::catalog::{CatalogReadError, NewContribution, NewRecord, NewSubject, RecordItems};
use crate::marc_mapping::{bibframe_to_marc, marc_to_bibframe};
use crate::rdf::HeldItem;

mod deposit;
mod edition_links;
mod holdings;
mod holdings_import;
mod left_out;
mod preserved;
mod public_fields;
mod public_items;

pub use deposit::{Addressed, deposit_of_page};
use deposit::{DepositLocator, locator, place};
use edition_links::EditionLinks;
mod terms;
pub use holdings::HoldingsSummary;
use holdings::place_holdings;
pub use holdings_import::{RecordedSummary, recorded_summaries, remove_summaries};
pub use left_out::{LeftOut, SelectionLeftOut, left_out, left_out_of, left_out_of_each};
use preserved::place_preserved;
pub use preserved::{PRESERVED_SOURCE, preserved_cells};
use public_fields::keep_public;
use terms::{UseTerms, terms};

/// One stored record, as the model holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRecord {
    /// The Instance.
    pub instance: InstanceId,
    /// Its Work.
    pub work: WorkId,
    /// Its Work, Instance and Items; `source` is the stored source record.
    pub record: NewRecord,
    /// The contributors of this Instance alone, in order (authorities.md, item 90). They are
    /// beside the record MARC is made from: of them, the staff's exports add who publishes,
    /// prints and distributes it (item 102).
    pub edition_contributions: Vec<NewContribution>,
    /// Its places of publication, in order (item 100), which go the same way.
    pub edition_places: Vec<NewSubject>,
}

/// Port: reads the stored records in Instance order. The store implements it.
pub trait RecordSource {
    /// Up to `limit` records whose Instance comes after `after` (from the first when
    /// `None`), in Instance order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn records_after(
        &self,
        after: Option<InstanceId>,
        limit: NonZeroUsize,
    ) -> Result<Vec<StoredRecord>, CatalogReadError>;

    /// The Items of `instance` as the RDF export describes them, by the names of the
    /// registries (bibframe-completo.md, item 28b), in Item order.
    ///
    /// # Errors
    ///
    /// When storage fails or holds a value this build does not understand.
    fn held_items(&self, instance: InstanceId) -> Result<Vec<HeldItem>, CatalogReadError>;

    /// The covers of `instance`, main cover first, for the RDF export (covers.md,
    /// item 13).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn cover_ids(
        &self,
        instance: InstanceId,
    ) -> Result<Vec<crate::covers::CoverId>, CatalogReadError>;

    /// The published deposit of `instance`, when it has one and the Instance is visible in
    /// the OPAC, with only its current public files (deposit.md, stage 5, item 23).
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn deposit(&self, instance: InstanceId) -> Result<Option<ExportedDeposit>, CatalogReadError>;

    /// The day the digital files of `instance` open, while an embargo shows its record
    /// without them (docs/specs/repository/academic-output.md, item 3). The default, for
    /// sources without deposits, says none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn opens_on(
        &self,
        _instance: InstanceId,
    ) -> Result<Option<jiff::civil::Date>, CatalogReadError> {
        Ok(None)
    }

    /// The Instances of this catalog `instance` is linked to as a part or as a host, for the
    /// RDF export (parts-and-host.md, item 18). The default, for sources without them,
    /// links none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn instance_links(&self, _instance: InstanceId) -> Result<InstanceLinks, CatalogReadError> {
        Ok(InstanceLinks::default())
    }

    /// The summary holdings of `instance`'s subscriptions that have a received list, in
    /// subscription order, for the staff's MARC21 exports
    /// (docs/specs/serials/history-and-alerts.md, item 32). The default, for sources
    /// without subscriptions, gives none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn holdings(&self, _instance: InstanceId) -> Result<Vec<HoldingsSummary>, CatalogReadError> {
        Ok(Vec::new())
    }

    /// The cells the imports preserved for `instance`, as `[header, value]` pairs, newest
    /// import first, for the staff's MARC21 exports (docs/specs/catalog/import-recipe.md,
    /// Keeping preserved cells and lineage, point 8). The default, for sources without
    /// imports, gives none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn preserved_cells(&self, _instance: InstanceId) -> Result<Vec<[String; 2]>, CatalogReadError> {
        Ok(Vec::new())
    }

    /// Whether `instance` is the book of a partner library, which no export of the catalog
    /// takes along (docs/specs/circulation/interlibrary-loan.md, item 33). The default, for
    /// sources with no such book, says no.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn of_partner(&self, _instance: InstanceId) -> Result<bool, CatalogReadError> {
        Ok(false)
    }

    /// Which of `instance`'s Items the rules hide from the public, by their positions in
    /// its stored record (docs/specs/catalog/opac-visibility.md, item 11). The default,
    /// for sources without rules, hides none.
    ///
    /// # Errors
    ///
    /// When storage fails.
    fn hidden_items(&self, _instance: InstanceId) -> Result<BTreeSet<usize>, CatalogReadError> {
        Ok(BTreeSet::new())
    }

    /// The server's public address, such as `https://library.example`, that the MARC
    /// exports write a deposit's `856` with (deposit.md, stage 5, item 26); `None`, the
    /// default, writes none. [`Addressed`] gives a source one.
    fn public_address(&self) -> Option<&str> {
        None
    }
}

/// The Instances of this catalog an Instance is linked to, derived from the index of parts
/// and hosts when a record is exported (parts-and-host.md, items 5, 12 and 18).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InstanceLinks {
    /// The Instances it is part of, by its host entries or by their named parts.
    pub hosts: Vec<InstanceId>,
    /// The Instances that are part of it, by their host entries or by its named parts.
    pub parts: Vec<InstanceId>,
}

/// A published deposit as the exports derive it at the boundary, never stored in the
/// Instance's statements (deposit.md, stage 5, items 23 to 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedDeposit {
    /// The deposit.
    pub id: crate::repository::DepositId,
    /// What its author lets others do with it.
    pub licence: Option<crate::repository::Licence>,
    /// Its current public primary file, when its object is sound.
    pub primary: Option<ExportedFile>,
    /// Its current public supplements, in their order.
    pub supplements: Vec<ExportedFile>,
    /// The digital collections it belongs to, by name.
    pub collections: Vec<(crate::repository::DigitalCollectionId, String)>,
}

/// The current public version of a deposit's file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedFile {
    /// The file.
    pub file: crate::repository::FileId,
    /// Its current version.
    pub seq: u64,
    /// Its label.
    pub label: String,
    /// The media type of its current version.
    pub media_type: String,
    /// The size of its current version in bytes.
    pub bytes: u64,
}

impl ExportedDeposit {
    /// The path of its stable page, the address citations and OAI-PMH give (item 10).
    #[must_use]
    pub fn page_path(&self) -> String {
        format!("/repository/{:032x}", self.id.0)
    }

    /// The path a visitor downloads `file` at.
    #[must_use]
    pub fn download_path(&self, file: &ExportedFile) -> String {
        format!(
            "{}/files/{:032x}/versions/{}",
            self.page_path(),
            file.file.0,
            file.seq
        )
    }
}

/// Settings of one export.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportOptions {
    /// Limits applied when reading back the stored source records.
    pub limits: Limits,
    /// Records read from storage at a time.
    pub batch: NonZeroUsize,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            batch: NonZeroUsize::new(1024).unwrap_or(NonZeroUsize::MIN),
        }
    }
}

/// Why one record was not exported. The export goes on with the next one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ExportFailure {
    /// The stored source record is not valid ISO 2709 any more.
    #[error("the stored source record is unreadable: {0}")]
    Source(elzevir_marc::RecordError),
    /// The record does not fit in ISO 2709 (too long, too many fields).
    #[error(transparent)]
    Write(WriteError),
}

/// What of a record is past the length ISO 2709 allows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TooLong {
    /// A field that cannot be divided.
    Field {
        /// Its tag.
        tag: String,
        /// Its length in bytes.
        len: usize,
    },
    /// The whole record.
    Record {
        /// Its length in bytes.
        len: usize,
    },
}

impl ExportFailure {
    /// What was too long, when that is the reason: the record then goes whole in MARCXML.
    #[must_use]
    pub fn too_long(&self) -> Option<TooLong> {
        match self {
            Self::Write(WriteError::FieldTooLong { tag, len }) => Some(TooLong::Field {
                tag: tag.to_string(),
                len: *len,
            }),
            Self::Write(WriteError::RecordTooLong { len }) => Some(TooLong::Record { len: *len }),
            Self::Write(_) | Self::Source(_) => None,
        }
    }
}

/// One record left out of the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FailedExport {
    /// The Instance.
    pub instance: InstanceId,
    /// What went wrong.
    pub failure: ExportFailure,
}

/// What an export did.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExportReport {
    /// Records written.
    pub written: u64,
    /// Records written that have something with no place in the file
    /// (docs/specs/catalog/marc-left-out.md, item 13).
    pub poorer: u64,
    /// Records written with no number of their own (item 13a there).
    pub unnumbered: u64,
    /// Records left out, in Instance order.
    pub failures: Vec<FailedExport>,
}

/// Why an export stopped. What was written stays written.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    /// The catalog could not be read.
    #[error(transparent)]
    Read(#[from] CatalogReadError),
    /// The output could not be written.
    #[error("cannot write the output: {0}")]
    Io(#[from] std::io::Error),
}

/// Writes every stored record as ISO 2709 MARC21 (UTF-8), in Instance order.
///
/// # Errors
///
/// [`ExportError`] when reading the catalog or writing the output fails.
pub fn export_marc21<W: Write, S: RecordSource>(
    source: &S,
    out: &mut W,
    options: &ExportOptions,
) -> Result<ExportReport, ExportError> {
    let mut report = ExportReport::default();
    let mut after = None;
    let mut bytes = Vec::new();
    loop {
        let batch = source.records_after(after, options.batch)?;
        let Some(last) = batch.last() else {
            break;
        };
        after = Some(last.instance);
        for stored in batch {
            if source.of_partner(stored.instance)? {
                continue;
            }
            bytes.clear();
            let added = additions(source, &stored)?;
            match to_iso2709(&stored.record, &added, &options.limits, &mut bytes) {
                Ok(()) => {
                    out.write_all(&bytes)?;
                    report.written = report.written.saturating_add(1);
                    let left = left_out::of_stored(&stored, RecordFormat::Marc21, &options.limits)
                        .unwrap_or_default();
                    let more = |count: u64, one: bool| count.saturating_add(u64::from(one));
                    report.poorer = more(report.poorer, !left.is_empty());
                    report.unnumbered = more(report.unnumbered, left.unnumbered);
                }
                Err(failure) => report.failures.push(FailedExport {
                    instance: stored.instance,
                    failure,
                }),
            }
        }
    }
    out.flush()?;
    Ok(report)
}

/// The format of a one-record export (docs/specs/catalog/listing.md, item 34).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordFormat {
    /// ISO 2709, UTF-8.
    Marc21,
    /// A MARCXML document with one `<record>`.
    MarcXml,
    /// UNIMARC in ISO 2709, UTF-8 (docs/specs/catalog/unimarc.md).
    Unimarc,
    /// UNIMARC in the MARCXML layout.
    UnimarcXml,
}

impl RecordFormat {
    /// The format a `format=` value names: `marc21` (also when absent), `marcxml`,
    /// `unimarc` or `unimarcxml`.
    #[must_use]
    pub fn of(name: Option<&str>) -> Option<Self> {
        match name {
            None | Some("marc21") => Some(Self::Marc21),
            Some("marcxml") => Some(Self::MarcXml),
            Some("unimarc") => Some(Self::Unimarc),
            Some("unimarcxml") => Some(Self::UnimarcXml),
            Some(_) => None,
        }
    }

    /// The `Content-Type` of the file.
    #[must_use]
    pub const fn content_type(self) -> &'static str {
        match self {
            Self::Marc21 | Self::Unimarc => "application/marc",
            Self::MarcXml | Self::UnimarcXml => "application/marcxml+xml; charset=utf-8",
        }
    }

    /// The end of the file's name: `.mrc` and `.xml`, after `-unimarc` for UNIMARC.
    #[must_use]
    pub const fn file_suffix(self) -> &'static str {
        match self {
            Self::Marc21 => ".mrc",
            Self::MarcXml => ".xml",
            Self::Unimarc => "-unimarc.mrc",
            Self::UnimarcXml => "-unimarc.xml",
        }
    }
}

/// Why one record could not be exported.
#[derive(Debug, thiserror::Error)]
pub enum RecordExportError {
    /// The catalog could not be read.
    #[error(transparent)]
    Read(#[from] CatalogReadError),
    /// The record could not be written.
    #[error(transparent)]
    Failure(#[from] ExportFailure),
}

/// One stored record in `format`, written as the batch export writes it; `None` when the
/// Instance does not exist.
///
/// # Errors
///
/// [`RecordExportError`] when reading the catalog or writing the record fails.
pub fn export_record<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
    format: RecordFormat,
    limits: &Limits,
) -> Result<Option<Vec<u8>>, RecordExportError> {
    let Some(stored) = stored_record(source, instance)? else {
        return Ok(None);
    };
    let added = additions(source, &stored)?;
    let mut bytes = Vec::new();
    let mut xml = String::new();
    write_record(
        &stored.record,
        (format, &added),
        limits,
        &mut bytes,
        &mut xml,
        Layout::Document,
    )?;
    Ok(Some(if xml.is_empty() {
        bytes
    } else {
        xml.into_bytes()
    }))
}

/// Whether a MARCXML record stands alone or goes inside a `<collection>`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Layout {
    Document,
    Collection,
}

/// `record` in `format`, with what the export `added`: ISO 2709 appended to `bytes`,
/// MARCXML to `xml`.
fn write_record(
    record: &NewRecord,
    (format, added): (RecordFormat, &Additions),
    limits: &Limits,
    bytes: &mut Vec<u8>,
    xml: &mut String,
    layout: Layout,
) -> Result<(), ExportFailure> {
    if matches!(format, RecordFormat::Unimarc | RecordFormat::UnimarcXml) {
        let mut unimarc = to_unimarc(record, limits)?;
        added.place(&mut unimarc, true);
        return match (format, layout) {
            (RecordFormat::Unimarc, _) => {
                unimarc.split_long_notes(NoteBlock::Unimarc);
                unimarc.write_iso2709(bytes)
            }
            (_, Layout::Document) => unimarc.write_unimarc_xml_document(xml),
            (_, Layout::Collection) => unimarc.write_unimarc_xml_collection_record(xml),
        }
        .map_err(ExportFailure::Write);
    }
    if format == RecordFormat::Marc21 {
        return to_iso2709(record, added, limits, bytes);
    }
    let mut record = written_record(record, limits)?;
    added.place(&mut record, false);
    match layout {
        Layout::Document => record.write_marcxml_document(xml),
        Layout::Collection => record.write_marcxml_collection_record(xml),
    }
    .map_err(ExportFailure::Write)
}

/// `record` as UNIMARC (docs/specs/catalog/unimarc.md, items 17 to 19): a record read from
/// UNIMARC and not changed since leaves as it came, in UTF-8; any other goes through its
/// MARC21 export, with the fields of its UNIMARC original that the projection does not
/// read.
fn to_unimarc(record: &NewRecord, limits: &Limits) -> Result<Record, ExportFailure> {
    let original = record
        .instance
        .original
        .as_ref()
        .filter(|original| original.family == "UNIMARC")
        .and_then(|original| RecordRef::parse(&original.bytes, limits).ok())
        .map(|parsed| Record::from_ref(&parsed))
        // An original the import read always decodes again; one that does not is left out.
        .and_then(|mut original| crate::unimarc::decode(&mut original).ok().map(|_| original));
    let projection = match (&original, record.source.as_deref()) {
        (Some(_), Some(source)) => Some(Record::from_ref(
            &RecordRef::parse(source, limits).map_err(ExportFailure::Source)?,
        )),
        _ => None,
    };
    if let (Some(original), Some(projection)) = (&original, &projection)
        && unchanged(record, projection)
    {
        let mut out = original.clone();
        out.leader[9] = b' ';
        return Ok(out);
    }
    let marc21 = written_record(record, limits)?;
    let mut out = crate::unimarc::from_marc21(&marc21);
    if let Some(original) = &original {
        crate::unimarc::keep_unread(&mut out, original, projection.as_ref());
    }
    Ok(out)
}

/// One stored record as the export writes it, read back as a MARC record; `None` when
/// the Instance does not exist (docs/specs/opac/oai-pmh.md, item 15).
///
/// # Errors
///
/// [`RecordExportError`] when reading the catalog or writing the record fails.
pub fn marc_record<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
    limits: &Limits,
) -> Result<Option<Record>, RecordExportError> {
    let Some(stored) = stored_record(source, instance)? else {
        return Ok(None);
    };
    read_back(source, instance, &stored.record, limits)
}

/// [`marc_record`] without the Items the rules hide from the public, and without what is
/// the staff's in the others and in the rest of the record, for everything that answers a
/// visitor or another library (docs/specs/catalog/opac-visibility.md, items 11 to 11b).
///
/// # Errors
///
/// [`RecordExportError`] when reading the catalog or writing the record fails.
pub fn public_marc_record<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
    limits: &Limits,
) -> Result<Option<Record>, RecordExportError> {
    let Some(mut stored) = stored_record(source, instance)? else {
        return Ok(None);
    };
    let hidden = source.hidden_items(instance)?;
    if !hidden.is_empty() {
        let shown = std::mem::take(&mut stored.record.items)
            .into_marc()
            .into_iter()
            .enumerate()
            .filter(|(position, _)| !hidden.contains(position))
            .map(|(_, item)| item)
            .collect();
        stored.record.items = RecordItems::Marc(shown);
    }
    let mut record = read_back(source, instance, &stored.record, limits)?;
    if let Some(record) = &mut record {
        keep_public(record, &stored.record.instance.notes);
    }
    Ok(record)
}

/// `record`, stored as `instance`, written with its deposit's address and read back.
fn read_back<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
    record: &NewRecord,
    limits: &Limits,
) -> Result<Option<Record>, RecordExportError> {
    let located = locator(source, instance)?;
    let terms = terms(source, instance)?;
    let mut record = written_record(record, limits)?;
    if let Some(located) = &located {
        place(&mut record, located, false);
    }
    terms.place(&mut record);
    Ok(Some(record))
}

/// `record` as the MARC21 exports write it, for a format with no limit of length
/// (docs/specs/marc/writing.md, item 9) and for what reads a host (docs/specs/catalog/
/// parts-and-host.md, item 16). A long note is whole.
///
/// # Errors
///
/// When the record cannot be written.
pub fn written_record(record: &NewRecord, limits: &Limits) -> Result<Record, ExportFailure> {
    match written(record, limits)? {
        Written::AsItCame(stored) => Ok(stored),
        Written::Again(record) => record.with_written_leader().map_err(ExportFailure::Write),
    }
}

/// A selection of records written as one file (docs/specs/catalog/batch.md, items 7
/// and 8).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SelectionExport {
    /// The file: the records one after the other, or one MARCXML collection.
    pub bytes: Vec<u8>,
    /// Records left out, in the order asked.
    pub failures: Vec<FailedExport>,
}

/// The records of `instances`, in that order, in `format`, each written as the batch
/// export writes it. Instances that do not exist, and the books of partner libraries, are
/// left out silently; records that
/// cannot be written are left out and named.
///
/// # Errors
///
/// When the catalog cannot be read.
pub fn export_selection<S: RecordSource + ?Sized>(
    source: &S,
    instances: &[InstanceId],
    format: RecordFormat,
    limits: &Limits,
) -> Result<SelectionExport, CatalogReadError> {
    let mut export = SelectionExport::default();
    let xml_format = matches!(format, RecordFormat::MarcXml | RecordFormat::UnimarcXml);
    let mut xml = String::new();
    if xml_format {
        xml.push_str(MARCXML_COLLECTION_HEADER);
    }
    for &instance in instances {
        if source.of_partner(instance)? {
            continue;
        }
        let Some(stored) = stored_record(source, instance)? else {
            continue;
        };
        let added = additions(source, &stored)?;
        // A record that fails leaves nothing behind: each is written apart first.
        let mut bytes = Vec::new();
        let mut one = String::new();
        match write_record(
            &stored.record,
            (format, &added),
            limits,
            &mut bytes,
            &mut one,
            Layout::Collection,
        ) {
            Ok(()) => {
                export.bytes.extend_from_slice(&bytes);
                xml.push_str(&one);
            }
            Err(failure) => export.failures.push(FailedExport { instance, failure }),
        }
    }
    if xml_format {
        xml.push_str(MARCXML_COLLECTION_FOOTER);
        export.bytes = xml.into_bytes();
    }
    Ok(export)
}

/// One stored record; `None` when the Instance does not exist.
///
/// # Errors
///
/// When storage fails or holds a value this build does not understand.
pub fn stored_record<S: RecordSource + ?Sized>(
    source: &S,
    instance: InstanceId,
) -> Result<Option<StoredRecord>, CatalogReadError> {
    // Records are read in Instance order, so the one after the id just below is this one,
    // when it exists.
    let after = instance.0.checked_sub(1).map(InstanceId);
    Ok(source
        .records_after(after, NonZeroUsize::MIN)?
        .into_iter()
        .find(|stored| stored.instance == instance))
}

/// A record on its way out.
enum Written {
    /// Nobody changed it: the stored source, whose bytes are the export.
    AsItCame(Record),
    /// Made from the model, over the source when there is one.
    Again(Record),
}

fn written(record: &NewRecord, limits: &Limits) -> Result<Written, ExportFailure> {
    let Some(source) = record.source.as_deref() else {
        return Ok(Written::Again(bibframe_to_marc(record, None)));
    };
    let original =
        Record::from_ref(&RecordRef::parse(source, limits).map_err(ExportFailure::Source)?);
    Ok(if unchanged(record, &original) {
        Written::AsItCame(original)
    } else {
        Written::Again(bibframe_to_marc(record, Some(&original)))
    })
}

/// Appends `record` to `out` as ISO 2709 MARC21, with what the export `added`. A note too
/// long for a field goes as several (docs/specs/marc/writing.md, item 8).
fn to_iso2709(
    record: &NewRecord,
    added: &Additions,
    limits: &Limits,
    out: &mut Vec<u8>,
) -> Result<(), ExportFailure> {
    let mut marc = match (written(record, limits)?, record.source.as_deref()) {
        // A record nobody changed goes out as the stored bytes: rewriting it would give
        // the same bytes, except for records the writer would refuse but readers accept (an
        // ISO 2709 delimiter inside a control field, as some LC records have).
        (Written::AsItCame(_), Some(source)) if added.is_empty() => {
            out.extend_from_slice(source);
            return Ok(());
        }
        (Written::AsItCame(record) | Written::Again(record), _) => record,
    };
    added.place(&mut marc, false);
    marc.split_long_notes(NoteBlock::Marc21);
    marc.write_iso2709(out).map_err(ExportFailure::Write)
}

/// What the staff's exports add to a record at the boundary: the authorities of its
/// publication (docs/specs/catalog/authorities.md, item 102), its deposit's `856`, its
/// subscriptions' summary holdings (docs/specs/serials/history-and-alerts.md, item 32) and
/// its imports' preserved cells as `887` (import-recipe.md, Keeping preserved cells and
/// lineage, point 8). The public readings of a record ([`marc_record`]: OAI-PMH, citations,
/// OPAC lists) take the `856` only, since `866 $x` is a staff note and preserved cells
/// are for the staff alone.
struct Additions {
    links: EditionLinks,
    deposit: Option<DepositLocator>,
    terms: UseTerms,
    holdings: Vec<HoldingsSummary>,
    preserved: Vec<[String; 2]>,
}

impl Additions {
    fn is_empty(&self) -> bool {
        self.links.is_empty()
            && self.deposit.is_none()
            && self.terms.is_empty()
            && self.holdings.is_empty()
            && self.preserved.is_empty()
    }

    /// Puts the additions in `record`. UNIMARC takes the `856` only: the authorities of the
    /// publication have no mapping to it yet, the summary holdings are MARC21 holdings fields, which UNIMARC's bibliographic format does not have, and
    /// `887` is a MARC21 field.
    fn place(&self, record: &mut Record, unimarc: bool) {
        if let Some(deposit) = &self.deposit {
            place(record, deposit, unimarc);
        }
        if !unimarc {
            self.links.place(record);
            self.terms.place(record);
            place_holdings(record, &self.holdings);
            place_preserved(record, &self.preserved);
        }
    }
}

fn additions<S: RecordSource + ?Sized>(
    source: &S,
    stored: &StoredRecord,
) -> Result<Additions, CatalogReadError> {
    let instance = stored.instance;
    Ok(Additions {
        links: EditionLinks::of(stored),
        deposit: locator(source, instance)?,
        terms: terms(source, instance)?,
        holdings: source.holdings(instance)?,
        preserved: source.preserved_cells(instance)?,
    })
}

/// Whether the model still says what `original` maps to.
fn unchanged(record: &NewRecord, original: &Record) -> bool {
    marc_to_bibframe(original, None).is_ok_and(|mapped| same_description(&mapped, record))
}

/// Every part of two records but their source. Destructured whole, so that a new part
/// cannot be forgotten here. A stored title nobody counted keeps the indicator of `a`, the
/// original (title-order.md, item 13).
fn same_description(a: &NewRecord, b: &NewRecord) -> bool {
    let NewRecord {
        work_title,
        work_description,
        hub,
        relations,
        classification,
        classification_scheme,
        summary,
        audience,
        languages,
        contributions,
        subjects,
        instance,
        items,
        source: _,
    } = a;
    *work_title == b.work_title
        && *work_description == b.work_description
        && *hub == b.hub
        && (b.instance.nonsort.instance.is_none()
            || instance.nonsort.instance == b.instance.nonsort.instance)
        && *relations == b.relations
        && *classification == b.classification
        && *classification_scheme == b.classification_scheme
        && *summary == b.summary
        && *audience == b.audience
        && *languages == b.languages
        && *contributions == b.contributions
        && *subjects == b.subjects
        && instance.title == b.instance.title
        && instance.description == b.instance.description
        && instance.edition == b.instance.edition
        && instance.place == b.instance.place
        && instance.publisher == b.instance.publisher
        && instance.date == b.instance.date
        && instance.extent == b.instance.extent
        && instance.series == b.instance.series
        && instance.identifiers == b.instance.identifiers
        && instance.notes.iter().map(|n| (n.kind, &n.text)).eq(b
            .instance
            .notes
            .iter()
            .map(|n| (n.kind, &n.text)))
        && instance.opac_hidden == b.instance.opac_hidden
        && *items == b.items
}

/// The branch and item type codes the Items of a MARC21 file refer to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemCodes {
    /// Home and holding branches.
    pub branches: BTreeSet<String>,
    /// Item types.
    pub item_types: BTreeSet<String>,
}

/// Reads a MARC21 file and collects the codes its Items refer to, so that they can be
/// created before importing it. Records that cannot be read or mapped are passed over:
/// the import reports them.
///
/// # Errors
///
/// When the input cannot be read.
pub fn item_codes<R: BufRead>(input: R, limits: Limits) -> Result<ItemCodes, std::io::Error> {
    let mut codes = ItemCodes::default();
    let mut reader = MarcReader::new(input, limits);
    while let Some(next) = reader.next_record() {
        let parsed = match next {
            Ok(parsed) => parsed,
            Err(elzevir_marc::ReadError::Io(error)) => return Err(error),
            Err(elzevir_marc::ReadError::Record { .. }) => continue,
        };
        let mut record = Record::from_ref(&parsed);
        record.marc21_to_utf8();
        let Ok(mapped) = marc_to_bibframe(&record, None) else {
            continue;
        };
        for item in mapped.items.into_marc() {
            codes.branches.insert(item.home_branch);
            codes.branches.insert(item.holding_branch);
            codes.item_types.insert(item.item_type);
        }
    }
    Ok(codes)
}
