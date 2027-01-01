// SPDX-License-Identifier: GPL-3.0-or-later
//! Full-file MARC preparation with a read-only view of the catalog.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, Read};

use elzevir_domain::catalog::{InstanceId, MatchRule};
use elzevir_domain::statement::{EntityKind, check_description};
use elzevir_marc::{
    Limits, MarcTextReader, MarcXmlReader, MrkLimits, ReadError, Record, XmlLimits,
};

use super::{
    FailedRecord, ImportError, ImportOptions, LeftInSource, MarcReader, RawPlace, RawRecord,
    RecordFailure, SourceLeft, encode_source, prepare,
};
use crate::catalog::{CatalogReadError, CatalogRefusal, ItemData, NewRecord, RecordItem};
use crate::hosts::own_control_number;
use crate::import_detection::{
    Detection, Evidence, ImportFormat, MAX_DETECTION_BYTES, detect_format, select_prepared,
};
use crate::matching::{Decision, ItemsDecision, MatchKey, RecordAction, decide, match_keys};

/// Maximum source size, including terminators.
pub const MAX_IMPORT_FILE_BYTES: usize = 512 * 1024 * 1024;
/// Maximum number of records inspected.
pub const MAX_IMPORT_RECORDS: u64 = 100_000;
/// Number of mapped records shown as samples.
pub const MAX_PREVIEW_RECORDS: usize = 3;

/// Read-only catalog queries used for predictions.
pub trait PreviewCatalog {
    /// Resolves Biblivre source identities and destination registries in this snapshot.
    ///
    /// # Errors
    /// Returns a catalog read failure.
    fn biblivre_scope(
        &self,
        _record: &NewRecord,
        _items: &[crate::catalog::NativeItem],
    ) -> Result<crate::matching::MatchScope, CatalogReadError> {
        Err(CatalogReadError(
            "this catalog cannot review Biblivre holdings".into(),
        ))
    }
    /// All matching Instances and affected catalog rows in this read snapshot.
    ///
    /// # Errors
    /// Returns a catalog read failure.
    fn scope(
        &self,
        record: &NewRecord,
        matching: &crate::matching::Matching,
        origin: Option<&str>,
    ) -> Result<crate::matching::MatchScope, CatalogReadError>;
    /// Whether a barcode already belongs to a stored item.
    ///
    /// # Errors
    /// Returns a catalog read failure.
    fn barcode_exists(&self, barcode: &str) -> Result<bool, CatalogReadError>;
    /// Checks the branch and policy codes required by the writer.
    ///
    /// # Errors
    /// Returns a catalog read failure.
    fn item_refusal(&self, item: &ItemData) -> Result<Option<CatalogRefusal>, CatalogReadError>;
}

