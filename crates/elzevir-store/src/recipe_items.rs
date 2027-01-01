// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of a recipe page (ADR 0018; spec `import-recipe.md`, Writing
//! items). The preview and the writer read, for each Item row, the Item its
//! identity is bound to or the Item that has its barcode; the decision is
//! the app's [`ItemBatch`], so both decide alike.
use crate::{CommandFailed, StoreError, WriteTx, catalog, import_register, record_bin};
use elzevir_app::{
    catalog::{CatalogCommand, CatalogOutput},
    commands::{WriteOutput, WriteRefusal},
    import::recipe::{
        item_write::{Holder, ItemBatch, ItemOutcome, SeenItem, Title, barcode},
        project::{ITEM_SYSTEM, ProjectedItem, ProjectedRow, SYSTEM},
        write::{OnMatch, Outcome},
    },
    items::{ItemFields, ItemRow, ItemsUpdate},
};
use elzevir_domain::{
    catalog::{
        BatchId, BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
    },
    statement::EntityKind,
};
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

/// The outcome of each copy of each row, in row and copy order, and what
/// was read for the stamp.
pub(super) fn decide(
    c: &Connection,
    origin: &str,
    (batch, on_match): (&mut ItemBatch, OnMatch),
    rows: &[ProjectedRow],
    outcomes: &[Outcome],
) -> Result<(Vec<Vec<ItemOutcome>>, Vec<SeenItem>), String> {
    let codes = crate::items::code_lists(c).map_err(|_| UNAVAILABLE)?;
    let mut decided = Vec::with_capacity(rows.len());
    let mut observed = Vec::new();
    for (row, outcome) in rows.iter().zip(outcomes) {
        let title = Title::of(outcome, on_match);
        let mut copies = Vec::with_capacity(row.items.len());
        for item in &row.items {
            let seen = seen(c, origin, item)?;
            copies.push(batch.classify(item, &codes, &seen, title));
            observed.push(seen);
        }
        decided.push(copies);
    }
    Ok((decided, observed))
}

/// Counts of what [`write`] did.
#[derive(Default)]
pub(super) struct Wrote {
    pub(super) created: usize,
    pub(super) bound: usize,
}

/// The Instance and import activity a written page's copies go with.
pub(super) struct Written<'a> {
    /// For each row, the Instance its title now has.
    pub(super) instances: &'a [Option<i64>],
    /// The page's import activity.
    pub(super) activity: i64,
    /// The number of the import.
    pub(super) batch: BatchId,
}

/// Writes the Items of a confirmed page once its titles are written. New
/// Items are saved per Instance in row order, and every new or matched Item
/// gets its identity; a copy read from the item member also gets its source
/// row.
pub(super) fn write(
    tx: &WriteTx<'_>,
    origin: &str,
    rows: &[ProjectedRow],
    decided: &[Vec<ItemOutcome>],
    written: &Written<'_>,
) -> Result<Wrote, CommandFailed<WriteRefusal>> {
    let c = tx.connection();
    let mut wrote = Wrote::default();
    // New Items grouped by Instance, each group in row order.
    let mut groups: Vec<(i64, Vec<(&ProjectedItem, ItemFields)>)> = Vec::new();
    for ((row, outcomes), instance) in rows.iter().zip(decided).zip(written.instances) {
        for (item, outcome) in row.items.iter().zip(outcomes) {
            match (outcome, instance) {
                (ItemOutcome::New { fields }, Some(instance)) => {
                    let entry = (item, (**fields).clone());
                    match groups.iter_mut().find(|(id, _)| id == instance) {
                        Some((_, group)) => group.push(entry),
                        None => groups.push((*instance, vec![entry])),
                    }
                }
                (ItemOutcome::Matched { item: stored }, Some(instance)) => {
                    bind(c, origin, &item.external_id, *stored)?;
                    let block = record_bin::entity(EntityKind::Item, *stored);
                    import_register::bound(tx, written.batch, InstanceId(*instance), block)?;
                    keep(c, origin, item, *instance, written.activity)?;
                    wrote.bound += 1;
                }
                (ItemOutcome::New { .. } | ItemOutcome::Matched { .. }, None) => {
                    return Err(super::refused("recipe item without title"));
                }
                _ => {}
            }
        }
    }
    for (instance, group) in groups {
        let saved = save(tx, instance, &group)?;
        for ((item, _), id) in group.iter().zip(saved) {
            bind(c, origin, &item.external_id, id)?;
            import_register::added_item(tx, written.batch, InstanceId(instance), ItemId(id))?;
            keep(c, origin, item, instance, written.activity)?;
            wrote.created += 1;
        }
    }
    Ok(wrote)
}

/// Keeps the source row of a copy read from the item member; a copy on the
/// subject has its title row's. A row kept by an earlier import of the same
/// identity on this Instance, whose Item was since deleted, is replaced.
fn keep(
    c: &Connection,
    origin: &str,
    item: &ProjectedItem,
    instance: i64,
    activity: i64,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let Some(lineage) = &item.lineage else {
        return Ok(());
    };
    let preserved = serde_json::to_string(&lineage.preserved)
        .map_err(|_| super::refused("invalid preserved cells"))?;
    c.execute(
        "INSERT INTO import_source_rows (origin, system, external_id, instance_id,
             activity_id, row_sha256, preserved)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT (origin, system, external_id, instance_id) DO UPDATE SET
             activity_id = excluded.activity_id, row_sha256 = excluded.row_sha256,
             preserved = excluded.preserved",
        params![
            origin,
            ITEM_SYSTEM,
            item.external_id,
            instance,
            activity,
            lineage.row_sha256,
            preserved
        ],
    )
    .map_err(StoreError::from)?;
    Ok(())
}

/// Adds the new Items of one Instance as the sheet form does, without
/// automatic barcodes: an Item left without one was accepted that way.
fn save(
    tx: &WriteTx<'_>,
    instance: i64,
    group: &[(&ProjectedItem, ItemFields)],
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
                replacement_price: elzevir_app::items::ReplacementPrice::Kept,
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
