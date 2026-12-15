// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only inventories of preserved members of a verified source set.
use super::{
    evidence,
    table::{Delimiter, Encoding, TableReader},
};
use serde::Serialize;
use std::io::BufRead;

mod hybrid;
mod values;

pub use hybrid::Decision;
pub use values::MariaDbColumn;
pub(crate) use values::{MariaDbColumns, read_rows as mariadb_rows};

/// Explicit structural reader for a member of a private inventory.
#[derive(Debug, Copy, Clone)]
pub enum Reader {
    /// Field suggestions for a UTF-8 table with a header.
    Columns(Delimiter),
    /// Compare references from the selected table to every other member.
    Keys(Delimiter),
    /// Compare single and two-column keys and trace two-step references.
    Composite(Delimiter),
    /// Review possible junctions and their endpoint classes.
    Roles(Delimiter),
    /// Bounded MySQL-style declarations and VALUES lists.
    SqlValues,
    /// Independent MARC21 authority records.
    Authority(super::authority::Transport),
    /// Physical report lines containing escaped MARCXML and an external holding.
    MarcXmlReport,
}

impl Reader {
    /// Parse the common CLI and Staff reader name.
    /// # Errors
    /// Returns a value-free diagnostic for an unknown reader.
    pub fn parse(name: &str) -> Result<Self, String> {
        match name {
            "keys-csv" => Ok(Self::Keys(Delimiter::Comma)),
            "keys-semicolon" => Ok(Self::Keys(Delimiter::Semicolon)),
            "keys-tsv" => Ok(Self::Keys(Delimiter::Tab)),
            "composite-csv" => Ok(Self::Composite(Delimiter::Comma)),
            "composite-semicolon" => Ok(Self::Composite(Delimiter::Semicolon)),
            "composite-tsv" => Ok(Self::Composite(Delimiter::Tab)),
            "roles-csv" => Ok(Self::Roles(Delimiter::Comma)),
            "roles-semicolon" => Ok(Self::Roles(Delimiter::Semicolon)),
            "roles-tsv" => Ok(Self::Roles(Delimiter::Tab)),
            "columns-csv" => Ok(Self::Columns(Delimiter::Comma)),
            "columns-semicolon" => Ok(Self::Columns(Delimiter::Semicolon)),
            "columns-tsv" => Ok(Self::Columns(Delimiter::Tab)),
            "authority-marcxml" => Ok(Self::Authority(super::authority::Transport::Xml)),
            "authority-iso" => Ok(Self::Authority(super::authority::Transport::Iso)),
            "authority-mrk" => Ok(Self::Authority(super::authority::Transport::Mnemonic)),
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
    /// Structural relationship candidates within the verified set.
    #[serde(rename = "keys")]
    Keys {
        /// Explicit delimiter shared by the selected tables.
        delimiter: Delimiter,
        /// All pairs and their competing evidence.
        #[serde(flatten)]
        inventory: evidence::keys::Inventory,
    },
    /// Candidate junctions with independent record evidence.
    #[serde(rename = "roles")]
    Roles {
        /// Operator-selected common field separator.
        delimiter: Delimiter,
        /// Full value-free report.
        #[serde(flatten)]
        inventory: evidence::keys::roles::Report,
    },
    /// Profile-independent column evidence after inspecting the complete table.
    #[serde(rename = "columns")]
    Columns {
        /// Operator-selected field separator.
        delimiter: Delimiter,
        /// Aggregates and suggestions for review.
        #[serde(flatten)]
        inventory: evidence::Inventory,
    },
    /// Named tables and the exact layouts observed in this source.
    #[serde(rename = "sql-values")]
    SqlValues {
        /// Independent counts for each original table.
        tables: std::collections::BTreeMap<String, values::Table>,
    },
    /// Located descriptions and conservative external-copy proposals.
    #[serde(rename = "marcxml-report")]
    MarcXmlReport(hybrid::Inventory),
    /// Independent MARC21 authority evidence across all records.
    #[serde(rename = "marc21-authorities")]
    Authorities {
        /// Operator-selected transport.
        transport: super::authority::Transport,
        /// Aggregate semantic evidence after reading the complete member.
        #[serde(flatten)]
        inventory: super::authority::Inventory,
    },
}

/// Read a selected member and, for key discovery, all its peers in one set.
/// # Errors
/// Returns no report if any required input or comparison fails.
pub fn read_set<R: BufRead>(
    member: usize,
    count: usize,
    reader: Reader,
    mut open: impl FnMut(usize) -> Result<R, String>,
) -> Result<Report, String> {
    let (Reader::Keys(delimiter) | Reader::Composite(delimiter) | Reader::Roles(delimiter)) =
        reader
    else {
        return read(open(member)?, reader);
    };
    let rows = |n| {
        let table = TableReader::new(open(n)?, delimiter, Encoding::Utf8)
            .map_err(|_| "cannot open table")?;
        Ok::<_, String>(table.map(|r| r.map(|row| row.cells)))
    };
    if matches!(reader, Reader::Roles(_)) {
        let inventory =
            evidence::keys::roles::inspect(member, count, rows).map_err(|e| e.to_string())?;
        return Ok(Report::Roles {
            delimiter,
            inventory,
        });
    }
    let inventory = match reader {
        Reader::Composite(_) => evidence::keys::discover(member, count, rows),
        _ => evidence::keys::analyze(member, count, rows),
    }
    .map_err(|e| e.to_string())?;
    Ok(Report::Keys {
        delimiter,
        inventory,
    })
}

/// Inspect the complete member; only a successfully closed input produces a report.
/// # Errors
/// Refuses malformed, truncated, interrupted or oversized sources.
pub fn read(input: impl BufRead, reader: Reader) -> Result<Report, String> {
    match reader {
        Reader::Keys(_) | Reader::Composite(_) | Reader::Roles(_) => {
            Err("key discovery requires a source set".into())
        }
        Reader::Columns(delimiter) => {
            let table = TableReader::new(input, delimiter, Encoding::Utf8)
                .map_err(|_| "cannot open table")?;
            let inventory = evidence::analyze(table.map(|r| r.map(|row| row.cells)))
                .map_err(|e| e.to_string())?;
            Ok(Report::Columns {
                delimiter,
                inventory,
            })
        }
        Reader::Authority(transport) => {
            super::authority::read(input, transport).map(|batch| Report::Authorities {
                transport,
                inventory: batch.inventory(),
            })
        }
        Reader::SqlValues => values::read(input)
            .map(|tables| Report::SqlValues { tables })
            .map_err(|e| format!("SQL VALUES at byte {}: {}", e.offset, e.problem)),
        Reader::MarcXmlReport => hybrid::read(input).map(Report::MarcXmlReport),
    }
}