/// A preparation stopped before reaching the end of the source.
#[derive(Debug, thiserror::Error)]
pub enum PreviewError {
    /// Format without a supported preparer.
    #[error("unsupported or inconclusive preview format: {0:?}")]
    Format(Detection),
    /// An input, structural or conversion stream failure.
    #[error(transparent)]
    Input(#[from] ImportError),
    /// A named preview limit was exceeded.
    #[error("preview limit exceeded: {0}")]
    Limit(&'static str),
    /// A needed read could not be completed.
    #[error(transparent)]
    Catalog(#[from] CatalogReadError),
    /// A recipe is invalid or cannot be applied to its selected record.
    #[error("{0}")]
    Edit(String),
    /// The selected spreadsheet could not be prepared.
    #[error(transparent)]
    Sheet(#[from] super::sheet::SheetError),
}

/// A mapped record sample, without the raw source.
pub struct PreviewSample {
    /// Zero-based source record index.
    pub index: u64,
    /// Work title.
    pub work: String,
    /// Instance title.
    pub instance: String,
    /// Items described by this record.
    pub items: usize,
    /// The prepared record, as the writer would receive it, for the Work, Instance
    /// and Item blocks of the review screen.
    pub record: Box<NewRecord>,
}

/// A blocking diagnostic in source order.
pub struct PreviewIssue {
    /// Zero-based record index.
    pub index: u64,
    /// Source byte offset of the record.
    pub offset: u64,
    /// Zero-based item position when applicable.
    pub item: Option<usize>,
    /// Reason for review or refusal.
    pub reason: String,
    /// Classification for localized diagnostics.
    pub kind: IssueKind,
}

/// What is wrong with a record of the file that cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Defect {
    /// The length it declares is not the one it has: a byte went missing, was added, or the
    /// mark of its end did.
    Length,
    /// The file ends in the middle of it.
    Cut,
    /// It is larger than one record, one field or one list of fields can be.
    TooLarge,
    /// Its text is not in UTF-8.
    Characters,
    /// It is not in the character set chosen for the file.
    Charset,
    /// It describes an authority, not a book.
    Authority,
    /// Its leader, its fields or its tags are malformed.
    Structure,
}

impl Defect {
    /// The defect `failure` is, when it is of the file and not of the description.
    #[must_use]
    pub const fn of(failure: &RecordFailure) -> Option<Self> {
        use elzevir_marc::{MrkProblem, RecordError, WriteError, XmlProblem};
        Some(match failure {
            RecordFailure::Unreadable(error) => match error {
                RecordError::LengthMismatch { .. } => Self::Length,
                RecordError::TooShort { .. } | RecordError::Truncated { .. } => Self::Cut,
                RecordError::TooLong { .. } | RecordError::TooManyFields { .. } => Self::TooLarge,
                _ => Self::Structure,
            },
            RecordFailure::NotInCharset => Self::Charset,
            RecordFailure::Xml(problem) => match problem {
                XmlProblem::Limit(_) => Self::TooLarge,
                XmlProblem::Invalid(what) | XmlProblem::Forbidden(what) => Self::named(what),
                XmlProblem::Input => Self::Structure,
            },
            RecordFailure::MarcText(problem) => match problem {
                MrkProblem::Limit(_) => Self::TooLarge,
                MrkProblem::Invalid(what) => Self::named(what),
                MrkProblem::Input => Self::Structure,
            },
            RecordFailure::Source(
                WriteError::FieldTooLong { .. } | WriteError::RecordTooLong { .. },
            ) => Self::TooLarge,
            RecordFailure::Source(_) => Self::Structure,
            _ => return None,
        })
    }

    /// The defect behind a fixed label of the readers.
    const fn named(what: &str) -> Self {
        match what.as_bytes() {
            b"XML character" | b"UTF-8 text" | b"UTF-8 reference" => Self::Characters,
            b"authority record" | b"authority leader" | b"record type" => Self::Authority,
            _ => Self::Structure,
        }
    }
}

/// Reason a preview requires review.
#[derive(Clone, Copy)]
pub enum IssueKind {
    /// The source record cannot be read at all; the operator may leave it out.
    Unreadable(Defect),
    /// Source record could not be converted or mapped.
    InvalidRecord,
    /// A prepared description failed validation.
    InvalidDescription,
    /// An item refers to a missing branch.
    UnknownBranch,
    /// An item refers to a missing type.
    UnknownItemType,
    /// An item failed another registry check.
    ItemRegistry,
    /// No barcode was supplied.
    MissingBarcode,
    /// The barcode is repeated in the source.
    RepeatedBarcode,
    /// The barcode already belongs to a catalog item.
    UsedBarcode,
    /// A possible match with an earlier zero-based source record.
    BatchMatch(u64),
}

pub(super) fn batch_match_reason(index: u64) -> String {
    format!("possible match within the batch with record {}", index + 1)
}

impl PreviewIssue {
    /// A record that cannot be read or mapped, with the reason.
    pub(super) fn refused(error: &FailedRecord) -> Self {
        Self {
            index: error.index,
            offset: error.offset,
            item: None,
            reason: error.failure.to_string(),
            kind: Defect::of(&error.failure)
                .map_or(IssueKind::InvalidRecord, IssueKind::Unreadable),
        }
    }
}

/// Results of inspecting the whole source against one catalog view.
pub struct PreviewReport {
    /// Provisional format and its evidence.
    pub detection: Detection,
    /// Total records read.
    pub read: u64,
    /// Records that passed conversion and mapping.
    pub prepared: u64,
    /// Items the selected matching action would submit.
    pub items: u64,
    /// First few prepared records.
    pub samples: Vec<PreviewSample>,
    /// Existing catalog candidates, indexed by source record.
    pub matches: Vec<(u64, InstanceId)>,
    /// Scope of each prepared unit, in submission order.
    pub scopes: Vec<(u64, crate::matching::MatchScope)>,
    /// All blocking diagnostics.
    pub issues: Vec<PreviewIssue>,
    /// What would stay only in the source records.
    pub left: LeftInSource,
    /// Records not looked for in the catalog, when the match is by control number, for having
    /// no number of their own or not saying whose it is (MARC 001 and 003).
    pub uncompared: u64,
}

/// Prepares a MARC stream against an existing catalog or an empty catalog.
///
/// # Errors
/// Returns format, stream, limit and catalog read errors.
pub fn preview(
    input: impl BufRead,
    catalog: Option<&dyn PreviewCatalog>,
    options: &ImportOptions,
) -> Result<PreviewReport, PreviewError> {
    preview_page(input, catalog, options, 0)
}

/// Validates the whole input and returns samples starting at the selected record.
///
/// # Errors
/// Reports the same preparation errors as [`preview`].
pub fn preview_page(
    input: impl BufRead,
    catalog: Option<&dyn PreviewCatalog>,
    options: &ImportOptions,
    from: u64,
) -> Result<PreviewReport, PreviewError> {
    let mut inspection = inspection(catalog, options, from);
    inspection.report.detection = scan(input, options.limits, |record| inspection.record(record))?;
    Ok(inspection.report)
}

/// Reviews fully mapped native records against the same catalog prediction rules.
///
/// # Errors
/// Returns a catalog read failure.
pub fn preview_table(
    table: &super::sheet::PreparedTable,
    catalog: Option<&dyn PreviewCatalog>,
    options: &ImportOptions,
    from: u64,
) -> Result<PreviewReport, PreviewError> {
    let mut inspection = inspection(catalog, options, from);
    inspection.report.detection = Detection {
        format: ImportFormat::Delimited,
        evidence: Evidence::DelimitedRows,
    };
    for (index, row) in table.records().iter().enumerate() {
        inspection.report.read += 1;
        let place = RawPlace {
            index: index as u64,
            offset: row.offset,
        };
        inspection.prepared(place, &row.record, None)?;
    }
    Ok(inspection.report)
}

fn inspection<'a>(
    catalog: Option<&'a dyn PreviewCatalog>,
    options: &'a ImportOptions,
    from: u64,
) -> Inspection<'a> {
    Inspection {
        options,
        catalog,
        from,
        keys: BTreeMap::new(),
        controls: BTreeSet::new(),
        tombos: BTreeSet::new(),
        barcodes: BTreeSet::new(),
        report: PreviewReport {
            detection: Detection {
                format: ImportFormat::Unknown,
                evidence: Evidence::Inconclusive,
            },
            read: 0,
            prepared: 0,
            items: 0,
            samples: Vec::new(),
            scopes: Vec::new(),
            matches: Vec::new(),
            issues: Vec::new(),
            left: LeftInSource::default(),
            uncompared: 0,
        },
    }
}

pub(super) fn scan(
    input: impl BufRead,
    limits: Limits,
    visit: impl FnMut(Result<RawRecord, FailedRecord>) -> Result<(), PreviewError>,
) -> Result<Detection, PreviewError> {
    scan_as(input, limits, None, visit)
}

pub(super) fn scan_as(
    mut input: impl BufRead,
    limits: Limits,
    selected: Option<ImportFormat>,
    mut visit: impl FnMut(Result<RawRecord, FailedRecord>) -> Result<(), PreviewError>,
) -> Result<Detection, PreviewError> {
    let mut prefix = Vec::new();
    input
        .by_ref()
        .take(MAX_DETECTION_BYTES as u64)
        .read_to_end(&mut prefix)
        .map_err(ImportError::Io)?;
    let mut detection = preview_format(detect_format(&prefix), selected)?;
    let input = prefix.as_slice().chain(input);
    let mut index = 0;
    let mut visit = |index, value| {
        if index >= MAX_IMPORT_RECORDS {
            return Err(PreviewError::Limit("record count"));
        }
        visit(value)
    };
    if detection.evidence == Evidence::EmptyInput && detection.format != ImportFormat::KohaSqlDump {
        return verify_empty(input).map(|()| detection);
    }
    match detection.format {
        ImportFormat::Iso2709 => {
            let mut reader = MarcReader::new(input.take(MAX_IMPORT_FILE_BYTES as u64 + 1), limits);
            loop {
                let record = match reader.next_record() {
                    Some(Ok(record)) => {
                        let bytes = record.as_bytes().to_vec();
                        Ok(RawRecord {
                            text: None,
                            index,
                            offset: reader.record_offset(),
                            bytes,
                        })
                    }
                    Some(Err(ReadError::Record { offset, error, .. })) => {
                        Err(RawPlace { index, offset }.failed(RecordFailure::Unreadable(error)))
                    }
                    Some(Err(ReadError::Io(error))) => return Err(ImportError::Io(error).into()),
                    None => {
                        check_bytes(reader.offset())?;
                        break;
                    }
                };
                check_bytes(reader.offset())?;
                visit(index, record)?;
                index += 1;
            }
        }
        ImportFormat::MarcXml => scan_xml(input, &mut visit)?,
        ImportFormat::MarcText => scan_mnemonic(input, &mut visit)?,
        ImportFormat::KohaSqlDump => {
            let records = super::koha_sql::with_originals(input).map_err(ImportError::from)?;
            if !records.is_empty() {
                detection.evidence = Evidence::KohaCatalogTables;
            }
            for (index, row) in records.into_iter().enumerate() {
                let offset = row.offset;
                let place = RawPlace {
                    index: index as u64,
                    offset,
                };
                visit(
                    place.index,
                    encode_source(
                        &row.record,
                        place,
                        super::TextOriginal {
                            bytes: row.xml,
                            declared: row.declares_utf8,
                            serialization: "MARCXML",
                        },
                    ),
                )?;
            }
        }
        _ => return Err(PreviewError::Format(detection)),
    }
    Ok(detection)
}

/// Reads every record of a MARCXML document; one that cannot be read is visited as a failure
/// and the next ones still come. What is wrong with the document itself ends the reading.
fn scan_xml(
    input: impl BufRead,
    visit: &mut impl FnMut(u64, Result<RawRecord, FailedRecord>) -> Result<(), PreviewError>,
) -> Result<(), PreviewError> {
    let mut reader = MarcXmlReader::new(input, XmlLimits::default());
    for index in 0.. {
        let Some(next) = reader.next() else { break };
        let place = RawPlace {
            index,
            offset: reader.record_offset(),
        };
        let record = match next {
            Ok(record) => {
                let text = super::TextOriginal {
                    bytes: reader.take_record_bytes(),
                    serialization: "MARCXML",
                    declared: reader.declares_utf8(),
                };
                encode_source(&record, place, text)
            }
            Err(error) if reader.skip_record(error) => {
                Err(place.failed(RecordFailure::Xml(error.problem)))
            }
            Err(error) => return Err(ImportError::from(error).into()),
        };
        visit(index, record)?;
    }
    Ok(())
}

/// As [`scan_xml`], for the mnemonic text of `MarcEdit`.
fn scan_mnemonic(
    input: impl BufRead,
    visit: &mut impl FnMut(u64, Result<RawRecord, FailedRecord>) -> Result<(), PreviewError>,
) -> Result<(), PreviewError> {
    let mut reader = MarcTextReader::new(input, MrkLimits::default());
    for index in 0.. {
        let Some(next) = reader.next() else { break };
        let record = match next {
            Ok(record) => {
                let place = RawPlace {
                    index,
                    offset: reader.record_offset(),
                };
                let text = super::TextOriginal {
                    bytes: reader.take_record_bytes(),
                    serialization: "MRK",
                    declared: false,
                };
                encode_source(&record, place, text)
            }
            Err(error) if reader.skip_record(error) => {
                let offset = reader.record_offset();
                Err(RawPlace { index, offset }.failed(RecordFailure::MarcText(error.problem)))
            }
            Err(error) => return Err(ImportError::from(error).into()),
        };
        visit(index, record)?;
    }
    Ok(())
}

pub(super) fn scan_text(
    records: impl Iterator<Item = Result<(Record, u64, super::TextOriginal), ImportError>>,
    visit: &mut impl FnMut(u64, Result<RawRecord, FailedRecord>) -> Result<(), PreviewError>,
) -> Result<(), PreviewError> {
    for (index, row) in (0..).zip(records) {
        let (record, offset, text) = row?;
        visit(
            index,
            encode_source(&record, RawPlace { index, offset }, text),
        )?;
    }
    Ok(())
}

fn preview_format(
    detected: Detection,
    selected: Option<ImportFormat>,
) -> Result<Detection, PreviewError> {
    if detected.format == ImportFormat::KohaFullBackup {
        return Err(ImportError::from(super::koha_sql::DumpError {
            offset: 0,
            problem: super::koha_sql::DumpProblem::FullBackup,
        })
        .into());
    }
    if selected.is_some() {
        select_prepared(detected, selected).ok_or(PreviewError::Format(detected))
    } else {
        Ok(detected)
    }
}

fn verify_empty(input: impl BufRead) -> Result<(), PreviewError> {
    // Recheck the provisional empty classification through EOF.
    let mut input = input.take(MAX_IMPORT_FILE_BYTES as u64 + 1);
    loop {
        let bytes = input.fill_buf().map_err(ImportError::Io)?;
        if bytes.is_empty() {
            return check_bytes(MAX_IMPORT_FILE_BYTES as u64 + 1 - input.limit());
        }
        if !bytes.iter().all(u8::is_ascii_whitespace) {
            return Err(PreviewError::Format(Detection {
                format: ImportFormat::Unknown,
                evidence: Evidence::Inconclusive,
            }));
        }
        let count = bytes.len();
        input.consume(count);
    }
}

fn check_bytes(bytes: u64) -> Result<(), PreviewError> {
    if bytes > MAX_IMPORT_FILE_BYTES as u64 {
        return Err(PreviewError::Limit("input bytes"));
    }
    Ok(())
}

struct Inspection<'a> {
    options: &'a ImportOptions,
    catalog: Option<&'a dyn PreviewCatalog>,
    from: u64,
    keys: BTreeMap<MatchKey, u64>,
    controls: BTreeSet<(String, String)>,
    tombos: BTreeSet<String>,
    barcodes: BTreeSet<String>,
    report: PreviewReport,
}

