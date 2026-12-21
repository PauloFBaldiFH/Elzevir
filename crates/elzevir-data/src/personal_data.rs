// SPDX-License-Identifier: GPL-3.0-or-later
//! The types of the declaration of personal data (docs/specs/circulation/lgpd.md, items 22
//! to 27; evolution roadmap item W2-09).
//!
//! `data/elzevir/personal-data.json` names every table that keeps data about a patron, marks
//! its personal columns, and says what the patron's data export and the anonymization do with
//! it. `cargo xtask codegen` turns it into [`PERSONAL_TABLES`]. These types are written by
//! hand; the table is generated.

pub use crate::generated::personal_data::PERSONAL_TABLES;

/// What anonymizing a patron does to the rows of a table that name them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anonymized {
    /// The rows go.
    Deleted,
    /// The rows stay without the patron: the link and the personal columns become null.
    Unlinked,
    /// The rows stay linked to the anonymized record and lose their personal columns.
    Cleared,
    /// The rows stay linked to the anonymized record; they hold no personal column.
    Kept,
    /// A patron with such a row is not anonymized.
    Refused,
    /// The store does it by hand, for the reason the declaration gives.
    Custom,
}

/// One table that keeps data about a patron.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PersonalTable {
    /// The table's name in the schema.
    pub table: &'static str,
    /// The columns that reference the patron; empty when the table follows another.
    pub links: &'static [&'static str],
    /// What the table follows to reach the patron, when no column of its own does.
    pub through: Option<&'static str>,
    /// The columns that hold personal data: never in a search index, a module page or the
    /// bar's result strip, and in a report only under the patrons permission.
    pub personal: &'static [&'static str],
    /// The table's other columns.
    pub other: &'static [&'static str],
    /// The keys of the patron's data export that carry the table.
    pub export: &'static [&'static str],
    /// What anonymizing the patron does to its rows.
    pub anonymized: Anonymized,
    /// Why the rows are kept, refused or handled by hand.
    pub why: Option<&'static str>,
    /// The statement that anonymizes the rows of patron `?1`, for the treatments the
    /// declaration alone decides (deleted, unlinked, cleared).
    pub statement: Option<&'static str>,
}

impl PersonalTable {
    /// Every column the declaration names, links included.
    pub fn columns(&self) -> impl Iterator<Item = &'static str> {
        self.links
            .iter()
            .chain(self.personal)
            .chain(self.other)
            .copied()
    }
}
