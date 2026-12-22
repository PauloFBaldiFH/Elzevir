// SPDX-License-Identifier: GPL-3.0-or-later
//! Explicit private projection onto the native patron model.
mod marc;
use super::table::{Delimiter, Encoding, TableReader};
use crate::patrons::{PatronFields, ReadingHistory, checked_patron};
use elzevir_domain::{
    catalog::BranchId,
    patron::{Cpf, PatronCategoryId},
};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
};

/// Largest source for a single transactional patron submission.
pub const MAX_BYTES: usize = 8 * 1024 * 1024;
/// Largest number of registrations in one transaction.
pub const MAX_ROWS: usize = 4096;

/// Reviewed positional assignment. Omission is explicit, including for sensitive columns.
#[derive(Copy, Clone, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Column {
    ExternalId,
    Cardnumber,
    Surname,
    FirstName,
    Email,
    Cpf,
    Phone,
    Address,
    DateOfBirth,
    Expires,
    StaffNote,
    Omit,
}

/// Versioned instructions without any source cell values.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    version: u8,
    /// SHA-256 of the member bound to this mapping.
    pub source_sha256: String,
    /// Source system of this identifier, scoped by the source-set origin.
    pub agency: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delimiter: Option<Delimiter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    encoding: Option<Encoding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    marc: Option<marc::Mapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    copy: Option<super::sql_rows::CopyColumns>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mariadb: Option<super::inspection::MariaDbColumns>,
    branch: BranchId,
    category: PatronCategoryId,
    enrolled: Date,
    columns: Vec<Column>,
}

impl Plan {
    /// Whether reading this recipe requires full mixed-source access.
    #[must_use]
    pub fn is_mixed_source(&self) -> bool {
        self.copy.is_some() || self.mariadb.is_some()
    }

    /// Read a bounded mapping, requiring one decision for every column and all required fields.
    /// # Errors
    /// Returned messages omit recipe content.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > 64 * 1024 {
            return Err("patron plan too large".into());
        }
        let plan: Self = serde_json::from_slice(bytes).map_err(|e| {
            format!(
                "invalid patron plan at line {}, column {}",
                e.line(),
                e.column()
            )
        })?;
        let columns: BTreeSet<_> = plan
            .columns
            .iter()
            .copied()
            .filter(|c| *c != Column::Omit)
            .collect();
        if plan.version != 1
            || plan.branch.0 < 1
            || plan.category.0 < 1
            || plan.source_sha256.len() != 64
            || !plan
                .source_sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || plan.agency.is_empty()
            || plan.agency.len() > 128
            || plan.agency.trim() != plan.agency
            || plan.agency.chars().any(char::is_control)
            || plan.columns.len() > super::table::MAX_TABLE_COLUMNS
            || columns.len() != plan.columns.iter().filter(|c| **c != Column::Omit).count()
            || [Column::ExternalId, Column::Cardnumber, Column::Surname]
                .iter()
                .any(|c| !columns.contains(c))
        {
            return Err("invalid patron mapping or identifier scope".into());
        }
        match (
            &plan.copy,
            &plan.marc,
            &plan.mariadb,
            plan.delimiter,
            plan.encoding,
        ) {
            (Some(mapping), None, None, None, None) => mapping.validate(plan.columns.len())?,
            (None, Some(mapping), None, None, None) => mapping.validate(plan.columns.len())?,
            (None, None, Some(mapping), None, None) => mapping.validate(plan.columns.len())?,
            (None, None, None, Some(_), Some(_)) => {}
            _ => return Err("choose exactly one patron source reader".into()),
        }
        Ok(plan)
    }
}

/// A registration ready for native catalog validation. Never serialize the row in diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    /// Original logical row including the header.
    pub number: u64,
    /// Source identifier. Remains private.
    pub id: String,
    /// Whitelisted native fields. Credential and staff-account actions are separate commands.
    pub fields: PatronFields,
}

impl std::fmt::Debug for Row {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PatronImportRow")
            .field("number", &self.number)
            .finish_non_exhaustive()
    }
}

