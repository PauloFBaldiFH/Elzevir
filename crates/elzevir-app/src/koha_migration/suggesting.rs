// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron categories Koha takes no purchase suggestions from, from its list of codes to a
//! mark on each category (docs/specs/acquisitions/suggestions.md, item 5).

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// Marks the categories of `suggestionPatronCategoryExceptions`.
///
/// Koha: `Koha::Patron::Category::can_make_suggestions`, which splits the list on commas and
/// compares the codes as written.
pub(super) fn read(rows: &std::collections::BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let listed = preference(rows, "suggestionPatronCategoryExceptions").unwrap_or_default();
    for category in &mut plan.categories {
        category.suggestions_refused = listed.split(',').any(|code| code == category.code);
    }
}
