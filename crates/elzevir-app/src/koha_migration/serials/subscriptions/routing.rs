// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's routing lists for the switch: `subscriptionroutinglist` read, its rows given to
//! the subscriptions they belong to in Koha's order, and the note Koha's page reads from
//! the issues (docs/specs/serials/routing-lists.md, item 20).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::routing::{MAX_NOTE_CHARS, MAX_PATRONS};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::super::dump::{Row, Table};
use super::super::super::{KohaPlan, KohaSerialRow, number, text};
use super::super::{cut, integer};

/// Koha's `ARRIVED`, `MISSING_STATUSES` and `NOT_ISSUED`, the statuses `GetSerials` reads
/// after all the others.
const LAST_STATUSES: [i64; 7] = [2, 4, 41, 42, 43, 44, 5];

/// A row of `subscriptionroutinglist` as the dump has it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaRoutingRow {
    /// `routingid`, Koha's key.
    pub id: u64,
    /// `borrowernumber`.
    pub borrowernumber: Option<u64>,
    /// `ranking`, which may be empty.
    pub ranking: Option<i64>,
    /// `subscriptionid`.
    pub subscription: Option<u64>,
}

/// A patron's place on a Koha routing list, ready for the writer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRoutingPlace {
    /// Koha's `routingid`, for the report.
    pub koha_id: u64,
    /// The patron; the writer finds the switched patron.
    pub borrowernumber: u64,
}

/// A Koha subscription's routing list: its patrons in order and its note.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaRouting {
    /// The patrons, in Koha's order.
    pub places: Vec<KohaRoutingPlace>,
    /// The note, trimmed and cut to the length Elzevir keeps.
    pub note: Option<String>,
}

/// What reading the routing lists leaves for the report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RoutingRead {
    /// The lists of the subscriptions that come, by Koha number.
    pub(super) lists: BTreeMap<u64, KohaRouting>,
    /// `routingid`s that do not come, sorted: no patron, a subscription that does not
    /// come, or past the most patrons a list holds.
    pub(super) left: Vec<u64>,
    /// Notes cut to the length Elzevir keeps.
    pub(super) shortened: usize,
}

/// Reads `subscriptionroutinglist` into the plan (item 20).
pub(in crate::koha_migration) fn read(tables: &BTreeMap<Table, Vec<Row>>, plan: &mut KohaPlan) {
    for row in tables
        .get(&Table::RoutingLists)
        .map_or(&[][..], Vec::as_slice)
    {
        let Some(id) = number(text(row, "routingid").as_deref()) else {
            continue;
        };
        plan.routing_lists.push(KohaRoutingRow {
            id,
            borrowernumber: number(text(row, "borrowernumber").as_deref()),
            ranking: integer(row, "ranking"),
            subscription: number(text(row, "subscriptionid").as_deref()),
        });
    }
}

/// The rows in Koha's order of each list: by ranking, an empty one first, then by
/// `routingid`.
///
/// Koha: `C4::Serials::getroutinglist` (`ORDER BY ranking ASC`: `MySQL` puts an empty
/// ranking first; rows of the same ranking keep the order of `routingid`).
#[must_use]
pub fn routing_order(rows: &[KohaRoutingRow]) -> Vec<&KohaRoutingRow> {
    let mut sorted: Vec<_> = rows.iter().collect();
    sorted.sort_by_key(|row| (row.ranking.is_some(), row.ranking, row.id));
    sorted
}

/// The lists of `subscriptions` with their notes, and what does not come (item 20).
pub(super) fn by_subscription(
    rows: &[KohaRoutingRow],
    serials: &[KohaSerialRow],
    subscriptions: &BTreeSet<u64>,
) -> RoutingRead {
    let mut read = RoutingRead::default();
    for row in routing_order(rows) {
        let list = row
            .subscription
            .filter(|id| subscriptions.contains(id))
            .map(|id| read.lists.entry(id).or_default());
        match (list, row.borrowernumber) {
            (Some(list), Some(borrowernumber)) if list.places.len() < MAX_PATRONS => {
                list.places.push(KohaRoutingPlace {
                    koha_id: row.id,
                    borrowernumber,
                });
            }
            _ => read.left.push(row.id),
        }
    }
    read.left.sort_unstable();
    for &subscription in subscriptions {
        if let Some(note) = note(serials, subscription) {
            let (note, was_cut) = cut(&note, MAX_NOTE_CHARS);
            read.shortened += usize::from(was_cut);
            read.lists.entry(subscription).or_default().note = Some(note.trim().to_owned());
        }
    }
    read.lists
        .retain(|_, list| !list.places.is_empty() || list.note.is_some());
    read
}

/// The note Koha's routing list page shows: the `routingnotes` of the first issue
/// `GetSerials` returns, trimmed; none when it is empty.
///
/// Koha: `serials/routing.pl` (`$serials[0]->{routingnotes}`) and `C4::Serials::GetSerials`
/// (first the issues of other statuses, then those arrived, missing or not issued, each
/// newest first by the published date, else the planned one; an issue with neither comes
/// last, and issues of the same day keep the order of `serialid`).
fn note(serials: &[KohaSerialRow], subscription: u64) -> Option<String> {
    let first = serials
        .iter()
        .filter(|serial| serial.subscription == Some(subscription))
        .filter_map(|serial| serial.status.map(|status| (serial, status)))
        .min_by_key(|(serial, status)| {
            let day: Option<Date> = serial.published.or(serial.planned);
            (
                LAST_STATUSES.contains(status),
                std::cmp::Reverse(day),
                serial.id,
            )
        })?
        .0;
    first
        .routing_note
        .as_deref()
        .map(str::trim)
        .filter(|note| !note.is_empty())
        .map(str::to_owned)
}
