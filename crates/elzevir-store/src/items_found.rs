// SPDX-License-Identifier: GPL-3.0-or-later

//! The Items of a search, read one by one (docs/specs/catalog/items-as-a-list.md).

use elzevir_app::catalog::{CatalogReadError, ItemView};
use elzevir_app::items_found::{
    FoundItem, ItemOrder, ItemsAsked, ItemsFound, ItemsFoundReader, ItemsPart, SHELF_ORDER_LIMIT,
};
use elzevir_app::listing::FamilyHead;
use elzevir_app::search::DayRange;
use elzevir_domain::catalog::{
    BranchId, CollectionId, HubId, ItemId, Money, PolicyId, SublocationId, WorkId,
};
use elzevir_domain::shelf_order::{Placement, ShelfMark, ShelfScheme};
use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::ElzevirStore;
use crate::catalog::{DUE, MOVEMENT, loaned_until, movement_at, status_at};

/// An Item with its loan, as every condition below reads it.
const FROM: &str = "FROM items";

/// The numbers of `branches` as a JSON list, for `json_each`.
fn json_of(branches: &[BranchId]) -> Value {
    let numbers: Vec<String> = branches.iter().map(|branch| branch.0.to_string()).collect();
    Value::Text(format!("[{}]", numbers.join(",")))
}

/// The conditions of a list, each a fixed text, and what they compare with.
#[derive(Default)]
struct Conditions {
    texts: Vec<String>,
    values: Vec<Value>,
}

impl Conditions {
    fn of(asked: &ItemsAsked) -> Self {
        let mut all = Self::default();
        if let Some(instances) = &asked.instances {
            all.one_of("items.instance_id", instances.iter().map(|id| id.0));
        }
        if let Some(items) = &asked.items {
            all.one_of("items.id", items.iter().map(|id| id.0));
        }
        let mut some = |column: &str, ids: Vec<i64>| {
            if !ids.is_empty() {
                all.one_of(column, ids.into_iter());
            }
        };
        some(
            "items.home_branch",
            asked.branches.iter().map(|id| id.0).collect(),
        );
        some(
            "items.holding_branch",
            asked.branches_now.iter().map(|id| id.0).collect(),
        );
        if let Some((home, now)) = &asked.place {
            all.texts.push(
                "items.home_branch IN (SELECT value FROM json_each(?))
                 OR items.holding_branch IN (SELECT value FROM json_each(?))"
                    .to_owned(),
            );
            all.values
                .extend([home, now].map(|branches| json_of(branches)));
        }
        let mut some = |column: &str, ids: Vec<i64>| {
            if !ids.is_empty() {
                all.one_of(column, ids.into_iter());
            }
        };
        some(
            "items.sublocation_id",
            asked.locations.iter().map(|id| id.0).collect(),
        );
        some(
            "items.collection_id",
            asked.collections.iter().map(|id| id.0).collect(),
        );
        if asked.available {
            all.texts.push(format!(
                "{DUE} IS NULL AND items.lost = 0 AND items.withdrawn = 0
                 AND items.damaged = 0 AND items.restricted = 0 AND items.not_for_loan = 0
                 AND ({MOVEMENT}) = 0"
            ));
        }
        let statuses: Vec<String> = asked.statuses.iter().filter_map(|s| status(s)).collect();
        if !statuses.is_empty() {
            all.texts.push(statuses.join(" OR "));
        }
        if !asked.sources.is_empty() {
            let names: Vec<_> = asked.sources.iter().map(|s| s.as_str()).collect();
            all.texts.push(
                "items.id IN (SELECT item_id FROM item_sources
                              WHERE source IN (SELECT value FROM json_each(?)))"
                    .to_owned(),
            );
            all.values
                .push(Value::Text(format!("[\"{}\"]", names.join("\",\""))));
        }
        if let Some(days) = asked.acquired {
            all.acquired(days);
        }
        all
    }

    /// `column`, one of the names above, is one of `ids`, bound as one JSON list: a search
    /// may find more Instances than a statement has parameters.
    fn one_of(&mut self, column: &str, ids: impl Iterator<Item = i64>) {
        let list: Vec<String> = ids.map(|id| id.to_string()).collect();
        self.texts
            .push(format!("{column} IN (SELECT value FROM json_each(?))"));
        self.values
            .push(Value::Text(format!("[{}]", list.join(","))));
    }

    /// Only a date written as a calendar date takes part in a range, as in the index
    /// (docs/specs/catalog/advanced-search.md, item 47).
    fn acquired(&mut self, days: DayRange) {
        self.texts
            .push("date(trim(items.acquired_on)) = trim(items.acquired_on)".to_owned());
        for (comparison, day) in [(">=", days.from), ("<=", days.to)] {
            if let Some(day) = day {
                self.texts
                    .push(format!("trim(items.acquired_on) {comparison} ?"));
                self.values.push(Value::Text(DayRange::written(day)));
            }
        }
    }

    fn sql(&self) -> String {
        if self.texts.is_empty() {
            return String::new();
        }
        format!("WHERE ({})", self.texts.join(") AND ("))
    }
}

