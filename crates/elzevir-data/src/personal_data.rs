// SPDX-License-Identifier: GPL-3.0-or-later
//! The types of the declaration of personal data (docs/specs/circulation/lgpd.md, items 22
//! to 27 and 42; evolution roadmap items W2-09 and W2-27).
//!
//! `data/elzevir/personal-data.json` names every table that keeps data about a patron, marks
//! its personal columns, and says what the patron's data export and the anonymization do with
//! it. `cargo xtask codegen` turns it into [`PERSONAL_TABLES`]. These types are written by
//! hand; the table is generated.

pub use crate::generated::personal_data::{ANONYMOUS_TABLES, PERSONAL_TABLES};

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

/// What the library or the person did with a record, which stops its deletion
/// (docs/specs/circulation/lgpd.md, item 41).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub enum Movement {
    /// A loan, open or returned.
    Loans,
    /// A hold, active or ended.
    Holds,
    /// A line of the account.
    Account,
    /// A suspension or block.
    Restrictions,
    /// A notice generated.
    Notices,
    /// A message on the record.
    Messages,
    /// Something the patron asked for.
    Requests,
    /// A replaced card, or a card to print.
    Cards,
    /// An OPAC list or a routing list.
    Lists,
    /// Another patron has this one as guarantor.
    Guarantor,
    /// The patron is a donor of the library.
    Donor,
    /// A circulation command in the audit log.
    Desk,
}

/// One table of what the public does that keeps nobody's data (item 27a).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnonymousTable {
    /// The table's name in the schema.
    pub table: &'static str,
    /// Every column of it; a new one needs a new decision.
    pub columns: &'static [&'static str],
    /// Why nothing in it names or leads to a person.
    pub why: &'static str,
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
    /// The links whose rows stop the deletion of the record, each with what it is; the rows
    /// of the other links go with the record (item 42).
    pub movement: &'static [(&'static str, Movement)],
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
