// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.inventory` (docs/specs/catalog/inventory.md): the Items read off the shelf
//! are seen, and the report says what is wrong.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::inventory::{
    BranchSide, InventoryArea, InventoryFilters, InventoryLine, InventoryReport, InventoryScan,
    MAX_INVENTORY_BARCODES,
};
use elzevir_app::item_status::StatusKind;
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::inventory::{ReadItem, read_problems, unread};
use elzevir_domain::policy::CirculationPolicy;
use elzevir_domain::shelf_order::{Placement, ShelfMark, ShelfScheme};
use elzevir_domain::shelf_reading::ShelfRange;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::catalog::{record_changed, refused};
use crate::course_rules::{Stand, places_today};
use crate::{CommandFailed, StoreError, WriteTx};

/// Every Item with what the inventory looks at.
pub(crate) const ITEMS: &str =
    "SELECT i.id, i.instance_id, i.barcode, i.home_branch, i.holding_branch,
            i.sublocation_id, i.collection_id, i.call_number, i.lost, i.withdrawn, i.last_seen,
            EXISTS (SELECT 1 FROM items_out WHERE item_id = i.id),
            EXISTS (SELECT 1 FROM holds WHERE item_id = i.id AND found = 'W'),
            n.title, i.damaged, i.not_for_loan, i.policy_id,
            EXISTS (SELECT 1 FROM interlibrary_arrivals WHERE item_id = i.id)
     FROM items i JOIN instances n ON n.id = i.instance_id";

/// An Item as the inventory sees it.
pub(crate) struct Shelved {
    pub(crate) item: ItemId,
    instance: InstanceId,
    pub(crate) barcode: Option<String>,
    branches: (i64, i64),
    sublocation: Option<i64>,
    collection: Option<i64>,
    pub(crate) call_number: Option<String>,
    lost: i64,
    withdrawn: i64,
    pub(crate) last_seen: Option<String>,
    pub(crate) on_loan: bool,
    pub(crate) waiting: bool,
    pub(crate) title: String,
    damaged: i64,
    not_for_loan: i64,
    policy: Option<i64>,
    /// Of a partner library: nobody expects it on our shelves (interlibrary-loan.md, item
    /// 33).
    of_partner: bool,
}

/// What an inventory counts, ready to compare.
pub(crate) struct Counted<'a> {
    pub(crate) area: &'a InventoryArea,
    pub(crate) filters: &'a InventoryFilters,
    pub(crate) range: ShelfRange,
}

impl Shelved {
    pub(crate) fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            item: ItemId(row.get(0)?),
            instance: InstanceId(row.get(1)?),
            barcode: row.get(2)?,
            branches: (row.get(3)?, row.get(4)?),
            sublocation: row.get(5)?,
            collection: row.get(6)?,
            call_number: row.get(7)?,
            lost: row.get(8)?,
            withdrawn: row.get(9)?,
            last_seen: row.get(10)?,
            on_loan: row.get(11)?,
            waiting: row.get(12)?,
            title: row.get(13)?,
            damaged: row.get(14)?,
            not_for_loan: row.get(15)?,
            policy: row.get(16)?,
            of_partner: row.get(17)?,
        })
    }

    /// Puts it where it stands on the day of `away`: a book at the exhibition is not missing
    /// from its own shelf (docs/specs/catalog/temporary-places.md, item 13).
    pub(crate) fn stand(&mut self, away: &HashMap<ItemId, Stand>) {
        if let Some((location, collection)) = away.get(&self.item) {
            self.sublocation = location.map(|location| location.0);
            self.collection = collection.map(|collection| collection.0);
        }
    }

    /// The number of each status it has or could have.
    pub(crate) fn statuses(&self) -> [(StatusKind, i64); 4] {
        [
            (StatusKind::Lost, self.lost),
            (StatusKind::Damaged, self.damaged),
            (StatusKind::Withdrawn, self.withdrawn),
            (StatusKind::NotForLoan, self.not_for_loan),
        ]
    }

    /// Item 3: in the part of the collection being counted.
    fn in_area(&self, counted: &Counted<'_>) -> bool {
        let area = counted.area;
        let branch = match area.side {
            BranchSide::Home => self.branches.0,
            BranchSide::Holding => self.branches.1,
        };
        area.branch.is_none_or(|wanted| wanted.0 == branch)
            && area
                .sublocation
                .is_none_or(|wanted| Some(wanted.0) == self.sublocation)
            && area
                .collection
                .is_none_or(|wanted| Some(wanted.0) == self.collection)
            && counted.range.holds(self.call_number.as_deref())
    }

    /// Item 4: in the area and expected on the shelf.
    pub(crate) fn expected(&self, counted: &Counted<'_>) -> bool {
        let filters = counted.filters;
        // Nobody expects the book of a partner on our shelves.
        let ours = !self.of_partner;
        ours && self.in_area(counted)
            && !(filters.skip_on_loan && self.on_loan)
            && !(filters.skip_waiting_holds && self.waiting)
            && filters.not_seen_since.is_none_or(|day| {
                // A stored day compares as text with another day.
                self.last_seen
                    .as_deref()
                    .is_none_or(|seen| seen < day.to_string().as_str())
            })
            && (filters.policies.is_empty()
                || filters
                    .policies
                    .iter()
                    .any(|wanted| Some(wanted.0) == self.policy))
            && self
                .statuses()
                .into_iter()
                .all(|(kind, number)| filters.takes_status(kind, number))
    }

    fn line(&self, problems: Vec<elzevir_domain::inventory::InventoryProblem>) -> InventoryLine {
        InventoryLine {
            item: Some(self.item),
            barcode: self.barcode.clone(),
            title: Some(self.title.clone()),
            call_number: self.call_number.clone(),
            problems,
        }
    }
}

