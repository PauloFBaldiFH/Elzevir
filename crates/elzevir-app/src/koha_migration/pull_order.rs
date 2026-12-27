// SPDX-License-Identifier: GPL-3.0-or-later
//! The order in which the branches of a network are asked for the copy of a hold, from
//! Koha's list (docs/specs/circulation/holds-to-pull.md, item 29).

use std::collections::BTreeMap;

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// Reads the codes that `StaticHoldsQueueWeight` lists, each once.
///
/// Koha: `C4::HoldsQueue::load_branches_to_pull_from`.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    // Koha installs "0", which is no list.
    let listed = preference(tables, "StaticHoldsQueueWeight").filter(|list| list != "0");
    let listed = listed.unwrap_or_default();
    for code in listed.split(',').map(str::trim) {
        if !code.is_empty() && !plan.pull_order.iter().any(|known| known == code) {
            plan.pull_order.push(code.to_owned());
        }
    }
}
