// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron categories that Koha's long overdue run leaves alone, from its two
//! preferences to a mark on each category (docs/specs/circulation/account.md, item 25a).

use super::KohaPlan;
use super::dump::{Row, Table};
use super::transfer_limits::preference;

/// Marks the categories that `longoverdue.pl` would not touch: those that
/// `DefaultLongOverdueSkipPatronCategories` lists or, when it lists none, every one that
/// `DefaultLongOverduePatronCategories` leaves out of its own list.
///
/// Koha: `misc/cronjobs/longoverdue.pl` (`%category_to_process`), which compares the codes
/// in capital letters and gives the list to skip the last word.
pub(super) fn read(rows: &std::collections::BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let listed = |name| -> Vec<String> {
        preference(rows, name)
            .unwrap_or_default()
            .split(',')
            .map(|code| code.trim().to_uppercase())
            .filter(|code| !code.is_empty())
            .collect()
    };
    let skipped = listed("DefaultLongOverdueSkipPatronCategories");
    let only = listed("DefaultLongOverduePatronCategories");
    for category in &mut plan.categories {
        let code = category.code.to_uppercase();
        category.long_overdue_spared = if skipped.is_empty() {
            !only.is_empty() && !only.contains(&code)
        } else {
            skipped.contains(&code)
        };
    }
}
