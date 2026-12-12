// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's new-issue alert requests for the switch: the `alert` table read and its rows
//! given to the subscriptions they ask about (docs/specs/serials/history-and-alerts.md,
//! item 30).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::super::super::dump::{Row, Table};
use super::super::super::{KohaPlan, number, text};

/// The `type` older Koha versions wrote on a request for new issues of a subscription;
/// Koha 26.05's `add_subscriber` leaves it empty, and its `subscribers` reads every row of
/// the subscription whatever the type.
const ISSUE: &str = "issue";

/// A row of `alert` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaAlertRow {
    /// `alertid`, Koha's key.
    pub id: u64,
    /// `borrowernumber`.
    pub borrowernumber: Option<u64>,
    /// `type`.
    pub kind: Option<String>,
    /// `externalid`, the subscription's `subscriptionid` for type `issue`.
    pub external: Option<String>,
}

/// A Koha request for new issues of one subscription, ready for the writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaAlert {
    /// Koha's `alertid`, for the report.
    pub koha_id: u64,
    /// The patron who asked; the writer finds the switched patron.
    pub borrowernumber: u64,
}

/// Reads `alert` into the plan (item 30).
pub(in crate::koha_migration) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables
        .get(&Table::SerialAlerts)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(id) = number(text(row, "alertid").as_deref()) else {
            continue;
        };
        plan.serial_alerts.push(KohaAlertRow {
            id,
            borrowernumber: number(text(row, "borrowernumber").as_deref()),
            kind: text(row, "type"),
            external: text(row, "externalid"),
        });
    }
}

/// The requests for new issues (`type` empty or `issue`) by the subscription they name, in
/// Koha's order, and the `alertid`s of the rest, sorted: another type, no patron, or a
/// subscription that is not among `subscriptions` (item 30).
pub(super) fn by_subscription(
    rows: &[KohaAlertRow],
    subscriptions: &BTreeSet<u64>,
) -> (BTreeMap<u64, Vec<KohaAlert>>, Vec<u64>) {
    let mut sorted: Vec<_> = rows.iter().collect();
    sorted.sort_by_key(|row| row.id);
    let mut kept: BTreeMap<u64, Vec<KohaAlert>> = BTreeMap::new();
    let mut left = Vec::new();
    for row in sorted {
        let subscription = matches!(row.kind.as_deref(), None | Some(ISSUE))
            .then(|| number(row.external.as_deref()))
            .flatten()
            .filter(|id| subscriptions.contains(id));
        match (subscription, row.borrowernumber) {
            (Some(subscription), Some(borrowernumber)) => {
                kept.entry(subscription).or_default().push(KohaAlert {
                    koha_id: row.id,
                    borrowernumber,
                });
            }
            _ => left.push(row.id),
        }
    }
    (kept, left)
}
