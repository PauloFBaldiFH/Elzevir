// SPDX-License-Identifier: GPL-3.0-or-later
//! Bounded bibliographic projection for a joint native transaction.
use super::{
    ImportOptions,
    preview::{self, PreviewError},
};
use crate::{catalog::NewRecord, koha_types::TypeTranslations};
use serde::Serialize;

/// Bound the member held for one atomic confirmation.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Count of bibliographic units permitted in one transaction.
pub const MAX_RECORDS: usize = 1024;

/// Native bibliographic units and institution observation approved together.
#[derive(Clone, PartialEq, Eq)]
pub struct Command {
    /// Ordered native records, including their source evidence.
    pub records: Vec<NewRecord>,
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
    /// New bibliographic descriptions.
    pub create: usize,
    /// Source identities already present with the same original.
    pub previously_imported: usize,
    /// Identified occurrences without a compatible existing or selected authority.
    pub pending_headings: usize,
    /// Items in new bibliographic descriptions.
    pub items: usize,
}

/// Decode all units with the standard bibliographic readers and mapping.
/// # Errors
/// Refuses the entire projection on invalid records, ambiguous identities or excessive size.
pub fn project(
    bytes: &[u8],
    origin: &str,
    translations: TypeTranslations,
) -> Result<Vec<NewRecord>, String> {
    if bytes.len() > MAX_BYTES {
        return Err("joint catalog byte limit exceeded".into());
    }
    let options = ImportOptions {
        origin: Some(origin.into()),
        translations,
        ..Default::default()
    };
    let mut records = Vec::new();
    let mut budget = Budget(64 * 1024 * 1024);
    preview::scan(bytes, options.limits, |raw| {
        if records.len() >= MAX_RECORDS {
            return Err(PreviewError::Limit("joint catalog record count"));
        }
        let raw = raw.map_err(|r| {
            PreviewError::Edit(format!("invalid bibliographic record {}", r.index + 1))
        })?;
        let (place, record) = super::prepare(raw, &options);
        let record = record.map_err(|_| {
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
        serde_json::to_writer(&mut budget, &record)
            .map_err(|_| PreviewError::Limit("joint catalog projection bytes"))?;
        records.push(record);
        Ok(())
    })
    .map_err(|e| match e {
        PreviewError::Edit(s) => s,
        PreviewError::Limit(l) => format!("limit exceeded: {l}"),
        _ => "invalid joint catalog member".into(),
    })?;
    if records.is_empty() {
        return Err("empty joint catalog member".into());
    }
    Ok(records)
}
