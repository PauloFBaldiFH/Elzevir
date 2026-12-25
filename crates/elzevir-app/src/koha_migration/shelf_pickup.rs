// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron categories that may pick a hold up where the title is on the shelf, from
//! Koha's list to a mark on each category (docs/specs/circulation/holds.md, item 4.10).

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// Marks the categories that `OPACHoldsIfAvailableAtPickupExceptions` lists.
///
/// Koha: `opac-reserve.pl`, which compares the codes as they are written.
pub(super) fn read(rows: &std::collections::BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let listed = preference(rows, "OPACHoldsIfAvailableAtPickupExceptions").unwrap_or_default();
    for category in &mut plan.categories {
        category.shelf_pickup_allowed = listed.split(',').any(|code| code == category.code);
    }
}
