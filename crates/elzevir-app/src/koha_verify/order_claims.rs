// SPDX-License-Identifier: GPL-3.0-or-later
//! The claims of order lines, by the line's Koha number
//! (docs/specs/acquisitions/late-orders.md, item 15).

use std::collections::BTreeSet;

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::KohaPlan;

/// Compares the claims of each line the dump names with the claims of the line the
/// switch brought under the same `ordernumber`: how many, then their days. A line the
/// switch did not bring explains its claims; a line holding claims Koha does not have is
/// an extra.
#[must_use]
pub fn order_claims(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::OrderClaims);
    let mut seen = BTreeSet::new();
    for line in &plan.order_claims.lines {
        let number = line.line.to_string();
        check.in_dump += 1;
        let Some(stored) = found.order_claims.get(&number) else {
            check.explain(Cause::OrderLineLeftOut, &number);
            continue;
        };
        seen.insert(number.clone());
        if stored.is_empty() {
            check.differ(&number, Unexplained::Missing);
            continue;
        }
        check.arrived += 1;
        if stored.len() != line.days.len() {
            check.differ(&number, Unexplained::Field("claims_count"));
        } else if *stored != line.days {
            check.differ(&number, Unexplained::Field("claimed_on"));
        }
    }
    for (number, days) in &found.order_claims {
        if !days.is_empty() && !seen.contains(number) {
            check.differ(number, Unexplained::Extra);
        }
    }
    sorted(check)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::koha_migration::{KohaOrderClaimRows, KohaOrderClaims};
    use jiff::civil::date;

    #[test]
    fn claims_are_compared_by_count_then_day_and_extras_are_named() {
        let day = |d| date(2027, 2, d);
        let plan = KohaPlan {
            order_claims: KohaOrderClaimRows {
                lines: [
                    (10, vec![day(1), day(9)]),
                    (11, vec![day(2)]),
                    (12, vec![day(3)]),
                    (13, vec![day(4)]),
                    (14, vec![day(5)]),
                ]
                .into_iter()
                .map(|(line, days)| KohaOrderClaims { line, days })
                .collect(),
                unreadable: 0,
            },
            ..KohaPlan::default()
        };
        let found = Footprint {
            order_claims: [
                ("10", vec![day(1), day(9)]),
                ("11", vec![day(2), day(2)]),
                ("12", vec![day(6)]),
                ("13", vec![]),
                ("20", vec![day(7)]),
                ("21", vec![]),
            ]
            .into_iter()
            .map(|(line, days)| (line.to_owned(), days))
            .collect(),
            ..Footprint::default()
        };
        let check = order_claims(&plan, &found);
        assert_eq!((check.in_dump, check.arrived), (5, 3));
        assert_eq!(
            check.explained.get(&Cause::OrderLineLeftOut),
            Some(&vec!["14".to_owned()])
        );
        assert_eq!(
            check.unexplained,
            vec![
                ("11".to_owned(), Unexplained::Field("claims_count")),
                ("12".to_owned(), Unexplained::Field("claimed_on")),
                ("13".to_owned(), Unexplained::Missing),
                ("20".to_owned(), Unexplained::Extra),
            ]
        );
    }
}
