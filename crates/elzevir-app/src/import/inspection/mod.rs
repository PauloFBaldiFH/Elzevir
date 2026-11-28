// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only inventories of one preserved source at a time.
use serde::Serialize;
use std::io::BufRead;

mod hybrid;
mod values;

pub use hybrid::Decision;

/// Explicit structural reader for a member of a private inventory.
#[derive(Debug, Copy, Clone)]
pub enum Reader {
    /// Bounded MySQL-style declarations and VALUES lists.
    SqlValues,
    /// Physical report lines containing escaped MARCXML and an external holding.
    MarcXmlReport,
}

impl Reader {
    /// Parse the common CLI and Staff reader name.
    /// # Errors
    /// Returns a value-free diagnostic for an unknown reader.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "sql-values" => Ok(Self::SqlValues),
            "marcxml-report" => Ok(Self::MarcXmlReport),
            _ => Err("unknown structural reader".into()),
        }
    }
}

/// Source-specific structural evidence without field values.
#[derive(Serialize)]
#[serde(tag = "reader")]
pub enum Report {
    /// Named tables and the exact layouts observed in this source.
    #[serde(rename = "sql-values")]
    SqlValues {
        /// Independent counts for each original table.
        tables: std::collections::BTreeMap<String, values::Table>,
    },
    /// Located descriptions and conservative external-copy proposals.
    #[serde(rename = "marcxml-report")]
    MarcXmlReport(hybrid::Inventory),
}

/// Inspect the complete member; only a successfully closed input produces a report.
/// # Errors
/// Refuses malformed, truncated, interrupted or oversized sources.
pub fn read(input: impl BufRead, reader: Reader) -> Result<Report, String> {
    match reader {
        Reader::SqlValues => values::read(input)
            .map(|tables| Report::SqlValues { tables })
            .map_err(|e| format!("SQL VALUES at byte {}: {}", e.offset, e.problem)),
        Reader::MarcXmlReport => hybrid::read(input).map(Report::MarcXmlReport),
    }
}
