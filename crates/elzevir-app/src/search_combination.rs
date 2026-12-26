// SPDX-License-Identifier: GPL-3.0-or-later
//! The last combination of fields that a staff account searched the catalog by
//! (docs/specs/catalog/advanced-search.md, items 64 to 67). It keeps how each row searched
//! and the order asked for, and never what was searched for.

use serde::{Deserialize, Serialize};

use crate::advanced_search::{MAX_ROWS, Mode, Operator, Row, RowField, Rows};
use crate::search::Sort;
use crate::staff::StaffId;

/// Rows without their text, at least one of them, and the order.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SearchCombination {
    rows: Vec<(Operator, RowField, Mode)>,
    sort: Option<Sort>,
}

/// A stored combination that this version cannot read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("not a combination of search fields")]
pub struct UnknownCombination;

impl SearchCombination {
    /// The combination of a search: its rows with text, and its order. `None` for the plain
    /// search box and for a row that browses headings, which combine nothing.
    #[must_use]
    pub fn of(rows: &Rows, sort: Option<Sort>) -> Option<Self> {
        if rows.is_box() || rows.first.mode == Mode::Browse {
            return None;
        }
        let mut kept: Vec<_> = std::iter::once(&rows.first)
            .filter(|row| row.has_text())
            .chain(&rows.later)
            .map(|row| (row.operator, row.field, row.mode))
            .collect();
        // The first row has nothing above it to be joined with.
        kept.first_mut()?.0 = Operator::And;
        Some(Self { rows: kept, sort })
    }

    /// The rows, waiting for their text.
    #[must_use]
    pub fn rows(&self) -> Vec<Row> {
        self.rows
            .iter()
            .map(|(operator, field, mode)| Row {
                operator: *operator,
                field: *field,
                mode: *mode,
                text: String::new(),
            })
            .collect()
    }

    /// The field of each row, in their order.
    pub fn fields(&self) -> impl Iterator<Item = RowField> + '_ {
        self.rows.iter().map(|(_, field, _)| *field)
    }

    /// The order asked for.
    #[must_use]
    pub const fn sort(&self) -> Option<Sort> {
        self.sort
    }

    /// The stored form: `and:title:all or:author:start|date`.
    #[must_use]
    pub fn written(&self) -> String {
        let rows: Vec<String> = self
            .rows
            .iter()
            .map(|(operator, field, mode)| {
                format!("{}:{}:{}", operator.name(), field.name(), mode.name())
            })
            .collect();
        format!("{}|{}", rows.join(" "), self.sort.map_or("", Sort::name))
    }

    /// Reads the stored form.
    ///
    /// # Errors
    ///
    /// [`UnknownCombination`] when a name is not one of this version, or there is no row or
    /// too many.
    pub fn parse(written: &str) -> Result<Self, UnknownCombination> {
        let (rows, sort) = written.split_once('|').ok_or(UnknownCombination)?;
        let rows = rows
            .split(' ')
            .map(|row| {
                let mut names = row.split(':');
                let read = (
                    Operator::from_name(names.next()?)?,
                    RowField::from_name(names.next()?)?,
                    Mode::from_name(names.next()?)?,
                );
                names.next().is_none().then_some(read)
            })
            .collect::<Option<Vec<_>>>()
            .filter(|rows| rows.len() <= MAX_ROWS)
            .ok_or(UnknownCombination)?;
        let sort = match sort {
            "" => None,
            name => Some(Sort::from_name(name).ok_or(UnknownCombination)?),
        };
        Ok(Self { rows, sort })
    }
}

impl TryFrom<String> for SearchCombination {
    type Error = UnknownCombination;

    fn try_from(written: String) -> Result<Self, Self::Error> {
        Self::parse(&written)
    }
}

impl From<SearchCombination> for String {
    fn from(combination: SearchCombination) -> Self {
        combination.written()
    }
}

/// An account searched by another combination than the one stored for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CombinationUsed {
    /// The account, which sends the command itself.
    pub staff: StaffId,
    /// What it searched by.
    pub combination: SearchCombination,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(pairs: &[(&str, &str)]) -> Rows {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        Rows::from_pairs(&pairs, true)
    }

    #[test]
    fn a_combination_keeps_how_each_row_searched_and_never_its_words() {
        let searched = rows(&[
            ("in", "title"),
            ("m", "start"),
            ("q", "Dom Casmurro"),
            ("op2", "or"),
            ("in2", "author"),
            ("q2", "Machado"),
            ("in3", "subject"),
        ]);
        let combination = SearchCombination::of(&searched, Some(Sort::Title)).unwrap();
        let written = combination.written();
        assert_eq!(written, "and:title:start or:author:all|title");
        assert_eq!(SearchCombination::parse(&written).unwrap(), combination);
        assert_eq!(
            combination.fields().collect::<Vec<_>>(),
            [RowField::Title, RowField::Author]
        );
        assert!(combination.rows().iter().all(|row| !row.has_text()));
    }

    #[test]
    fn the_plain_box_browsing_and_empty_rows_combine_nothing() {
        assert_eq!(
            SearchCombination::of(&rows(&[("q", "Machado")]), Some(Sort::Title)),
            None
        );
        let browsing = rows(&[("in", "author"), ("m", "browse"), ("q", "Mach")]);
        assert_eq!(SearchCombination::of(&browsing, None), None);
        assert_eq!(SearchCombination::of(&rows(&[("in", "title")]), None), None);
    }

    #[test]
    fn a_combination_whose_first_row_was_empty_starts_with_no_operator() {
        let searched = rows(&[("op2", "not"), ("in2", "title"), ("q2", "atlas")]);
        let combination = SearchCombination::of(&searched, None).unwrap();
        assert_eq!(combination.written(), "and:title:all|");
    }

    #[test]
    fn a_form_of_another_version_is_refused() {
        for written in [
            "",
            "|",
            "and:title:all",
            "and:title|",
            "and:colour:all|",
            "and:title:all:more|",
            "and:title:all|by-weight",
        ] {
            assert_eq!(
                SearchCombination::parse(written),
                Err(UnknownCombination),
                "{written}"
            );
        }
        let nine = ["and:title:all"; 9].join(" ") + "|";
        assert_eq!(SearchCombination::parse(&nine), Err(UnknownCombination));
    }
}
