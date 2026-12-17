// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a recipe page (ADR 0018; spec `import-recipe.md`, Writing
//! items). The preview and the writer read, for each Item row, the Item its
//! identity is bound to or the Item that has its barcode; the decision is
//! the app's [`ItemBatch`], so both decide alike.
use crate::{CommandFailed, StoreError, WriteTx, catalog};
use elzevir_app::{
    catalog::{CatalogCommand, CatalogOutput},
    commands::{WriteOutput, WriteRefusal},
    import::recipe::{
        item_write::{Holder, ItemBatch, ItemChoice, ItemOutcome, SeenItem, Title, barcode},
        project::{ProjectedItem, ProjectedRow, SYSTEM},
        write::{OnMatch, Outcome},
    },
    items::{ItemFields, ItemRow, ItemsUpdate},
};
use elzevir_domain::catalog::{BranchId, CollectionId, InstanceId, Money, PolicyId, SublocationId};
use rusqlite::{Connection, OptionalExtension, Row, params};

use super::UNAVAILABLE;

/// What the catalog showed for one Item row.
fn seen(c: &Connection, origin: &str, item: &ProjectedItem) -> Result<SeenItem, String> {
    let bound = c
        .prepare_cached(
            "SELECT i.id, i.instance_id, i.barcode, i.inventory_number, i.home_branch,
                    i.holding_branch, i.policy_id, i.call_number, i.sublocation_id,
                    i.collection_id, i.copy_number, i.price_cents
             FROM item_origins k JOIN items i ON i.id = k.item_id
             WHERE k.origin = ?1 AND k.system = ?2 AND k.external_id = ?3",
        )
        .and_then(|mut q| {
            q.query_row(params![origin, SYSTEM, item.external_id], |r| {
                Ok((holder(r)?, fields(r)?))
            })
            .optional()
        })
        .map_err(|_| UNAVAILABLE)?;
    if let Some((holder, stored)) = bound {
        return Ok(SeenItem::Bound {
            holder,
            stored: Box::new(stored),
        });
    }
    let Some(code) = barcode(item) else {
        return Ok(SeenItem::Unbound { barcode: None });
    };
    let holder = c
        .prepare_cached("SELECT id, instance_id FROM items WHERE barcode = ?1")
        .and_then(|mut q| q.query_row(params![code], holder).optional())
        .map_err(|_| UNAVAILABLE)?;
    Ok(SeenItem::Unbound { barcode: holder })
}

fn holder(r: &Row<'_>) -> rusqlite::Result<Holder> {
    Ok(Holder {
        item: r.get(0)?,
        instance: r.get(1)?,
    })
}

/// The stored fields, from the third column on, in the grid's order.
fn fields(r: &Row<'_>) -> rusqlite::Result<ItemFields> {
    Ok(ItemFields {
        barcode: r.get(2)?,
        inventory_number: r.get(3)?,
        home_branch: BranchId(r.get(4)?),
        holding_branch: BranchId(r.get(5)?),
        policy: PolicyId(r.get(6)?),
        call_number: r.get(7)?,
        location: r.get::<_, Option<i64>>(8)?.map(SublocationId),
        collection: r.get::<_, Option<i64>>(9)?.map(CollectionId),
        copy_number: r.get(10)?,
        price: r.get::<_, Option<i64>>(11)?.map(Money),
    })
}

/// Each row's Item outcome, `None` for a row without an Item, and what was
/// read for the stamp.
pub(super) fn decide(
    c: &Connection,
    origin: &str,
    (choice, on_match): (&ItemChoice, OnMatch),
    rows: &[ProjectedRow],
    outcomes: &[Outcome],
) -> Result<(Vec<Option<ItemOutcome>>, Vec<SeenItem>), String> {
    let codes = crate::items::code_lists(c).map_err(|_| UNAVAILABLE)?;
    let mut batch: ItemBatch = choice.batch();
    let mut decided = Vec::with_capacity(rows.len());
    let mut observed = Vec::new();
    for (row, outcome) in rows.iter().zip(outcomes) {
        let Some(item) = &row.item else {
            decided.push(None);
            continue;
        };
        let seen = seen(c, origin, item)?;
        decided.push(Some(batch.classify(
            item,
            &codes,
            &seen,
            Title::of(outcome, on_match),
        )));
        observed.push(seen);
    }
    Ok((decided, observed))
}