fn shelved(tx: &WriteTx<'_>, today: Date) -> Result<Vec<Shelved>, StoreError> {
    let mut statement = tx.connection().prepare_cached(ITEMS)?;
    let rows = statement.query_map([], Shelved::from_row)?;
    let mut items: Vec<Shelved> = rows.collect::<rusqlite::Result<_>>()?;
    let away = places_today(tx.connection(), today)?;
    for item in &mut items {
        item.stand(&away);
    }
    Ok(items)
}

/// Puts Items in shelf order: those that read by the scheme first, then the ones whose
/// place is not certain, by their text, and last the ones without a call number.
pub(crate) fn in_shelf_order(items: &mut [Shelved], scheme: ShelfScheme) {
    items.sort_by_cached_key(|item| {
        let mark = item
            .call_number
            .as_deref()
            .and_then(|text| ShelfMark::read(text, scheme));
        let certain = mark
            .as_ref()
            .is_some_and(|mark| mark.placement() == Placement::ByScheme);
        (Reverse(certain), mark.is_none(), mark, item.item)
    });
}

/// Item 5: the Item is seen on `day` and, if it was lost, found at `found_at`.
fn mark(
    connection: &Connection,
    item: ItemId,
    lost: bool,
    (day, desk): (Date, Option<BranchId>),
    found_at: (&Zoned, &CirculationPolicy),
) -> rusqlite::Result<()> {
    let lost_on = crate::lost_found::lost_on(connection, item.0, found_at.0)?;
    connection.execute(
        "UPDATE items SET last_seen = ?2, lost = 0, lost_on = NULL,
                row_version = row_version + CASE WHEN lost <> 0 THEN 1 ELSE 0 END
         WHERE id = ?1",
        params![item.0, day.to_string()],
    )?;
    if lost {
        let place = crate::lost_found::FoundAt::away(desk, lost_on);
        crate::lost_found::found_by_rules(connection, item.0, place, found_at)?;
    }
    Ok(())
}

/// One book read at the shelf, marked as the reading of a list marks it (item 18).
pub(crate) fn seen(
    tx: &WriteTx<'_>,
    (item, instance, lost): (ItemId, InstanceId, bool),
    (at, desk): (&Zoned, Option<BranchId>),
) -> Result<(), CommandFailed<WriteRefusal>> {
    let policy = tx.circulation_policy()?;
    let seen = (at.date(), desk);
    mark(tx.connection(), item, lost, seen, (at, &policy)).map_err(StoreError::from)?;
    if lost {
        record_changed(tx, instance)?;
    }
    Ok(())
}