/// The condition of a status, by its name in [`ItemView::statuses`].
fn status(name: &str) -> Option<String> {
    Some(match name {
        "on_loan" => format!("{DUE} IS NOT NULL"),
        "in_transit" => format!("({MOVEMENT}) = 1"),
        "on_hold_shelf" => format!("({MOVEMENT}) = 2"),
        "lost" => "items.lost <> 0".to_owned(),
        "withdrawn" => "items.withdrawn <> 0".to_owned(),
        "damaged" => "items.damaged <> 0".to_owned(),
        "restricted" => "items.restricted <> 0".to_owned(),
        "not_for_loan" => format!("items.not_for_loan <> 0 OR ({MOVEMENT}) = 3"),
        _ => return None,
    })
}

/// The `ORDER BY` of an order: Items without the value last either way, and ties by
/// number.
fn order_by(order: ItemOrder, descending: bool) -> String {
    let way = if descending { "DESC" } else { "ASC" };
    // Of an accession number, the whole numbers go first, by their value.
    let keys: &[&str] = match order {
        ItemOrder::Barcode | ItemOrder::Shelf => &["items.barcode"],
        ItemOrder::Accession => &[
            "nullif(trim(items.inventory_number), '')",
            "nullif(trim(items.inventory_number), '') GLOB '*[^0-9]*'",
            "CASE WHEN nullif(trim(items.inventory_number), '') NOT GLOB '*[^0-9]*'
                  THEN CAST(trim(items.inventory_number) AS INTEGER) END",
        ],
        ItemOrder::Title => &["(SELECT works.sort_key
              FROM instances JOIN works ON works.id = instances.work_id
              WHERE instances.id = items.instance_id)"],
        ItemOrder::Acquired => &[
            "CASE WHEN date(trim(items.acquired_on)) = trim(items.acquired_on)
                  THEN trim(items.acquired_on) END",
        ],
        ItemOrder::Price => &["items.price_cents"],
    };
    let Some((value, finer)) = keys.split_first() else {
        return String::new();
    };
    let mut terms = vec![format!("{value} IS NULL")];
    terms.extend(finer.iter().map(|key| format!("{key} {way}")));
    terms.push(format!("{value} {way}"));
    terms.push("items.id".to_owned());
    format!("ORDER BY {}", terms.join(", "))
}

