// SPDX-License-Identifier: GPL-3.0-or-later
//! What was deleted leaves the database file too (docs/specs/operations/deleted-data.md).
//!
//! `SQLite` only marks the space of a deleted row as free, so its text stays in the file and
//! in every copy of it. Each connection that writes now erases as it deletes. A database from
//! before that is rewritten once, and the mark in its header says that it was.

use rusqlite::Connection;

use crate::StoreError;
use crate::schema;

/// The `application_id` of a database whose free space holds nothing. It is a number in the
/// header of the file, which a backup carries along: an older backup that is restored is due
/// again by itself.
const CLEAN: i64 = 1;

/// The largest database that is rewritten while it opens, which takes a few seconds. A larger
/// one waits for the night.
const WHILE_OPENING: i64 = 512 * 1024 * 1024;

fn number(connection: &Connection, sql: &str) -> Result<i64, StoreError> {
    Ok(connection.query_row(sql, [], |row| row.get(0))?)
}

/// The bytes of the database, when its free space still has to be cleaned.
pub(crate) fn due(connection: &Connection) -> Result<Option<u64>, StoreError> {
    if number(connection, "PRAGMA application_id")? == CLEAN {
        return Ok(None);
    }
    let bytes = number(connection, "PRAGMA page_count")?
        .saturating_mul(number(connection, "PRAGMA page_size")?);
    Ok(Some(u64::try_from(bytes).unwrap_or_default()))
}

/// Marks a database with nothing in its free space, such as one that was just created.
///
/// The index of the patrons' names is a file inside the file: it keeps the words of a deleted
/// name until its parts are joined, unless it is told to erase them too.
pub(crate) fn mark(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch(
        "INSERT INTO patron_names (patron_names, rank) VALUES ('secure-delete', 1);",
    )?;
    connection.pragma_update(None, "application_id", CLEAN)?;
    Ok(())
}

/// Rewrites the database without its free space. Nothing changes for who reads it, and a
/// rewrite that fails or is cut short leaves the database as it was.
pub(crate) fn clean(connection: &Connection) -> Result<(), StoreError> {
    connection.execute_batch("INSERT INTO patron_names (patron_names) VALUES ('optimize');")?;
    // The rewrite is as large as the database, so it does not fit in memory.
    connection.execute_batch("PRAGMA temp_store = FILE;")?;
    let rewritten = connection.execute_batch("VACUUM;");
    connection.execute_batch(schema::TEMPORARY)?;
    rewritten?;
    mark(connection)?;
    // The old pages are still in the journal until it starts again. A reader may hold it now,
    // and then the next checkpoint does it.
    connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    Ok(())
}

/// Cleans a small database as it opens. One that cannot be cleaned now stays due, and opens.
pub(crate) fn clean_while_opening(connection: &Connection) -> Result<(), StoreError> {
    if due(connection)?.is_some_and(|bytes| i64::try_from(bytes).is_ok_and(|b| b <= WHILE_OPENING))
    {
        drop(clean(connection));
    }
    Ok(())
}