/// Counts of what [`write`] did.
#[derive(Default)]
pub(super) struct Wrote {
    pub(super) created: usize,
    pub(super) bound: usize,
}

/// Writes the Items of a confirmed page once its titles are written:
/// `instances` holds, for each row, the Instance its title now has. New
/// Items are saved per Instance in row order, and every new or matched Item
/// gets the row's identity.
pub(super) fn write(
    tx: &WriteTx<'_>,
    origin: &str,
    rows: &[ProjectedRow],
    decided: &[Option<ItemOutcome>],
    instances: &[Option<i64>],
) -> Result<Wrote, CommandFailed<WriteRefusal>> {
    let c = tx.connection();
    let mut wrote = Wrote::default();
    // New Items grouped by Instance, each group in row order.
    let mut groups: Vec<(i64, Vec<(&str, ItemFields)>)> = Vec::new();
    for ((row, outcome), instance) in rows.iter().zip(decided).zip(instances) {
        let (Some(item), Some(outcome)) = (&row.item, outcome) else {
            continue;
        };
        match (outcome, instance) {
            (ItemOutcome::New { fields }, Some(instance)) => {
                let entry = (item.external_id.as_str(), (**fields).clone());
                match groups.iter_mut().find(|(id, _)| id == instance) {
                    Some((_, group)) => group.push(entry),
                    None => groups.push((*instance, vec![entry])),
                }
            }
            (ItemOutcome::Matched { item: stored }, _) => {
                bind(c, origin, &item.external_id, *stored)?;
                wrote.bound += 1;
            }
            (ItemOutcome::New { .. }, None) => {
                return Err(super::refused("recipe item without title"));
            }
            _ => {}
        }
    }
    for (instance, group) in groups {
        let saved = save(tx, instance, &group)?;
        for ((external_id, _), item) in group.iter().zip(saved) {
            bind(c, origin, external_id, item)?;
            wrote.created += 1;
        }
    }
    Ok(wrote)
}

/// Adds the new Items of one Instance as the sheet form does, without
/// automatic barcodes: an Item left without one was accepted that way.
fn save(
    tx: &WriteTx<'_>,
    instance: i64,
    group: &[(&str, ItemFields)],
) -> Result<Vec<i64>, CommandFailed<WriteRefusal>> {
    let row_version = tx
        .connection()
        .query_row(
            "SELECT row_version FROM instances WHERE id = ?1",
            params![instance],
            |r| r.get(0),
        )
        .map_err(StoreError::from)?;
    let update = ItemsUpdate {
        instance: InstanceId(instance),
        row_version,
        rows: group
            .iter()
            .map(|(_, fields)| ItemRow {
                id: None,
                fields: fields.clone(),
            })
            .collect(),
        automatic: None,
    };
    match catalog::apply(tx, &CatalogCommand::SaveItems(Box::new(update)))? {
        WriteOutput::Catalog(CatalogOutput::ItemsSaved { items, .. })
            if items.len() == group.len() =>
        {
            Ok(items.into_iter().map(|item| item.0).collect())
        }
        _ => Err(super::refused("missing item receipt")),
    }
}

fn bind(
    c: &Connection,
    origin: &str,
    external_id: &str,
    item: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    c.execute(
        "INSERT INTO item_origins(origin, system, external_id, item_id) VALUES (?1,?2,?3,?4)",
        params![origin, SYSTEM, external_id, item],
    )
    .map_err(StoreError::from)?;
    Ok(())
}
