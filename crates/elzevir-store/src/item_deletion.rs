// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.delete_items`: the Items of a list deleted one by one, each checked for
//! Koha's reasons to keep it, every Item that passes moved to `deleted_items` in one
//! transaction, then the Instances left without Items when asked (docs/specs/catalog/
//! item-batches.md, items 23 to 31).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_deletion::{
    DeleteRefusal, DeletedList, DeletedOutcome, DeletedResult, ItemDeletion,
};
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{record_changed, refused};
use crate::statements::{kind_number, read_statements};
use crate::{CommandFailed, StoreError, WriteTx};

/// `catalog.delete_items`. Koha: `Koha::BackgroundJob::BatchDeleteItem`, which runs
/// `Koha::Item::safe_delete` for each Item: the Items that pass are deleted, each other
/// one is kept with its first reason.
pub(crate) fn delete_items(
    tx: &WriteTx<'_>,
    deletion: &ItemDeletion,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    // The command may come from anywhere that serializes one: its rules hold here too.
    let deletion = deletion
        .rechecked()
        .map_err(|refusal| refused(CatalogRefusal::ItemList(refusal)))?;
    let mut deleted = DeletedList {
        items: delete_each(tx, &deletion.items)?,
        records: Vec::new(),
    };
    // In the same transaction, as Koha's job does, once every Item went (item 31).
    if deletion.delete_empty {
        deleted.records = crate::instance_deletion::delete_emptied(tx, &deleted)?;
    }
    Ok(CatalogOutput::ItemsDeleted(deleted))
}

/// Deletes each of `items` that Koha's reasons let go, in order, and says what happened
/// to each; a serial issue's deletion uses it for the issue's Items (receiving.md,
/// item 14). Koha: `Koha::Item::safe_delete`.
pub(crate) fn delete_each(
    tx: &WriteTx<'_>,
    items: &[ItemId],
) -> Result<Vec<DeletedOutcome>, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let mut outcomes = Vec::with_capacity(items.len());
    let mut emptied: Vec<InstanceId> = Vec::new();
    for &item in items {
        let Some((instance, label)) = found(connection, item).map_err(StoreError::from)? else {
            outcomes.push(DeletedOutcome {
                item,
                instance: None,
                label: item.0.to_string(),
                result: DeletedResult::Gone,
            });
            continue;
        };
        // The Items already deleted are gone from `items`, so the last-Item reason counts
        // what this list left (item 25), as Koha's reads inside its transaction do.
        let refusal = first_refusal(connection, item, instance).map_err(StoreError::from)?;
        let result = if let Some(reason) = refusal {
            DeletedResult::Refused(reason)
        } else {
            move_to_deleted(tx, item, instance)?;
            if !emptied.contains(&instance) {
                emptied.push(instance);
            }
            DeletedResult::Deleted
        };
        outcomes.push(DeletedOutcome {
            item,
            instance: Some(instance),
            label,
            result,
        });
    }
    // Once per Instance, however many of its Items went (item 28).
    for &instance in &emptied {
        record_changed(tx, instance)?;
    }
    Ok(outcomes)
}

/// The Instance of `item` and how a person finds it, or `None` when it is gone.
fn found(connection: &Connection, item: ItemId) -> rusqlite::Result<Option<(InstanceId, String)>> {
    connection
        .prepare_cached(
            "SELECT instance_id, coalesce(barcode, inventory_number, CAST(id AS TEXT))
             FROM items WHERE id = ?1",
        )?
        .query_row(params![item.0], |row| {
            Ok((InstanceId(row.get(0)?), row.get(1)?))
        })
        .optional()
}

/// The first reason to keep `item`, in Koha's order (`Koha::Item::safe_to_delete`), then
/// Elzevir's own (items 23 and 24).
fn first_refusal(
    connection: &Connection,
    item: ItemId,
    instance: InstanceId,
) -> rusqlite::Result<Option<DeleteRefusal>> {
    for reason in DeleteRefusal::ALL {
        if applies(connection, reason, item, instance)? {
            return Ok(Some(reason));
        }
    }
    Ok(None)
}

