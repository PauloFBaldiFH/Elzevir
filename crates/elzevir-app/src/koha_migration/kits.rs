// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items Koha keeps in others (`item_bundles`), read for the migration
//! (docs/specs/migration/koha-circulation.md, items 35 to 37).

use std::collections::BTreeMap;

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::circulation::barcodes;
use super::dump::{Row, Table};
use super::{CirculationLeftover, KohaItem, KohaPlan, date, number, text};

/// An Item kept in a kit (`item_bundles`), item 35.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaKitItem {
    /// `item`.
    pub item: KohaItem,
    /// `host`.
    pub kit: KohaItem,
    /// The day of the switch: Koha does not keep since when.
    pub since: Date,
    /// The day a count of Koha missed it, which is that of its lost status.
    pub missing_since: Option<Date>,
    /// The not-for-loan number Koha gave it for being in a kit, and the lost number for
    /// missing from it: neither is its own (item 36).
    pub given: (Option<i64>, Option<i64>),
}

/// What reading the kits gave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaKits {
    /// The Items in a kit, by their number.
    pub rows: Vec<KohaKitItem>,
    /// Those without a number of theirs or of the kit, by `item`.
    pub left: Vec<(u64, CirculationLeftover)>,
}

/// Reads each Item in its kit. One Koha marked as missing keeps the day it was, and no lost
/// date of its own.
///
/// Koha: `Koha::Item::add_to_bundle` (`BundleNotLoanValue`) and `circ/returns.pl`
/// (`BundleLostValue`)
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, today: Date, plan: &mut KohaPlan) {
    let rows = |table| tables.get(&table).map_or(&[][..], Vec::as_slice);
    if rows(Table::ItemBundles).is_empty() {
        return;
    }
    let value = |name| {
        super::transfer_limits::preference(tables, name)
            .and_then(|value| value.trim().parse::<i64>().ok())
            .filter(|value| *value != 0)
    };
    let (in_kit, missing) = (value("BundleNotLoanValue"), value("BundleLostValue"));
    let barcodes = barcodes(tables);
    let item = |number: u64| KohaItem {
        itemnumber: number,
        barcode: barcodes.get(&number).cloned(),
    };
    // The Items with the lost number of a missing one, and the day they got it.
    let lost: BTreeMap<u64, Date> = rows(Table::Items)
        .iter()
        .filter(|row| {
            let lost = text(row, "itemlost").and_then(|value| value.parse::<i64>().ok());
            missing.is_some() && lost == missing
        })
        .filter_map(|row| {
            let since = date(text(row, "itemlost_on").as_deref()).unwrap_or(today);
            Some((number(text(row, "itemnumber").as_deref())?, since))
        })
        .collect();
    let mut kits = KohaKits::default();
    for row in rows(Table::ItemBundles) {
        let kept = number(text(row, "item").as_deref());
        match kept.zip(number(text(row, "host").as_deref())) {
            Some((kept, kit)) => kits.rows.push(KohaKitItem {
                item: item(kept),
                kit: item(kit),
                since: today,
                missing_since: lost.get(&kept).copied(),
                given: (in_kit, missing),
            }),
            None => (kits.left).push((kept.unwrap_or(0), CirculationLeftover::Incomplete)),
        }
    }
    kits.rows.sort_by_key(|row| row.item.itemnumber);
    let gone = |number: u64| {
        let found = kits
            .rows
            .binary_search_by_key(&number, |row| row.item.itemnumber);
        (found.ok().and_then(|at| kits.rows.get(at))).is_some_and(|row| row.missing_since.is_some())
    };
    for dates in &mut plan.status_dates {
        if gone(dates.item.itemnumber) {
            dates.lost_on = None;
        }
    }
    (plan.status_dates).retain(|dates| {
        dates.lost_on.is_some() || dates.damaged_on.is_some() || dates.withdrawn_on.is_some()
    });
    plan.kits = kits;
}
