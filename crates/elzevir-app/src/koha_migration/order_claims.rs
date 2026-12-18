// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's claims of order lines for the switch: `aqorders_claims` read and grouped by
//! line (docs/specs/acquisitions/late-orders.md, item 15).
//!
//! The writer finds each line through the lines' switch, by Koha's `ordernumber`, so the
//! claims come after the lines.

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::dump::{Row, Table};
use super::{KohaPlan, date, number, text};

/// How many lines' claims one write takes.
pub const ORDER_CLAIMS_PER_COMMAND: usize = 500;

/// The claims of one Koha order line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaOrderClaims {
    /// Koha's `ordernumber` of the line, kept at the edge.
    pub line: u64,
    /// The day of each claim, oldest first: `claimed_on` as the dump writes it, which
    /// Koha's database gives in the library's time zone.
    pub days: Vec<Date>,
}

/// The claims read from `aqorders_claims`, by line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaOrderClaimRows {
    /// Each line's claims, by Koha number.
    pub lines: Vec<KohaOrderClaims>,
    /// Rows without a line or a readable day, which do not come.
    pub unreadable: usize,
}

/// Reads `aqorders_claims` into the plan (item 15).
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    let mut lines: BTreeMap<u64, Vec<(Date, u64)>> = BTreeMap::new();
    let mut unreadable = 0;
    for row in tables
        .get(&Table::OrderClaims)
        .map_or(&[][..], Vec::as_slice)
    {
        let line = number(text(row, "ordernumber").as_deref());
        let day = date(text(row, "claimed_on").as_deref());
        let id = number(text(row, "id").as_deref()).unwrap_or_default();
        match (line, day) {
            (Some(line), Some(day)) => lines.entry(line).or_default().push((day, id)),
            _ => unreadable += 1,
        }
    }
    plan.order_claims = KohaOrderClaimRows {
        lines: lines
            .into_iter()
            .map(|(line, mut days)| {
                // Koha's claims in the order they were made: by day, then by number.
                days.sort_unstable();
                KohaOrderClaims {
                    line,
                    days: days.into_iter().map(|(day, _)| day).collect(),
                }
            })
            .collect(),
        unreadable,
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn row(id: &str, line: &str, claimed: &str) -> Row {
        [("id", id), ("ordernumber", line), ("claimed_on", claimed)]
            .into_iter()
            .map(|(column, value)| (column, Some(value.as_bytes().to_vec())))
            .collect()
    }

    #[test]
    fn claims_are_grouped_by_line_oldest_first_and_bad_rows_are_counted() {
        let tables = BTreeMap::from([(
            Table::OrderClaims,
            vec![
                row("3", "40", "2026-12-10 09:00:00"),
                row("1", "40", "2026-12-01 18:30:00"),
                row("2", "7", "2026-12-05 00:00:01"),
                row("4", "", "2026-12-06 10:00:00"),
                row("5", "7", ""),
                row("6", "7", "2026-12-05 23:59:59"),
            ],
        )]);
        let mut plan = KohaPlan::default();
        read(&tables, &mut plan);
        assert_eq!(
            plan.order_claims,
            KohaOrderClaimRows {
                lines: vec![
                    KohaOrderClaims {
                        line: 7,
                        days: vec![date(2026, 12, 5), date(2026, 12, 5)],
                    },
                    KohaOrderClaims {
                        line: 40,
                        days: vec![date(2026, 12, 1), date(2026, 12, 10)],
                    },
                ],
                unreadable: 2,
            }
        );
    }
}
