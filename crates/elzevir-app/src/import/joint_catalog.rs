// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded bibliographic projection for a joint native transaction.
use super::{
    ImportOptions,
    preview::{self, PreviewError},
};
use crate::{catalog::NewRecord, koha_types::TypeTranslations};
use serde::{Deserialize, Serialize};

#[path = "joint_catalog_relational.rs"]
mod relational;
pub use relational::{PageRows, RelationalMapping};

/// Source-key window of a resumable catalog run.
#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    /// Descriptions committed before this window.
    pub committed: usize,
    /// Exclusive end of the current window.
    pub end: usize,
    /// Total descriptions in the verified member.
    pub total: usize,
    /// Item keys without a barcode across the source when preserving SQL NULL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_without_barcode: Option<usize>,
}

/// Cursor transition authorized for the same native transaction as the families.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Checkpoint {
    /// Private staged source-set identifier.
    pub batch: String,
    /// Digest of the immutable source, revision and mapping.
    pub selection: String,
    /// Expected and next cursor.
    pub page: Page,
}

/// Mapped SQL identities alongside a native unit, in its item order.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct SourceKeys {
    /// The operator accepts repeated MARC controls under distinct relational keys.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_shared_control_numbers: bool,
    /// The operator approved native items with SQL NULL barcodes in this binding.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub preserve_null_barcodes: bool,
    /// Opaque source description identity.
    pub description: String,
    /// Opaque source item identities.
    pub items: Vec<String>,
}

/// A native projection with its optional relational provenance.
#[derive(Clone, PartialEq, Eq, Serialize)]
pub struct Unit {
    /// Complete native record and original evidence.
    #[serde(flatten)]
    pub record: NewRecord,
    /// Separate source keys when the description and items come from tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keys: Option<SourceKeys>,
}

/// Physical projection selected for the staged member.
#[derive(Clone, Copy)]
pub enum Binding<'a> {
    /// A standalone record stream.
    Direct,
    /// A text COPY column.
    Copy(&'a super::postgres::RecordColumn),
    /// MARCXML descriptions and external holdings in two SQL tables.
    Relational(&'a RelationalMapping),
}

/// Bound the member held for one atomic confirmation.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Count of bibliographic units permitted in one transaction.
pub const MAX_RECORDS: usize = 1024;

/// Native bibliographic units and institution observation approved together.
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    /// Ordered native records, including their source evidence.
    pub records: Vec<Unit>,
    /// Cursor advanced by a paged catalog write.
    pub checkpoint: Option<Checkpoint>,
    /// Reviewed state before creating any selected class.
    pub stamp: String,
}

impl std::fmt::Debug for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Command")
            .field("record_count", &self.records.len())
            .finish_non_exhaustive()
    }
}