fn whole(number: usize) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// The numbers of the page's Items, in order.
fn page(
    c: &Connection,
    conditions: &Conditions,
    (order, descending): (ItemOrder, bool),
    (offset, limit): (usize, usize),
) -> rusqlite::Result<Vec<i64>> {
    let condition = conditions.sql();
    if order == ItemOrder::Shelf {
        let mut marks = c
            .prepare(&format!(
                "SELECT items.id, items.call_number {FROM} {condition}"
            ))?
            .query_map(params_from_iter(&conditions.values), |row| {
                let text: Option<String> = row.get(1)?;
                let mark = text.and_then(|text| ShelfMark::read(&text, ShelfScheme::Dewey));
                Ok((mark, row.get::<_, i64>(0)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // As the inventory orders a shelf: what the scheme places, then what it does not,
        // then what has no call number.
        marks.sort_by(|(a, first), (b, second)| {
            let group = |mark: &Option<ShelfMark>| match mark {
                Some(mark) if mark.placement() == Placement::ByScheme => 0,
                Some(_) => 1,
                None => 2,
            };
            let marks = if descending { b.cmp(a) } else { a.cmp(b) };
            group(a)
                .cmp(&group(b))
                .then(marks)
                .then_with(|| first.cmp(second))
        });
        return Ok(marks
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|(_, id)| id)
            .collect());
    }
    let mut values = conditions.values.clone();
    values.extend([Value::Integer(whole(limit)), Value::Integer(whole(offset))]);
    c.prepare(&format!(
        "SELECT items.id {FROM} {condition} {} LIMIT ? OFFSET ?",
        order_by(order, descending)
    ))?
    .query_map(params_from_iter(&values), |row| row.get(0))?
    .collect()
}

/// The Items of `ids`, in that order.
fn items(c: &Connection, ids: &[i64]) -> rusqlite::Result<Vec<FoundItem>> {
    let list: Vec<String> = ids.iter().map(ToString::to_string).collect();
    let mut found: Vec<FoundItem> = c
        .prepare(&format!(
            "SELECT items.id, items.barcode, items.inventory_number, items.home_branch,
                items.policy_id, items.call_number, items.sublocation_id, items.collection_id,
                items.not_for_loan, items.damaged, items.lost, items.withdrawn,
                items.restricted, {DUE}, {MOVEMENT}, items.acquired_on, instances.title,
                items.price_cents, items.replacement_price_cents, works.id, works.hub_id,
                EXISTS (SELECT 1 FROM opac_hidden_items h WHERE h.id = items.id),
                item_sources.source, items.holding_branch
         FROM json_each(?1) AS asked
         JOIN items ON items.id = asked.value
         JOIN instances ON instances.id = items.instance_id
         JOIN works ON works.id = instances.work_id
         LEFT JOIN item_sources ON item_sources.item_id = items.id
         ORDER BY asked.key"
        ))?
        .query_map([format!("[{}]", list.join(","))], |row| {
            Ok(FoundItem {
                view: ItemView {
                    id: ItemId(row.get(0)?),
                    barcode: row.get(1)?,
                    inventory_number: row.get(2)?,
                    home_branch: BranchId(row.get(3)?),
                    holding_branch: BranchId(row.get(23)?),
                    policy: PolicyId(row.get(4)?),
                    call_number: row.get(5)?,
                    location: row.get::<_, Option<i64>>(6)?.map(SublocationId),
                    collection: row.get::<_, Option<i64>>(7)?.map(CollectionId),
                    status: status_at(row, 8)?,
                    due: loaned_until(row, 13)?,
                    movement: movement_at(row, 14)?,
                    acquired_on: row.get(15)?,
                    opac_hidden: row.get(21)?,
                    courses: Vec::new(),
                    taken: Vec::new(),
                    source: crate::gifts::source_at(row, 22)?,
                },
                title: row.get(16)?,
                family: match row.get::<_, Option<i64>>(20)? {
                    Some(hub) => FamilyHead::Hub(HubId(hub)),
                    None => FamilyHead::Work(WorkId(row.get(19)?)),
                },
                price: row.get::<_, Option<i64>>(17)?.map(Money),
                replacement_price: row.get::<_, Option<i64>>(18)?.map(Money),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    crate::course_rules::fill(c, found.iter_mut().map(|one| &mut one.view))?;
    Ok(found)
}

fn found(
    c: &Connection,
    asked: &ItemsAsked,
    (offset, limit): (usize, usize),
) -> rusqlite::Result<ItemsFound> {
    // One snapshot: the count and the page are of the same Items.
    let c = c.unchecked_transaction()?;
    let conditions = Conditions::of(asked);
    let total = count(&c, &conditions)?;
    let order = if asked.order == ItemOrder::Shelf && total > SHELF_ORDER_LIMIT {
        ItemOrder::Barcode
    } else {
        asked.order
    };
    let ids = page(&c, &conditions, (order, asked.descending), (offset, limit))?;
    Ok(ItemsFound {
        total,
        order,
        items: items(&c, &ids)?,
    })
}

fn count(c: &Connection, conditions: &Conditions) -> rusqlite::Result<usize> {
    let total: i64 = c
        .prepare(&format!("SELECT count(*) {FROM} {}", conditions.sql()))?
        .query_row(params_from_iter(&conditions.values), |row| row.get(0))?;
    Ok(usize::try_from(total).unwrap_or(0))
}

fn part(
    c: &Connection,
    asked: &ItemsAsked,
    after: ItemId,
    limit: usize,
) -> rusqlite::Result<ItemsPart> {
    let c = c.unchecked_transaction()?;
    let mut conditions = Conditions::of(asked);
    conditions.texts.push("items.id > ?".to_owned());
    conditions.values.push(Value::Integer(after.0));
    let left = count(&c, &conditions)?;
    let condition = conditions.sql();
    conditions.values.push(Value::Integer(whole(limit)));
    let items = c
        .prepare(&format!(
            "SELECT items.id {FROM} {condition} ORDER BY items.id LIMIT ?"
        ))?
        .query_map(params_from_iter(&conditions.values), |row| {
            row.get(0).map(ItemId)
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(ItemsPart { left, items })
}

impl ItemsFoundReader for ElzevirStore {
    fn items_found(
        &self,
        asked: &ItemsAsked,
        offset: usize,
        limit: usize,
    ) -> Result<ItemsFound, CatalogReadError> {
        self.readers()
            .read(|c| found(c, asked, (offset, limit)))
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }

    fn items_after(
        &self,
        asked: &ItemsAsked,
        after: ItemId,
        limit: usize,
    ) -> Result<ItemsPart, CatalogReadError> {
        self.readers()
            .read(|c| part(c, asked, after, limit))
            .map_err(|e: rusqlite::Error| CatalogReadError(e.to_string()))
    }
}