/// Whether `reason` keeps `item`.
fn applies(
    connection: &Connection,
    reason: DeleteRefusal,
    item: ItemId,
    instance: InstanceId,
) -> rusqlite::Result<bool> {
    let ask = |sql: &str, id: i64| -> rusqlite::Result<bool> {
        connection
            .prepare_cached(sql)?
            .query_row(params![id], |row| row.get(0))
    };
    match reason {
        // Koha: `$self->checkout`.
        DeleteRefusal::OnLoan => ask(
            "SELECT EXISTS (SELECT 1 FROM loans WHERE item_id = ?1)",
            item.0,
        ),
        // Koha: `$self->holds->filter_by_found`: set aside, waiting or in transit to the
        // pickup branch.
        DeleteRefusal::FillsHold => ask(
            "SELECT EXISTS (SELECT 1 FROM holds WHERE item_id = ?1 AND found IS NOT NULL)",
            item.0,
        ),
        // Koha: `$self->holds->count`, any hold that names the Item.
        DeleteRefusal::HasHolds => ask(
            "SELECT EXISTS (SELECT 1 FROM holds WHERE item_id = ?1)",
            item.0,
        ),
        // Koha: `C4::Items::GetAnalyticsCount`, other records linking to the Item.
        DeleteRefusal::Linked => ask(
            "SELECT EXISTS (SELECT 1 FROM statements WHERE entity_kind = 4 AND entity_id = ?1)",
            item.0,
        ),
        // Koha: `$self->biblio->items->count == 1` and holds on the record that name no
        // Item.
        DeleteRefusal::LastItemForHold => ask(
            "SELECT (SELECT count(*) FROM items WHERE instance_id = ?1) = 1
                    AND EXISTS (SELECT 1 FROM holds WHERE instance_id = ?1 AND item_id IS NULL)",
            instance.0,
        ),
        DeleteRefusal::InTransit => ask(
            "SELECT EXISTS (SELECT 1 FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL)",
            item.0,
        ),
    }
}

/// Moves `item` to `deleted_items` with its columns, its statements, the title of its
/// Instance, and when and by whom, then deletes it (item 27). Koha:
/// `Koha::Item::move_to_deleted`, then `delete`. Its origins, serial issue and history
/// of issues go with it (`ON DELETE CASCADE`); the history that names it keeps its number.
fn move_to_deleted(
    tx: &WriteTx<'_>,
    item: ItemId,
    instance: InstanceId,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let subject = EntityRef {
        entity: EntityKind::Item,
        id: item.0,
    };
    let statements =
        serde_json::to_string(&read_statements(connection, subject)?).map_err(StoreError::from)?;
    connection
        .execute(
            // The time is the database's, in UTC, as the audit log keeps it.
            "INSERT INTO deleted_items (
                 id, instance_id, title, barcode, inventory_number, home_branch,
                 holding_branch, policy_id, call_number, copy_number, sublocation_id,
                 collection_id, not_for_loan, damaged, lost, withdrawn, restricted,
                 price_cents, replacement_price_cents, acquired_on, last_seen, lost_on,
                 damaged_on, withdrawn_on, statements, deleted_at, deleted_by)
             SELECT i.id, i.instance_id, n.title, i.barcode, i.inventory_number,
                    i.home_branch, i.holding_branch, i.policy_id, i.call_number,
                    i.copy_number, i.sublocation_id, i.collection_id, i.not_for_loan,
                    i.damaged, i.lost, i.withdrawn, i.restricted, i.price_cents,
                    i.replacement_price_cents, i.acquired_on, i.last_seen, i.lost_on,
                    i.damaged_on, i.withdrawn_on, ?2,
                    strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), ?3
             FROM items i JOIN instances n ON n.id = i.instance_id
             WHERE i.id = ?1 AND i.instance_id = ?4",
            params![item.0, statements, tx.actor(), instance.0],
        )
        .map_err(StoreError::from)?;
    let kind = kind_number(EntityKind::Item);
    for sql in [
        // Nested statements go with their parent (`ON DELETE CASCADE`).
        "DELETE FROM statements WHERE subject_kind = ?1 AND subject_id = ?2",
        "DELETE FROM entity_classes WHERE subject_kind = ?1 AND subject_id = ?2",
    ] {
        connection
            .execute(sql, params![kind, item.0])
            .map_err(StoreError::from)?;
    }
    connection
        .execute("DELETE FROM items WHERE id = ?1", params![item.0])
        .map_err(StoreError::from)?;
    Ok(())
}
