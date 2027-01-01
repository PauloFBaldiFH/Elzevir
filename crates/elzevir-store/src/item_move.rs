// SPDX-License-Identifier: GPL-3.0-or-later
//! `catalog.move_item` (docs/specs/catalog/moving.md).

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_move::{ItemMove, MovingItem};
use elzevir_domain::catalog::{InstanceId, ItemId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::{exists, record_changed, refused};
use crate::interlibrary::of_partner;
use crate::{CommandFailed, StoreError, WriteTx};

/// Moves the Item and the current holds that name it to the destination Instance; both
/// Instances get new versions and are reindexed (items 1 to 8).
///
/// Koha: `Koha::Item::move_to_biblio`
pub(crate) fn move_item(
    tx: &WriteTx<'_>,
    movement: &ItemMove,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let connection = tx.connection();
    let stored: Option<(i64, i64)> = connection
        .query_row(
            "SELECT instance_id, row_version FROM items WHERE id = ?1",
            params![movement.item.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(StoreError::from)?;
    let Some((from, current)) = stored else {
        return Err(refused(CatalogRefusal::UnknownItem(movement.item)));
    };
    if current != movement.version {
        return Err(refused(CatalogRefusal::Stale {
            read: movement.version,
            current,
        }));
    }
    if from == movement.to.0 {
        return Err(refused(CatalogRefusal::ItemAlreadyThere(movement.to)));
    }
    if !exists(
        connection,
        "SELECT 1 FROM instances WHERE id = ?1",
        movement.to.0,
    )? {
        return Err(refused(CatalogRefusal::UnknownInstance(movement.to)));
    }
    for record in [InstanceId(from), movement.to] {
        if of_partner(connection, record).map_err(StoreError::from)? {
            return Err(refused(CatalogRefusal::OfPartner));
        }
    }
    connection
        .execute(
            "UPDATE items SET instance_id = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![movement.item.0, movement.to.0],
        )
        .map_err(StoreError::from)?;
    // Holds keep their priority, as Koha's do: the queue is ordered again by the next
    // change of the destination's holds.
    let holds = connection
        .execute(
            "UPDATE holds SET instance_id = ?2 WHERE item_id = ?1",
            params![movement.item.0, movement.to.0],
        )
        .map_err(StoreError::from)?;
    crate::bookings::follow(connection, movement.item, (InstanceId(from), movement.to))
        .map_err(StoreError::from)?;
    let from = InstanceId(from);
    record_changed(tx, from)?;
    record_changed(tx, movement.to)?;
    Ok(CatalogOutput::ItemMoved {
        item: movement.item,
        from,
        to: movement.to,
        holds,
    })
}

/// The Item as the move dialog shows it, with the count of current holds that name it
/// (item 12).
pub(crate) fn moving_item(
    connection: &Connection,
    item: ItemId,
) -> Result<Option<MovingItem>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT instance_id, row_version, barcode, call_number,
                    (SELECT count(*) FROM holds WHERE holds.item_id = items.id)
             FROM items WHERE id = ?1",
            params![item.0],
            |row| {
                Ok(MovingItem {
                    item,
                    instance: InstanceId(row.get(0)?),
                    version: row.get(1)?,
                    barcode: row.get(2)?,
                    call_number: row.get(3)?,
                    // A count is never negative.
                    holds: usize::try_from(row.get::<_, i64>(4)?).unwrap_or_default(),
                })
            },
        )
        .optional()
}