/// Item 5: every Item read that is not withdrawn is seen that day, and found if it was
/// lost. Gives how many were marked.
fn mark_all(
    tx: &WriteTx<'_>,
    scan: &InventoryScan,
    found: &[&Shelved],
) -> Result<usize, CommandFailed<WriteRefusal>> {
    let policy = tx.circulation_policy()?;
    let mut marked = 0;
    let mut changed = BTreeSet::new();
    for item in found.iter().filter(|item| item.withdrawn == 0) {
        let lost = item.lost != 0;
        mark(
            tx.connection(),
            item.item,
            lost,
            (scan.seen_on, scan.desk),
            (&scan.at, &policy),
        )
        .map_err(StoreError::from)?;
        marked += 1;
        if lost {
            changed.insert(item.instance);
        }
    }
    for instance in changed {
        record_changed(tx, instance)?;
    }
    Ok(marked)
}

/// Items 5 to 8.
pub(crate) fn scan(
    tx: &WriteTx<'_>,
    scan: &InventoryScan,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    if scan.barcodes.is_empty() && !scan.compare {
        return Err(refused(CatalogRefusal::NoBarcodes));
    }
    if scan.barcodes.len() > MAX_INVENTORY_BARCODES {
        return Err(refused(CatalogRefusal::TooManyItems {
            count: scan.barcodes.len(),
            max: MAX_INVENTORY_BARCODES,
        }));
    }
    let mut items = shelved(tx, scan.at.date())?;
    in_shelf_order(&mut items, scan.scheme);
    let counted = Counted {
        area: &scan.area,
        filters: &scan.filters,
        range: scan.area.range(scan.scheme),
    };
    // Koha finds a barcode whatever its case.
    let by_barcode: BTreeMap<String, usize> = items
        .iter()
        .enumerate()
        .filter_map(|(index, item)| Some((item.barcode.as_deref()?.to_lowercase(), index)))
        .collect();
    let mut report = InventoryReport {
        read: scan.barcodes.len(),
        ..InventoryReport::default()
    };
    let mut read = Vec::new();
    let mut found = Vec::new();
    let mut lines: Vec<Option<InventoryLine>> = Vec::new();
    for barcode in &scan.barcodes {
        let scanned = crate::policy::scanned_barcode(tx.connection(), barcode)
            .map_err(StoreError::from)?
            .to_lowercase();
        match by_barcode.get(&scanned).and_then(|&index| items.get(index)) {
            Some(item) => {
                read.push(ReadItem {
                    item: item.item,
                    call_number: item.call_number.clone().unwrap_or_default(),
                    in_place: item.in_area(&counted),
                    on_loan: item.on_loan,
                    was_lost: item.lost != 0,
                    withdrawn: item.withdrawn != 0,
                });
                found.push(item);
                lines.push(None);
            }
            // Item 6: a barcode no Item has is a line of its own, where it was read.
            None => lines.push(Some(InventoryLine {
                item: None,
                barcode: Some(barcode.clone()),
                title: None,
                call_number: None,
                problems: vec![elzevir_domain::inventory::InventoryProblem::UnknownBarcode],
            })),
        }
    }
    report.marked = mark_all(tx, scan, &found)?;
    let mut problems = read_problems(&read, scan.out_of_order.then_some(scan.scheme)).into_iter();
    let mut found = found.into_iter();
    for slot in &mut lines {
        if slot.is_none()
            && let (Some(item), Some(problems)) = (found.next(), problems.next())
            && !problems.is_empty()
        {
            *slot = Some(item.line(problems));
        }
    }
    report.lines = lines.into_iter().flatten().collect();
    let expected: Vec<&Shelved> = items
        .iter()
        .filter(|item| item.expected(&counted))
        .collect();
    report.expected = expected.len();
    if scan.compare {
        let read: BTreeSet<ItemId> = read.iter().map(|item| item.item).collect();
        let index: BTreeMap<ItemId, &Shelved> =
            expected.iter().map(|item| (item.item, *item)).collect();
        let pairs: Vec<(ItemId, bool)> = expected
            .iter()
            .map(|item| (item.item, item.barcode.is_some()))
            .collect();
        for (item, problem) in unread(&pairs, &read) {
            if let Some(shelved) = index.get(&item) {
                report.lines.push(shelved.line(vec![problem]));
            }
        }
    }
    Ok(CatalogOutput::Inventory(Box::new(report)))
}
