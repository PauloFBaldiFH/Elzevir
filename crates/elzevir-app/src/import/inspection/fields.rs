// SPDX-License-Identifier: GPL-3.0-or-later
//! Position-by-position review of one verified description table.
use super::{Delimiter, Encoding, Report, Scope, TableReader, evidence};
use crate::import::sheet::DescriptionMapping;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::BufRead;

pub(super) const VERSION: u8 = 1;

/// Operator choices in original column order. No source labels or cell values.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub(super) version: u8,
    /// Binds the review to one verified source and interpretation.
    pub binding_sha256: String,
    /// One destination, pending decision or preservation per column.
    pub targets: Vec<String>,
}

impl Plan {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 64 * 1024 {
            return Err("field plan exceeds its byte limit".into());
        }
        serde_json::from_slice(bytes).map_err(|_| "invalid field plan".into())
    }
}

/// Disposition of this read-only rehearsal.
#[derive(Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// At least one field still needs a choice.
    Pending,
    /// The native description requires a Work title.
    MissingTitle,
    /// A row failed or there were no descriptions.
    Refused,
    /// All nonblank rows passed native validation.
    Checked,
}

/// Counts for a complete scan. No row is submitted to a writer.
#[derive(Serialize)]
pub struct Review {
    /// Current decisions, including pending choices.
    pub plan: Plan,
    /// Result after the last row.
    pub status: Status,
    /// Rows passing the native checks.
    pub valid: u64,
    /// Rows failing the native checks.
    pub invalid: u64,
    /// First failed logical row, including the header.
    pub first_invalid: Option<u64>,
    /// Rows with only empty or whitespace cells.
    pub blank: u64,
    /// Nonempty cells explicitly left in the original alone.
    pub preserved_cells: u64,
}

impl Review {
    fn observe(&mut self, number: u64, cells: &[String], mapping: &DescriptionMapping) {
        self.preserved_cells += self
            .plan
            .targets
            .iter()
            .zip(cells)
            .filter(|(name, value)| *name == "preserve" && !value.is_empty())
            .count() as u64;
        if cells.iter().all(|s| s.trim().is_empty()) {
            self.blank += 1;
        } else if matches!(self.status, Status::Checked) {
            if mapping.accepts(cells) {
                self.valid += 1;
            } else {
                self.invalid += 1;
                self.first_invalid.get_or_insert(number);
            }
        }
    }
}

pub(super) fn inspect(
    input: impl BufRead,
    delimiter: Delimiter,
    scope: Scope<'_>,
    member: usize,
    supplied: Option<Plan>,
) -> Result<Report, String> {
    let binding = serde_json::to_vec(&(
        "description-fields",
        VERSION,
        evidence::VERSION,
        evidence::DEFINITION,
        elzevir_data::bibframe::ontology().source_sha256,
        scope.batch,
        scope.revision,
        scope.origin,
        scope.manifest_sha256,
        member,
        delimiter,
    ))
    .map_err(|_| "cannot bind field plan")?;
    let binding_sha256 = format!("{:x}", Sha256::digest(binding));
    let mut rows =
        TableReader::new(input, delimiter, Encoding::Utf8).map_err(|_| "cannot open table")?;
    let header = rows
        .next()
        .ok_or("missing table header")?
        .map_err(|_| "cannot read header")?;
    let plan = supplied.unwrap_or_else(|| Plan {
        version: VERSION,
        binding_sha256: binding_sha256.clone(),
        targets: vec!["pending".into(); header.cells.len()],
    });
    if plan.version != VERSION
        || plan.binding_sha256 != binding_sha256
        || plan.targets.len() != header.cells.len()
    {
        return Err("field plan does not match this review".into());
    }
    let mapping = DescriptionMapping::compile(&plan.targets)
        .ok_or("invalid or repeated description target")?;
    let status = if plan.targets.iter().any(|s| s == "pending") {
        Status::Pending
    } else if !plan.targets.iter().any(|s| s == "Work.title") {
        Status::MissingTitle
    } else {
        Status::Checked
    };
    let mut fields = Review {
        plan,
        status,
        valid: 0,
        invalid: 0,
        first_invalid: None,
        blank: 0,
        preserved_cells: 0,
    };
    let input = std::iter::once(Ok(header.cells)).chain(rows.map(|row| {
        row.map(|r| {
            fields.observe(r.number, &r.cells, &mapping);
            r.cells
        })
    }));
    let inventory = evidence::analyze(input).map_err(|e| e.to_string())?;
    if matches!(fields.status, Status::Checked) && (fields.valid == 0 || fields.invalid > 0) {
        fields.status = Status::Refused;
    }
    Ok(Report::Columns {
        delimiter,
        inventory,
        fields: Some(Box::new(fields)),
    })
}
