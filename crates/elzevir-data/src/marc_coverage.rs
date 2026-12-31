// SPDX-License-Identifier: GPL-3.0-or-later
//! What the MARC21 reader does with each field (docs/specs/catalog/marc-coverage.md), from
//! `data/elzevir/marc-coverage.json`.

/// What happens to a field on import.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Coverage {
    /// The model has it, in whole or in part.
    Read,
    /// It has a place in BIBFRAME, and only the source record has it so far.
    SourceOnly,
    /// The Library of Congress conversion does not read it either.
    NotConverted,
    /// It says something of the system that wrote the record, and nothing of the resource.
    System,
}

/// Which fields of a tag the model takes when there are several.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Occurrences {
    /// All of them.
    All,
    /// The first one.
    First,
    /// The first one with this second indicator, and all the others.
    FirstWithSecond(u8),
    /// The first one without this first indicator, and all those with it.
    FirstWithoutFirst(u8),
}

/// One line of the register.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldCoverage {
    /// The three digits.
    pub tag: &'static str,
    /// What happens to it.
    pub coverage: Coverage,
    /// Subfields that only the source record has, and that the report names.
    pub left: &'static str,
    /// Subfields that only the source record has, and that say nothing to a librarian:
    /// numbers and counters of the system that wrote them.
    pub quiet: &'static str,
    /// Which of several fields are read.
    pub occurrences: Occurrences,
    /// Where BIBFRAME keeps it, as `Work/note`, when the model does not have it.
    pub place: Option<&'static str>,
}

/// Every line, by tag.
pub use crate::generated::marc_coverage::MARC_COVERAGE;

/// The line of `tag`; none for a local field and for one of an old MARC version.
#[must_use]
pub fn of(tag: [u8; 3]) -> Option<&'static FieldCoverage> {
    let at = MARC_COVERAGE
        .binary_search_by(|line| line.tag.as_bytes().cmp(tag.as_slice()))
        .ok()?;
    MARC_COVERAGE.get(at)
}
