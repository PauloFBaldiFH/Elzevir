// SPDX-License-Identifier: GPL-3.0-or-later
//! The currencies, by Koha's name (docs/specs/acquisitions/budgets.md, item 7).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::currency::CurrencyCode;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::KohaPlan;

/// Compares each currency the dump brings with the one the switch wrote under its Koha
/// name: code, rate, state, symbol and how the symbol is written. `names` are the codes
/// the switch was given with `--currency`.
#[must_use]
pub fn currencies(
    plan: &KohaPlan,
    names: &BTreeMap<String, CurrencyCode>,
    found: &Footprint,
) -> TableCheck {
    let mut check = TableCheck::new(Table::Currencies);
    let (batch, read) = plan.currencies_batch(names);
    let mut seen = BTreeSet::new();
    for row in &plan.currencies {
        check.in_dump += 1;
        seen.insert(row.name.as_str());
        if let Some(why) = read.left_names.get(&row.name) {
            if found.currencies.contains_key(&row.name) {
                // The switch brought it, so it ran with other `--currency` names.
                check.differ(&row.name, Unexplained::Extra);
            } else {
                check.explain(Cause::Currency(*why), &row.name);
            }
            continue;
        }
        let Some(expected) = batch
            .currencies
            .iter()
            .find(|kept| kept.koha_name == row.name)
        else {
            // A Koha name repeated in the dump: the batch kept the first.
            check.differ(&row.name, Unexplained::Repeated);
            continue;
        };
        let Some(stored) = found.currencies.get(&row.name) else {
            check.differ(&row.name, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        let expected = &expected.currency;
        let columns = [
            ("isocode", stored.code == expected.code),
            ("rate", stored.rate == expected.rate),
            ("active", stored.state == expected.state),
            ("symbol", stored.symbol == expected.symbol),
            (
                "p_cs_precedes",
                stored.symbol_first == expected.symbol_first,
            ),
            (
                "p_sep_by_space",
                stored.symbol_space == expected.symbol_space,
            ),
        ];
        for (column, same) in columns {
            if !same {
                check.differ(&row.name, Unexplained::Field(column));
            }
        }
    }
    for name in found.currencies.keys() {
        if !seen.contains(name.as_str()) {
            check.differ(name, Unexplained::Extra);
        }
    }
    sorted(check)
}
