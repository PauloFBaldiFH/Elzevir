// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's choice of sending the Items with the records others harvest
//! (docs/specs/opac/oai-pmh.md, items 15a and 15b), and the datestamps it moves.

use rusqlite::{Connection, params};

use crate::StoreError;

/// Whether the Items go out.
pub(crate) fn sent(connection: &Connection) -> rusqlite::Result<bool> {
    connection
        .prepare_cached("SELECT harvest_items FROM catalog_settings WHERE id = 1")?
        .query_row([], |row| row.get(0))
}

/// How many records of the OPAC have an Item it shows.
pub(crate) fn records(connection: &Connection) -> rusqlite::Result<u64> {
    let records: i64 = connection.query_row(
        "SELECT count(DISTINCT instance_id) FROM items
         WHERE id NOT IN (SELECT id FROM opac_hidden_items)
           AND instance_id NOT IN (SELECT id FROM opac_hidden_instances)",
        [],
        |row| row.get(0),
    )?;
    Ok(u64::try_from(records).unwrap_or(0))
}

/// Saves the choice over the version read; how many rows it changed. Every record with an
/// Item then reads otherwise, so its datestamp moves and harvesters ask for it again.
pub(crate) fn choose(
    connection: &Connection,
    on: bool,
    row_version: i64,
) -> rusqlite::Result<usize> {
    let turned = sent(connection)? != on;
    let changed = connection.execute(
        "UPDATE catalog_settings SET harvest_items = ?1, row_version = row_version + 1
         WHERE id = 1 AND row_version = ?2",
        params![on, row_version],
    )?;
    if changed == 1 && turned {
        connection.execute(
            "UPDATE instance_datestamps SET changed_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
             WHERE instance_id IN (SELECT instance_id FROM items)",
            [],
        )?;
    }
    Ok(changed)
}

/// Adds the choice, off as in Koha, and what moves the datestamp of a record when the desk
/// changes an Item that goes out. Editing, adding, moving and deleting an Item already
/// move the version of its Instance, and with it the datestamp.
pub(crate) fn migrate(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'harvest_items')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN harvest_items INTEGER NOT NULL DEFAULT 0
                 CHECK (harvest_items IN (0, 1));",
        )?;
    }
    connection.execute_batch(include_str!("harvest_items.sql"))?;
    Ok(())
}
