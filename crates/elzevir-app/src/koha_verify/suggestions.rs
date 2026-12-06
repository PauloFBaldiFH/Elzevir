// SPDX-License-Identifier: GPL-3.0-or-later
//! The purchase suggestions, by `suggestionid`
//! (docs/specs/acquisitions/suggestions.md, item 29).

use std::collections::BTreeSet;

use elzevir_domain::suggestion::SuggestionStatus;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::KohaPlan;

/// A suggestion as the Elzevir holds it, with its patron as Koha's number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundSuggestion {
    /// The status.
    pub status: SuggestionStatus,
    /// The title.
    pub title: String,
    /// The `borrowernumber` of its patron, when it has one that came from Koha.
    pub patron: Option<String>,
}

/// Compares each suggestion the dump brings with the one the switch wrote: status, title
/// and patron. A patron that did not come, or was anonymized since, is expected to be
/// gone from the suggestion.
pub(super) fn suggestions(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::Suggestions);
    let mut seen = BTreeSet::new();
    for row in &plan.suggestions {
        let number = row.id.to_string();
        check.in_dump += 1;
        seen.insert(number.clone());
        let expected = match row.suggestion() {
            Ok(expected) => expected,
            Err(why) => {
                check.explain(Cause::Suggestion(why), &number);
                continue;
            }
        };
        let Some(stored) = found.suggestions.get(&number) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        let patron = expected
            .patron
            .map(|patron| patron.to_string())
            .filter(|patron| {
                found
                    .patrons
                    .get(patron)
                    .is_some_and(|stored| !stored.anonymized)
            });
        let columns = [
            ("STATUS", stored.status == expected.status),
            ("title", stored.title == expected.title),
            ("suggestedby", stored.patron == patron),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&number, Unexplained::Field(column));
            }
        }
    }
    for number in found.suggestions.keys() {
        if !seen.contains(number) {
            check.differ(number, Unexplained::Extra);
        }
    }
    sorted(check)
}
