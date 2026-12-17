// SPDX-License-Identifier: GPL-3.0-or-later
//! The routing lists, by `routingid` (docs/specs/migration/koha-verification.md, item 29;
//! docs/specs/serials/routing-lists.md, item 22): each place of the dump must be on its
//! subscription's list, at the position the switch's own reading gives it.

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::serial::routing::MAX_PATRONS;

use super::serials::{SerialCause, SerialPart};
use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::{KohaPlan, KohaRoutingRow, routing_order};

/// Why a place of the dump is not on its list, if it has a cause.
fn place_cause(
    row: &KohaRoutingRow,
    subscription: Option<&String>,
    counted: &mut BTreeMap<String, usize>,
    found: &Footprint,
) -> Option<SerialCause> {
    let Some(patron) = row.borrowernumber.map(|number| number.to_string()) else {
        return Some(SerialCause::PlaceWithoutPatron);
    };
    let Some(subscription) = subscription.filter(|id| found.subscriptions.contains_key(*id)) else {
        return Some(SerialCause::Missing(SerialPart::Subscription));
    };
    // The switch's reading keeps the first places of a list, before it looks for patrons.
    let places = counted.entry(subscription.clone()).or_default();
    *places += 1;
    if *places > MAX_PATRONS {
        return Some(SerialCause::PastListLimit);
    }
    match found.patrons.get(&patron) {
        None => Some(SerialCause::Missing(SerialPart::Patron)),
        Some(stored) if stored.anonymized => Some(SerialCause::PatronAnonymized),
        Some(_) => None,
    }
}

/// Compares each place of the dump with the list of its subscription: the patron must be
/// there, at the position Koha's order gives among the places that came.
#[must_use]
pub fn routing_lists(plan: &KohaPlan, found: &Footprint) -> TableCheck {
    let mut check = TableCheck::new(Table::RoutingLists);
    let mut counted = BTreeMap::new();
    let mut positions: BTreeMap<String, usize> = BTreeMap::new();
    let mut placed: BTreeSet<(String, String)> = BTreeSet::new();
    for row in routing_order(&plan.routing_lists) {
        let number = row.id.to_string();
        check.in_dump += 1;
        let subscription = row.subscription.map(|id| id.to_string());
        if let Some(cause) = place_cause(row, subscription.as_ref(), &mut counted, found) {
            check.explain(Cause::Serial(cause), &number);
            continue;
        }
        let (Some(subscription), Some(patron)) = (subscription, row.borrowernumber) else {
            continue;
        };
        let patron = patron.to_string();
        let expected = positions.entry(subscription.clone()).or_default();
        *expected += 1;
        let on_list = found
            .routing_lists
            .get(&subscription)
            .and_then(|list| list.iter().position(|listed| *listed == patron));
        placed.insert((subscription, patron));
        match on_list {
            Some(index) if index + 1 == *expected => check.arrived += 1,
            Some(_) => {
                check.arrived += 1;
                check.differ(&number, Unexplained::Field("ranking"));
            }
            None => check.differ(&number, Unexplained::Missing),
        }
    }
    for (subscription, list) in &found.routing_lists {
        for patron in list {
            if !placed.contains(&(subscription.clone(), patron.clone())) {
                check.differ(subscription, Unexplained::ExtraBy("subscriptionid"));
            }
        }
    }
    sorted(check)
}