/// Count serialized projection bytes without retaining another copy.
struct Budget(usize);
impl std::io::Write for Budget {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0 = self
            .0
            .checked_sub(bytes.len())
            .ok_or_else(|| std::io::Error::other("projection too large"))?;
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Counts free of titles and personal identifiers.
#[derive(Serialize)]
pub struct Review {
    /// Progress for resumable confirmations.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<Page>,
    /// New bibliographic descriptions.
    pub create: usize,
    /// Source identities already present with the same original.
    pub previously_imported: usize,
    /// Identified occurrences without a compatible existing or selected authority.
    pub pending_headings: usize,
    /// Distinct scoped control numbers shared with another description at review.
    pub shared_control_numbers: usize,
    /// Items in new bibliographic descriptions.
    pub items: usize,
    /// Selected items whose mapped barcode remains absent, including on replay.
    pub without_barcode: usize,
}

/// Decode all units with the standard bibliographic readers and mapping.
/// # Errors
/// Refuses the entire projection on invalid records, ambiguous identities or excessive size.
pub fn project(
    bytes: &[u8],
    origin: &str,
    translations: TypeTranslations,
) -> Result<Vec<NewRecord>, String> {
    project_member(bytes, None, origin, translations)
}

/// Project records from the whole member or from one explicitly mapped COPY column.
/// # Errors
/// Rejects incomplete input, ambiguous cells and excessive aggregate projection size.
pub fn project_member(
    bytes: &[u8],
    copy: Option<&super::postgres::RecordColumn>,
    origin: &str,
    translations: TypeTranslations,
) -> Result<Vec<NewRecord>, String> {
    project_units(
        bytes,
        copy.map_or(Binding::Direct, Binding::Copy),
        origin,
        translations,
    )
    .map(|units| units.into_iter().map(|u| u.record).collect())
}

/// Prepare a complete bounded native selection before entering the writer.
/// # Errors
/// Refuses invalid bindings or incomplete projections.
pub fn project_units(
    bytes: &[u8],
    binding: Binding<'_>,
    origin: &str,
    translations: TypeTranslations,
) -> Result<Vec<Unit>, String> {
    if bytes.len() > MAX_BYTES {
        return Err("joint catalog byte limit exceeded".into());
    }
    project_with(origin, translations, |visit| {
        if let Binding::Relational(mapping) = binding {
            mapping.visit(bytes, |raw, keys| {
                visit(Ok(raw), Some(keys)).map_err(projection_error)
            })?;
        } else if let Binding::Copy(copy) = binding {
            for (index, cell) in copy.read(bytes, MAX_RECORDS)?.into_iter().enumerate() {
                let row = index + 1;
                let mut seen = false;
                preview::scan_text(super::xml_records(cell.as_slice()), &mut |_, record| {
                    if seen {
                        return Err(PreviewError::Edit(
                            "multiple bibliographic records in COPY cell".into(),
                        ));
                    }
                    seen = true;
                    visit(record, None)
                })
                .map_err(|e| format!("bibliographic COPY row {row}: {}", projection_error(e)))?;
                if !seen {
                    return Err(format!("empty bibliographic COPY cell at row {row}"));
                }
            }
        } else {
            preview::scan(bytes, elzevir_marc::Limits::default(), |r| visit(r, None))
                .map_err(projection_error)?;
        }
        Ok(())
    })
}

/// Prepare a window of relational families using the normal native projection.
/// # Errors
/// Refuses invalid records and oversized projections.
pub fn project_page(
    rows: PageRows,
    origin: &str,
    translations: TypeTranslations,
) -> Result<Vec<Unit>, String> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    project_with(origin, translations, |visit| {
        rows.visit(|raw, keys| visit(Ok(raw), Some(keys)).map_err(projection_error))
    })
}

type Visitor<'a> = dyn FnMut(
        Result<super::RawRecord, super::FailedRecord>,
        Option<SourceKeys>,
    ) -> Result<(), PreviewError>
    + 'a;

fn project_with(
    origin: &str,
    translations: TypeTranslations,
    scan: impl FnOnce(&mut Visitor<'_>) -> Result<(), String>,
) -> Result<Vec<Unit>, String> {
    let options = ImportOptions {
        origin: Some(origin.into()),
        translations,
        ..Default::default()
    };
    let mut records = Vec::new();
    let mut budget = Budget(64 * 1024 * 1024);
    let mut visit = |raw: Result<super::RawRecord, super::FailedRecord>,
                     keys: Option<SourceKeys>| {
        if records.len() >= MAX_RECORDS {
            return Err(PreviewError::Limit("joint catalog record count"));
        }
        let raw = raw.map_err(|r| {
            PreviewError::Edit(format!("invalid bibliographic record {}", r.index + 1))
        })?;
        let (place, record) = super::prepare(raw, &options);
        let (record, _) = record.map_err(|_| {
            PreviewError::Edit(format!("invalid bibliographic record {}", place.index + 1))
        })?;
        let source = elzevir_marc::RecordRef::parse(
            record.source.as_deref().unwrap_or_default(),
            &options.limits,
        )
        .map_err(|_| PreviewError::Edit("missing bibliographic source".into()))?;
        for tag in [*b"001", *b"003"] {
            if source.fields_with_tag(elzevir_marc::Tag::new(tag)).count() > 1 {
                return Err(PreviewError::Edit(format!(
                    "ambiguous control fields in record {}",
                    place.index + 1
                )));
            }
        }
        let unit = Unit { record, keys };
        serde_json::to_writer(&mut budget, &unit)
            .map_err(|_| PreviewError::Limit("joint catalog projection bytes"))?;
        records.push(unit);
        Ok(())
    };
    scan(&mut visit)?;
    if records.is_empty() {
        return Err("empty joint catalog member".into());
    }
    Ok(records)
}

fn projection_error(error: PreviewError) -> String {
    match error {
        PreviewError::Edit(s) => s,
        PreviewError::Limit(l) => format!("limit exceeded: {l}"),
        _ => "invalid joint catalog member".into(),
    }
}
