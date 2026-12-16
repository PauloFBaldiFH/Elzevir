// SPDX-License-Identifier: GPL-3.0-or-later
//! Aggregate record evidence without retaining a source value or inferring a link.
use super::Column;
use crate::{
    import::{
        marc_input::{self, Transport},
        table::MAX_TABLE_CELL_BYTES,
    },
    marc_mapping::{authority_import, bibliographic_evidence, marc_to_bibframe},
};
use serde::Serialize;

const LOCATION_LIMIT: usize = 50;

/// Classes supported by the complete table, independent of any scalar mappings.
#[derive(Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Classification {
    /// Every row supports a bibliographic description.
    Catalog,
    /// Every row supports an authority.
    Authorities,
    /// Both classes were observed, possibly on the same row.
    Mixed,
    /// No probes, incomplete coverage or conflicting evidence.
    #[default]
    Undetermined,
}

/// Result of probing a single cell.
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// One bibliographic record accepted by the native mapping.
    Catalog,
    /// One authority with a native authorized form.
    Authority,
    /// The cell does not contain exactly one well-framed record.
    Invalid,
    /// The record was read but its class could not be established.
    Unresolved,
}

/// Value-free coordinates for review in the original table.
#[derive(Serialize)]
pub struct Location {
    /// Logical row starting at one for the header.
    pub row: u64,
    /// One-based field position.
    pub column: usize,
    /// Reader selected by the cell prefix.
    pub transport: Transport,
    /// Result after framing and semantic checks.
    pub outcome: Outcome,
}

/// Whole-table classification and a bounded page of evidence.
#[derive(Default, Serialize)]
pub struct Records {
    /// Assessment after the last row.
    pub classification: Classification,
    /// Mutually exclusive counts over all data rows.
    pub rows: RowCounts,
    /// First 50 probes in row-major order.
    pub locations: Vec<Location>,
}

/// Per-column counts. Items and authority details are counts of occurrences.
#[derive(Default, Serialize)]
pub struct Embedded {
    /// XML probes, including malformed cells.
    pub marcxml: u64,
    /// Mnemonic probes, including malformed cells.
    pub mnemonic: u64,
    /// Bibliographic records.
    pub catalog: u64,
    /// Authority records.
    pub authorities: u64,
    /// Cells that failed framing.
    pub invalid: u64,
    /// Parsed records without sufficient semantic evidence.
    pub unresolved: u64,
    /// Projected Items within bibliographic records.
    pub items: u64,
    /// Variant forms within authorities.
    pub variants: u64,
    /// Directed references, regardless of whether a target can be resolved.
    pub references: u64,
}

impl Embedded {
    /// No record reader was invoked for this column.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.marcxml + self.mnemonic == 0
    }

    pub(crate) fn transport(raw: &str) -> Option<Transport> {
        let prefix = raw.strip_prefix('\u{feff}').unwrap_or(raw).trim_start();
        if prefix.starts_with('<') {
            Some(Transport::Xml)
        } else {
            prefix.starts_with("=LDR").then_some(Transport::Mnemonic)
        }
    }

    fn probe(&mut self, raw: &str) -> Option<(Transport, Outcome)> {
        let transport = Self::transport(raw)?;
        if matches!(transport, Transport::Xml) {
            self.marcxml += 1;
        } else {
            self.mnemonic += 1;
        }
        let outcome = self.project(raw, transport);
        match outcome {
            Outcome::Catalog => self.catalog += 1,
            Outcome::Authority => self.authorities += 1,
            Outcome::Invalid => self.invalid += 1,
            Outcome::Unresolved => self.unresolved += 1,
        }
        Some((transport, outcome))
    }

    fn project(&mut self, raw: &str, transport: Transport) -> Outcome {
        // A visitor can receive the first record before a second record or a
        // bad tail is detected. Only project after the reader has reached EOF.
        let mut candidate = None;
        let result = marc_input::visit(
            raw.as_bytes(),
            transport,
            MAX_TABLE_CELL_BYTES,
            1,
            true,
            |record, original, offset, decoded| {
                candidate = Some((record, original, offset, decoded));
                Ok(())
            },
        );
        let (Ok(()), Some((record, original, offset, decoded))) = (result, candidate) else {
            return Outcome::Invalid;
        };
        if record.leader[7] == b' ' {
            // Authorities have no bibliographic level. The native projector
            // checks the record type, family and authorized form.
            if let Ok(unit) = authority_import::project(&record, original, offset, decoded) {
                self.variants += unit.variants.len() as u64;
                self.references += unit.relations.len() as u64;
                return Outcome::Authority;
            }
        } else if bibliographic_evidence(&record)
            && let Ok(description) = marc_to_bibframe(&record, None)
        {
            self.items += description.items.len() as u64;
            return Outcome::Catalog;
        }
        Outcome::Unresolved
    }
}

#[derive(Default)]
pub(super) struct Row {
    catalog: bool,
    authority: bool,
    unresolved: bool,
}

/// Logical rows by evidence, counting each row once.
#[derive(Default, Serialize)]
pub struct RowCounts {
    /// Only bibliographic descriptions.
    pub catalog: u64,
    /// Only authorities.
    pub authorities: u64,
    /// At least one complete record of each class.
    pub both: u64,
    /// No cell with a recognized prefix.
    pub neither: u64,
    /// At least one invalid or unresolved probe, even alongside valid records.
    pub unresolved: u64,
}

impl RowCounts {
    pub(super) fn add(&mut self, row: &Row) {
        match (row.unresolved, row.catalog, row.authority) {
            (true, _, _) => self.unresolved += 1,
            (false, true, true) => self.both += 1,
            (false, true, false) => self.catalog += 1,
            (false, false, true) => self.authorities += 1,
            (false, false, false) => self.neither += 1,
        }
    }
}

impl Records {
    pub(super) fn observe(&mut self, row: &mut Row, number: u64, field: &mut Column, raw: &str) {
        let Some((transport, outcome)) = field.embedded.probe(raw) else {
            return;
        };
        match outcome {
            Outcome::Catalog => row.catalog = true,
            Outcome::Authority => row.authority = true,
            Outcome::Invalid | Outcome::Unresolved => row.unresolved = true,
        }
        if self.locations.len() < LOCATION_LIMIT {
            self.locations.push(Location {
                row: number,
                column: field.position,
                transport,
                outcome,
            });
        }
    }

    pub(super) fn classify(&mut self, columns: &[Column], rows: u64) {
        let catalog = columns.iter().any(|c| c.embedded.catalog > 0);
        let authorities = columns.iter().any(|c| c.embedded.authorities > 0);
        let conflict = columns.iter().any(|c| {
            let e = &c.embedded;
            !e.is_empty() && (!c.candidates.is_empty() || c.filled != e.catalog + e.authorities)
        });
        self.classification = if catalog && authorities {
            Classification::Mixed
        } else if rows == 0 || conflict {
            Classification::Undetermined
        } else if self.rows.catalog == rows {
            Classification::Catalog
        } else if self.rows.authorities == rows {
            Classification::Authorities
        } else {
            Classification::Undetermined
        };
    }
}