impl Inspection<'_> {
    fn issue(
        &mut self,
        place: RawPlace,
        item: Option<usize>,
        kind: IssueKind,
        reason: impl Into<String>,
    ) {
        self.report.issues.push(PreviewIssue {
            index: place.index,
            offset: place.offset,
            item,
            reason: reason.into(),
            kind,
        });
    }

    fn record(&mut self, raw: Result<RawRecord, FailedRecord>) -> Result<(), PreviewError> {
        self.report.read += 1;
        let prepared = raw.and_then(|raw| {
            let (place, mapped) = prepare(raw, self.options);
            mapped
                .map(|record| (place, record))
                .map_err(|error| place.failed(error))
        });
        let (place, (record, left)) = match prepared {
            Ok(record) => record,
            Err(error) => {
                self.report.issues.push(PreviewIssue::refused(&error));
                return Ok(());
            }
        };
        self.prepared(place, &record, Some(&left))
    }

    fn prepared(
        &mut self,
        place: RawPlace,
        record: &NewRecord,
        left: Option<&SourceLeft>,
    ) -> Result<(), PreviewError> {
        self.report.prepared += 1;
        if self
            .options
            .matching
            .is_some_and(|matching| matching.rule == MatchRule::ControlNumber)
            && own_control_number(&record.instance.description.statements)
                .is_none_or(|own| own.agency.is_none())
        {
            self.report.uncompared += 1;
        }
        if place.index >= self.from && self.report.samples.len() < MAX_PREVIEW_RECORDS {
            self.report.samples.push(PreviewSample {
                index: place.index,
                work: record.work_title.clone(),
                instance: record.instance.title.clone(),
                items: record.items.len(),
                record: Box::new(record.clone()),
            });
        }
        let decision = if let crate::catalog::RecordItems::Biblivre { biblivre } = &record.items {
            self.biblivre(place, record, biblivre)?
        } else {
            self.predict(place, record)?
        };
        if decision.record != RecordAction::Ignore {
            if let Some(left) = left {
                self.report.left.add_fields(left);
            }
            for (kind, description) in [
                (EntityKind::Work, &record.work_description),
                (EntityKind::Instance, &record.instance.description),
            ] {
                if let Err(error) = check_description(kind, description) {
                    self.issue(
                        place,
                        None,
                        IssueKind::InvalidDescription,
                        error.to_string(),
                    );
                }
            }
        }
        if decision.items != ItemsDecision::Ignore {
            if let Some(left) = left {
                self.report.left.add_prices(place.index, left);
            }
            self.report.items += record.items.len() as u64;
            for (position, item) in record.items.entries().enumerate() {
                match item {
                    RecordItem::Marc(item) => self.item(place, position, item, decision.items)?,
                    RecordItem::Native(item) => {
                        if let Some(barcode) = &item.fields.barcode {
                            self.barcode(place, position, barcode, decision.items)?;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    fn biblivre(
        &mut self,
        place: RawPlace,
        record: &NewRecord,
        items: &[crate::catalog::NativeItem],
    ) -> Result<Decision, CatalogReadError> {
        let scope = match self.catalog {
            Some(catalog) => catalog.biblivre_scope(record, items)?,
            None => crate::matching::MatchScope {
                conflict: Some(
                    "Biblivre requires destination library and policy registries".into(),
                ),
                ..Default::default()
            },
        };
        if let Some(control) = crate::matching::source_control_number(record)
            && !self.controls.insert(control)
        {
            self.issue(
                place,
                None,
                IssueKind::InvalidRecord,
                "duplicate Biblivre control number in this batch",
            );
        }
        for (position, item) in items.iter().enumerate() {
            if let Some(number) = &item.fields.inventory_number
                && !self.tombos.insert(number.clone())
            {
                self.issue(
                    place,
                    Some(position),
                    IssueKind::InvalidRecord,
                    format!("duplicate Biblivre tombo {number} in this batch"),
                );
            }
        }
        let action = match scope.result() {
            crate::matching::MatchResult::Unique(id) => {
                self.report.matches.push((place.index, id));
                RecordAction::Ignore
            }
            crate::matching::MatchResult::Absent => RecordAction::CreateNew,
            result => {
                let message = match result {
                    crate::matching::MatchResult::Conflict(reason) => reason,
                    _ => "ambiguous Biblivre control number",
                };
                self.issue(place, None, IssueKind::InvalidRecord, message);
                RecordAction::Ignore
            }
        };
        self.report.items += items.len().saturating_sub(scope.existing_tombos.len()) as u64;
        self.report.scopes.push((place.index, scope));
        // The profile has already reviewed every tombo including exemplars without barcodes.
        Ok(Decision {
            record: action,
            items: ItemsDecision::Ignore,
        })
    }

    fn predict(
        &mut self,
        place: RawPlace,
        record: &NewRecord,
    ) -> Result<Decision, CatalogReadError> {
        let Some(matching) = self.options.matching else {
            return Ok(Decision {
                record: RecordAction::CreateNew,
                items: ItemsDecision::Add,
            });
        };
        let mut earlier = None;
        let scope = self
            .catalog
            .map(|catalog| catalog.scope(record, &matching, self.options.origin.as_deref()))
            .transpose()?
            .unwrap_or_default();
        let stored = match scope.result() {
            crate::matching::MatchResult::Unique(id) => Some(id),
            crate::matching::MatchResult::Absent => None,
            result => {
                let reason = match result {
                    crate::matching::MatchResult::Conflict(reason) => reason,
                    _ => "multiple candidate Instances",
                };
                self.issue(place, None, IssueKind::InvalidDescription, reason);
                None
            }
        };
        self.report.scopes.push((place.index, scope));
        for key in match_keys(record)
            .into_iter()
            .filter(|key| key.rule == matching.rule)
        {
            let first = *self.keys.entry(key).or_insert(place.index);
            if first != place.index {
                earlier = earlier.into_iter().chain([first]).min();
            }
        }
        if let Some(instance) = stored {
            self.report.matches.push((place.index, instance));
        }
        if let Some(index) = earlier {
            self.issue(
                place,
                None,
                IssueKind::BatchMatch(index),
                batch_match_reason(index),
            );
        }
        let matched = stored.is_some() || earlier.is_some();
        let mut decision = decide(&matching, matched);
        if !matched && decision.record == RecordAction::Ignore {
            decision.items = ItemsDecision::Ignore;
        }
        Ok(decision)
    }

    fn item(
        &mut self,
        place: RawPlace,
        position: usize,
        item: &ItemData,
        action: ItemsDecision,
    ) -> Result<(), CatalogReadError> {
        let refusal = match self.catalog {
            Some(catalog) => catalog.item_refusal(item)?,
            None => Some(CatalogRefusal::UnknownBranch(String::new())),
        };
        let reason = match refusal {
            Some(CatalogRefusal::UnknownBranch(_)) => {
                Some((IssueKind::UnknownBranch, "unknown branch"))
            }
            Some(CatalogRefusal::UnknownItemType(_)) => {
                Some((IssueKind::UnknownItemType, "unknown item type"))
            }
            Some(_) => Some((IssueKind::ItemRegistry, "item registry refusal")),
            None => None,
        };
        if let Some((kind, reason)) = reason {
            self.issue(place, Some(position), kind, reason);
        }
        let Some(barcode) = &item.barcode else {
            self.issue(
                place,
                Some(position),
                IssueKind::MissingBarcode,
                "missing barcode",
            );
            return Ok(());
        };
        self.barcode(place, position, barcode, action)
    }

    fn barcode(
        &mut self,
        place: RawPlace,
        position: usize,
        barcode: &str,
        action: ItemsDecision,
    ) -> Result<(), CatalogReadError> {
        let repeated = !self.barcodes.insert(barcode.to_owned());
        if action != ItemsDecision::Replace {
            if repeated {
                self.issue(
                    place,
                    Some(position),
                    IssueKind::RepeatedBarcode,
                    "barcode already present in the batch",
                );
            }
            if let Some(catalog) = self.catalog
                && catalog.barcode_exists(barcode)?
            {
                self.issue(
                    place,
                    Some(position),
                    IssueKind::UsedBarcode,
                    "barcode already in use",
                );
            }
        }
        Ok(())
    }
}
