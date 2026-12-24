// SPDX-License-Identifier: GPL-3.0-or-later
//! The call numbers the library chose to keep, on SQLite
//! (docs/specs/catalog/call-number.md, section 44).

use std::collections::HashSet;

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::commands::WriteRefusal;
use elzevir_app::kept_numbers::{KeepNumbers, NumbersKept};
use elzevir_domain::catalog::{InstanceId, ItemId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::cached::CachedStatements;
use crate::catalog::refused;
use crate::{CommandFailed, StoreError, WriteTx};

/// Makes or takes away the marks inside the writer's transaction. The Items do not change, so
/// their versions stay.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &KeepNumbers,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    command
        .check()
        .map_err(|refusal| refused(CatalogRefusal::CallNumbers(refusal)))?;
    Ok(CatalogOutput::NumbersKept(write(tx, command)?))
}

fn write(tx: &WriteTx<'_>, command: &KeepNumbers) -> Result<NumbersKept, StoreError> {
    let connection = tx.connection();
    let mut done = NumbersKept::default();
    for (item, number) in &command.items {
        let found: Option<(i64, bool)> = connection
            .query_row_cached(
                "SELECT i.instance_id, coalesce(k.number = i.call_number, 0)
                 FROM items i LEFT JOIN kept_call_numbers k ON k.item_id = i.id
                 WHERE i.id = ?1 AND i.call_number = ?2",
                params![item.0, number],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        let Some((instance, kept)) = found else {
            done.other.push(*item);
            continue;
        };
        if kept == command.keep {
            done.right += 1;
            continue;
        }
        if command.keep {
            connection.execute_cached(
                "INSERT OR REPLACE INTO kept_call_numbers (item_id, number, author_id, kept_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![item.0, number, tx.actor(), command.at.as_second()],
            )?;
        } else {
            connection.execute_cached(
                "DELETE FROM kept_call_numbers WHERE item_id = ?1",
                params![item.0],
            )?;
        }
        done.changed.push((*item, InstanceId(instance)));
    }
    Ok(done)
}

/// The Items of `instance` whose number the library keeps.
pub(crate) fn of_instance(
    connection: &Connection,
    instance: InstanceId,
) -> rusqlite::Result<HashSet<ItemId>> {
    connection
        .prepare_cached(
            "SELECT i.id FROM items i JOIN kept_call_numbers k
                 ON k.item_id = i.id AND k.number = i.call_number
             WHERE i.instance_id = ?1",
        )?
        .query_map([instance.0], |row| row.get(0).map(ItemId))?
        .collect()
}

/// Takes away the marks of the Items that `deletion` had, before they go for good.
pub(crate) fn forget(connection: &Connection, deletion: i64) -> rusqlite::Result<()> {
    connection.execute(
        "DELETE FROM kept_call_numbers
         WHERE item_id IN (SELECT id FROM deleted_items
                           WHERE audit_seq = ?1 AND image IS NOT NULL AND purged_at IS NULL)",
        params![deletion],
    )?;
    Ok(())
}
