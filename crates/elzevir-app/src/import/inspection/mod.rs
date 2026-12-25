// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only inventories of preserved members of a verified source set.
use super::{
    evidence::{self, keys::mapping},
    table::{Delimiter, Encoding, TableReader},
};
use serde::Serialize;
use std::io::BufRead;

pub mod fields;
mod hybrid;
mod values;

pub use hybrid::Decision;
pub use values::MariaDbColumn;
pub(crate) use values::{
    MariaDbColumns, SelectedTable, dump_tables as mariadb_tables, read_rows as mariadb_rows,
    write_tables as write_mariadb_tables,
};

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

/// Immutable identity verified by the source-set adapter.
#[derive(Clone, Copy)]
pub struct Scope<'a> {
    /// Private batch identifier.
    pub batch: &'a str,
    /// Current revision.
    pub revision: u64,
    /// All members, content digests, ordering and origin.
    pub manifest_sha256: &'a str,
    /// Declared installation.
    pub origin: &'a str,
}

/// Temporary storage for key discovery and the most bytes it may hold.
pub struct Spill<'a> {
    /// Bucket storage owned by the caller for this inspection only.
    pub scratch: &'a mut dyn super::scratch::Scratch,
    /// Spill budget: the smaller of the inspection budget and the quota left.
    pub limit: u64,
}

/// Spill budget for inspections that keep their buckets in memory.
pub const MEMORY_SPILL_BYTES: u64 = 64 * 1024 * 1024;

/// Shared inspection parameters with reader-specific plans.
pub struct Request(Selection);

enum Selection {
    Columns(Delimiter, Option<fields::Plan>),
    Roles(Delimiter, Option<Box<mapping::Plan>>),
    Other(Reader),
}

impl Request {
    /// Parse explicit parameters before opening any source.
    /// # Errors
    /// Reject invalid plans and incompatible readers without echoing input.
    pub fn parse(name: &str, plan: Option<&[u8]>) -> Result<Self, String> {
        Ok(Self(match Reader::parse(name)? {
            Reader::Columns(d) => Selection::Columns(d, plan.map(fields::Plan::parse).transpose()?),
            Reader::Roles(d) => {
                Selection::Roles(d, plan.map(mapping::Plan::parse).transpose()?.map(Box::new))
            }
            other if plan.is_none() => Selection::Other(other),
            _ => return Err("this reader does not accept a plan".into()),
        }))
    }

    /// Submit the same field selections as the JSON plan from a positional form.
    /// # Errors
    /// Only column readers support field decisions.
    pub fn fields(
        reader: &str,
        binding_sha256: String,
        targets: Vec<String>,
    ) -> Result<Self, String> {
        let Reader::Columns(delimiter) = Reader::parse(reader)? else {
            return Err("field decisions require a columns reader".into());
        };
        Ok(Self(Selection::Columns(
            delimiter,
            Some(fields::Plan {
                version: fields::VERSION,
                binding_sha256,
                targets,
            }),
        )))
    }

    /// Inspect a verified set and compare any plan against current evidence,
    /// keeping key discovery buckets in memory.
    /// # Errors
    /// An incomplete read or exhausted budget invalidates the whole report.
    pub fn read_set<R: BufRead>(
        self,
        member: usize,
        count: usize,
        scope: Scope<'_>,
        open: impl FnMut(usize) -> Result<R, String>,
    ) -> Result<Report, String> {
        let mut scratch = super::scratch::MemoryScratch::default();
        let spill = Spill {
            scratch: &mut scratch,
            limit: MEMORY_SPILL_BYTES,
        };
        self.read_set_with(member, count, scope, spill, open)
    }

    /// Inspect a verified set with caller-owned scratch storage for key discovery.
    /// # Errors
    /// An incomplete read, a failing scratch store or an exhausted budget
    /// invalidates the whole report.
    pub fn read_set_with<R: BufRead>(
        self,
        member: usize,
        count: usize,
        scope: Scope<'_>,
        spill: Spill<'_>,
        mut open: impl FnMut(usize) -> Result<R, String>,
    ) -> Result<Report, String> {
        match self.0 {
            Selection::Columns(d, plan) => fields::inspect(open(member)?, d, scope, member, plan),
            Selection::Other(reader) => read_set_with(member, count, reader, spill, open),
            Selection::Roles(d, plan) => {
                let mut report = read_set_with(member, count, Reader::Roles(d), spill, open)?;
                if let Report::Roles {
                    inventory, mapping, ..
                } = &mut report
                {
                    *mapping = Some(Box::new(mapping::review(
                        inventory,
                        scope.origin,
                        d,
                        plan.as_deref(),
                    )));
                }
                Ok(report)
            }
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
        /// Present only for inspections scoped to a verified origin.
        #[serde(skip_serializing_if = "Option::is_none")]
        mapping: Option<Box<mapping::Review>>,
    },
    /// Profile-independent column evidence after inspecting the complete table.
    #[serde(rename = "columns")]
    Columns {
        /// Operator-selected field separator.
        delimiter: Delimiter,
        /// Aggregates and suggestions for review.
        #[serde(flatten)]
        inventory: evidence::Inventory,
        /// Field decisions for a verified source-set member.
        #[serde(skip_serializing_if = "Option::is_none")]
        fields: Option<Box<fields::Review>>,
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

/// Read a selected member and, for key discovery, all its peers in one set,
/// keeping key discovery buckets in memory.
/// # Errors
/// Returns no report if any required input or comparison fails.
pub fn read_set<R: BufRead>(
    member: usize,
    count: usize,
    reader: Reader,
    open: impl FnMut(usize) -> Result<R, String>,
) -> Result<Report, String> {
    let mut scratch = super::scratch::MemoryScratch::default();
    let spill = Spill {
        scratch: &mut scratch,
        limit: MEMORY_SPILL_BYTES,
    };
    read_set_with(member, count, reader, spill, open)
}

/// Read a selected member and its peers with caller-owned scratch storage.
/// # Errors
/// Returns no report if any required input or comparison fails.
pub fn read_set_with<R: BufRead>(
    member: usize,
    count: usize,
    reader: Reader,
    spill: Spill<'_>,
    mut open: impl FnMut(usize) -> Result<R, String>,
) -> Result<Report, String> {
    let Spill { scratch, limit } = spill;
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
        let inventory = evidence::keys::roles::inspect_with(member, count, rows, scratch, limit)
            .map_err(|e| e.to_string())?;
        return Ok(Report::Roles {
            mapping: None,
            delimiter,
            inventory,
        });
    }
    let inventory = match reader {
        Reader::Composite(_) => evidence::keys::pass::discover(member, count, rows, scratch, limit),
        _ => evidence::keys::pass::analyze(member, count, rows, scratch, limit),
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
                fields: None,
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
            .map_err(|e| {
                format!(
                    "SQL VALUES at byte {}: {}; nothing was counted, so review the source \
                     from that byte",
                    e.offset, e.problem
                )
            }),
        Reader::MarcXmlReport => hybrid::read(input).map(Report::MarcXmlReport),
    }
}
