// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.change_item_list`: the Items of a list changed one by one, every Item that
//! passes written in one transaction (docs/specs/catalog/item-batches.md, items 8 to 12).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_list::{ItemListChange, ItemResult, ListedFields, ListedOutcome};
use elzevir_app::items::ItemFields;
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, Money, PolicyId, SublocationId,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{record_changed, refused};
use crate::items::check_places;
use crate::{CommandFailed, StoreError, WriteTx};

/// One Item of the list as the change reads it.
struct Listed {
    instance: InstanceId,
    label: String,
    fields: ListedFields,
}

/// `catalog.change_item_list`. Koha: `Koha::Items::batch_update`, which skips the Items
/// that fail and counts an Item modified only when a value differs.
pub(crate) fn change_item_list(
    tx: &WriteTx<'_>,
    change: &ItemListChange,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    // The command may come from anywhere that serializes one: its rules hold here too.
    let change = ItemListChange::new(change.items.clone(), change.set.clone())
        .map_err(|refusal| refused(CatalogRefusal::ItemList(refusal)))?;
    let connection = tx.connection();
    let mut outcomes = Vec::with_capacity(change.items.len());
    let mut changed_instances: Vec<InstanceId> = Vec::new();
    for &item in &change.items {
        let Some(listed) = listed(connection, item).map_err(StoreError::from)? else {
            outcomes.push(ListedOutcome {
                item,
                instance: None,
                label: item.0.to_string(),
                result: ItemResult::Gone,
            });
            continue;
        };
        let mut after = listed.fields.clone();
        for set in &change.set {
            set.apply(&mut after);
        }
        let mut problems = Vec::new();
        check_places(connection, &places_of(&after), |column, problem| {
            problems.push((column, problem));
        })?;
        let columns = listed.fields.changed(&after);
        let result = if !problems.is_empty() {
            ItemResult::Refused { problems }
        } else if columns.is_empty() {
            ItemResult::Unchanged
        } else {
            write(connection, item, &after).map_err(StoreError::from)?;
            if !changed_instances.contains(&listed.instance) {
                changed_instances.push(listed.instance);
            }
            ItemResult::Changed { columns }
        };
        outcomes.push(ListedOutcome {
            item,
            instance: Some(listed.instance),
            label: listed.label,
            result,
        });
    }
    // Once per Instance, however many of its Items changed (item 11).
    for &instance in &changed_instances {
        record_changed(tx, instance)?;
    }
    Ok(CatalogOutput::ItemListChanged(outcomes))
}

/// The places of `fields`, as the grid's rule checks them.
fn places_of(fields: &ListedFields) -> ItemFields {
    ItemFields {
        barcode: None,
        inventory_number: None,
        home_branch: fields.home_branch,
        holding_branch: fields.holding_branch,
        policy: fields.policy,
        call_number: None,
        location: fields.location,
        collection: fields.collection,
        copy_number: None,
        price: None,
    }
}

/// `item` with the fields a list change reads, or `None` when it is gone (item 10).
fn listed(connection: &Connection, item: ItemId) -> Result<Option<Listed>, rusqlite::Error> {
    connection
        .prepare_cached(
            "SELECT instance_id, barcode, inventory_number, home_branch, holding_branch,
                    policy_id, sublocation_id, collection_id, call_number, copy_number,
                    price_cents, replacement_price_cents, acquired_on
             FROM items WHERE id = ?1",
        )?
        .query_row(params![item.0], |row| {
            let barcode: Option<String> = row.get(1)?;
            let inventory_number: Option<String> = row.get(2)?;
            Ok(Listed {
                instance: InstanceId(row.get(0)?),
                label: barcode
                    .or_else(|| inventory_number.clone())
                    .unwrap_or_else(|| item.0.to_string()),
                fields: ListedFields {
                    home_branch: BranchId(row.get(3)?),
                    holding_branch: BranchId(row.get(4)?),
                    policy: PolicyId(row.get(5)?),
                    location: row.get::<_, Option<i64>>(6)?.map(SublocationId),
                    collection: row.get::<_, Option<i64>>(7)?.map(CollectionId),
                    call_number: row.get(8)?,
                    copy_number: row.get(9)?,
                    inventory_number,
                    price: row.get::<_, Option<i64>>(10)?.map(Money),
                    replacement_price: row.get::<_, Option<i64>>(11)?.map(Money),
                    acquired_on: row.get(12)?,
                },
            })
        })
        .optional()
}

/// Writes the fields of one Item, moving its version.
fn write(connection: &Connection, item: ItemId, fields: &ListedFields) -> rusqlite::Result<()> {
    connection
        .prepare_cached(
            "UPDATE items SET home_branch = ?2, holding_branch = ?3, policy_id = ?4,
                              sublocation_id = ?5, collection_id = ?6, call_number = ?7,
                              copy_number = ?8, inventory_number = ?9, price_cents = ?10,
                              replacement_price_cents = ?11, acquired_on = ?12,
                              row_version = row_version + 1
             WHERE id = ?1",
        )?
        .execute(params![
            item.0,
            fields.home_branch.0,
            fields.holding_branch.0,
            fields.policy.0,
            fields.location.map(|id| id.0),
            fields.collection.map(|id| id.0),
            fields.call_number,
            fields.copy_number,
            fields.inventory_number,
            fields.price.map(|money| money.0),
            fields.replacement_price.map(|money| money.0),
            fields.acquired_on,
        ])?;
    Ok(())
}