fn project(cells: Vec<String>, plan: &Plan, number: u64) -> Result<Row, &'static str> {
    if cells.len() != plan.columns.len() {
        return Err("unexpected column count");
    }
    let mut id = String::new();
    let mut fields = PatronFields {
        cardnumber: String::new(),
        surname: String::new(),
        first_name: None,
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: plan.branch,
        category: plan.category,
        enrolled: plan.enrolled,
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    };
    for (&column, value) in plan.columns.iter().zip(cells) {
        if value.is_empty() {
            continue;
        }
        match column {
            Column::ExternalId => id = value,
            Column::Cardnumber => fields.cardnumber = value,
            Column::Surname => fields.surname = value,
            Column::FirstName => fields.first_name = Some(value),
            Column::Email => fields.email = Some(value),
            Column::Cpf => fields.cpf = Some(Cpf::parse(&value).map_err(|_| "invalid CPF")?),
            Column::Phone => fields.phone = Some(value),
            Column::Address => fields.address = Some(value),
            Column::DateOfBirth => {
                fields.date_of_birth = Some(value.parse().map_err(|_| "invalid birth date")?);
            }
            Column::Expires => fields.expires = Some(value.parse().map_err(|_| "invalid expiry")?),
            Column::StaffNote => fields.staff_note = Some(value),
            Column::Omit => {}
        }
    }
    if id.trim().is_empty() || id.len() > 256 || id.chars().any(char::is_control) {
        return Err("invalid external identifier");
    }
    Ok(Row {
        number,
        id,
        fields: checked_patron(fields).map_err(|_| "invalid native registration")?,
    })
}

/// Prepare all rows. The caller binds the verified member digest before allowing a write.
/// # Errors
/// A malformed, truncated or conflicting input yields no candidates.
pub fn prepare(input: impl BufRead, plan: &Plan) -> Result<Vec<Row>, String> {
    let mut batch = Vec::new();
    let (mut ids, mut cards, mut cpfs) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let mut accept = |cells: Vec<String>, number: u64| {
        if batch.len() >= MAX_ROWS {
            return Err("patron record limit exceeded".into());
        }
        let row = project(cells, plan, number).map_err(|e| format!("row {number}: {e}"))?;
        if !ids.insert(row.id.clone())
            || !cards.insert(row.fields.cardnumber.clone())
            || row
                .fields
                .cpf
                .as_ref()
                .is_some_and(|c| !cpfs.insert(c.digits().to_owned()))
        {
            return Err(format!("row {number}: duplicate identity claim"));
        }
        batch.push(row);
        Ok(())
    };
    let keep = || {
        plan.columns
            .iter()
            .map(|c| *c != Column::Omit)
            .collect::<Vec<_>>()
    };
    if let Some(mapping) = &plan.mariadb {
        mapping.read_text(input, &plan.source_sha256, &keep(), MAX_BYTES, accept)?;
    } else if let Some(mapping) = &plan.copy {
        mapping.read_text(input, &plan.source_sha256, &keep(), MAX_BYTES, accept)?;
    } else if let Some(mapping) = &plan.marc {
        mapping.read(input, &plan.columns, accept)?;
    } else {
        let mut input = input.take(MAX_BYTES as u64 + 1);
        let mut rows = TableReader::new(
            BufReader::new(&mut input),
            plan.delimiter.ok_or("missing table separator")?,
            plan.encoding.ok_or("missing table encoding")?,
        )
        .map_err(|_| "cannot open patron source")?;
        let header = rows
            .next()
            .ok_or("missing patron header")?
            .map_err(|_| "invalid patron header")?;
        if header.cells.len() != plan.columns.len() {
            return Err("header width differs from approved plan".into());
        }
        for row in rows {
            let row = row.map_err(|e| {
                format!("invalid patron table at row {}, column {}", e.row, e.column)
            })?;
            accept(row.cells, row.number)?;
        }
        if input.limit() == 0 {
            return Err("patron input limit exceeded".into());
        }
    }
    Ok(batch)
}

/// In-process submission. The writer observes the authenticated actor in its audit savepoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Command {
    /// Whether the transaction must recheck all mixed source permissions.
    pub mixed: bool,
    /// Installation that supplied the records.
    pub origin: String,
    /// Agency issuing the identifiers.
    pub agency: String,
    /// Catalog observation the operator approved.
    pub stamp: String,
    /// Complete validated private rows.
    pub rows: Vec<Row>,
}

pub use super::independent::{Review, fingerprint};
