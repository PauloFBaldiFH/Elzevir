// SPDX-License-Identifier: GPL-3.0-or-later
//! How the connections of the database are opened (docs/architecture/05-implementation-decisions.md,
//! §3).

use std::path::Path;
use std::time::Duration;

use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags};

use super::migrate;
#[cfg(test)]
use super::migrate_range;
use crate::StoreError;

/// How long a connection waits on a lock before failing. With a single writer this only
/// covers checkpoints and external tools; it is not part of normal operation.
const BUSY_TIMEOUT: Duration = Duration::from_secs(5);

/// Where a connection keeps what lasts only for one question.
pub(crate) const TEMPORARY: &str = "PRAGMA temp_store = MEMORY;";

/// Creates the file of a new database, which only this account of the computer reads. The
/// files that `SQLite` keeps beside it get the same access.
#[cfg(unix)]
fn create_private(path: &Path) {
    use std::os::unix::fs::OpenOptionsExt as _;
    let created = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path);
    // One that exists keeps its access, and `SQLite` says why another cannot be created.
    drop(created);
}

/// Opens the writable connection, sets the PRAGMAs and applies pending migrations.
pub(crate) fn open_writer(path: &Path) -> Result<Connection, StoreError> {
    #[cfg(any(test, feature = "ready-database"))]
    crate::ready_database::place(path)?;
    open_and_migrate(path)
}

/// [`open_writer`], always from what is at `path`: a new database runs every migration.
pub(crate) fn open_and_migrate(path: &Path) -> Result<Connection, StoreError> {
    #[cfg(unix)]
    create_private(path);
    let mut connection = Connection::open(path)?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    stable_plans(&connection)?;
    crate::names::teach_order(&connection)?;
    // A commit is on the disk before anyone is told it is done, so a power cut loses nothing
    // already confirmed (docs/specs/operations/store-shutdown.md). `fullfsync` is for macOS.
    connection.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = FULL;
         PRAGMA fullfsync = ON;
         PRAGMA foreign_keys = ON;
         PRAGMA secure_delete = ON;",
    )?;
    connection.execute_batch(TEMPORARY)?;
    let new: bool = connection.query_row("PRAGMA user_version", [], |row| {
        row.get::<_, i64>(0).map(|version| version == 0)
    })?;
    migrate(&mut connection)?;
    if new {
        crate::deleted_data::mark(&connection)?;
    } else {
        crate::deleted_data::clean_while_opening(&connection)?;
    }
    Ok(connection)
}

/// A new database with the first `version` migrations only, as the program of that time left it.
#[cfg(test)]
pub(crate) fn open_as_of(path: &Path, version: i64) -> Result<Connection, StoreError> {
    let mut connection = Connection::open(path)?;
    migrate_range(&mut connection, 0, 60.min(version), true)?;
    migrate_range(&mut connection, 60, version, true)?;
    Ok(connection)
}

/// Opens a read-only connection for the pool.
pub(crate) fn open_reader(path: &Path) -> Result<Connection, StoreError> {
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.busy_timeout(BUSY_TIMEOUT)?;
    stable_plans(&connection)?;
    crate::names::teach_order(&connection)?;
    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY;")?;
    Ok(connection)
}

/// Plans that do not depend on the values bound (SQLite's query planner stability
/// guarantee), so that a statement kept in the connection's cache stays prepared (task
/// 9.9). Otherwise SQLite marks a statement whose plan looked at a bound value (an
/// `x = ?` it estimates, a `LIKE ?`, a `LIMIT ?`), and rusqlite clearing the bindings
/// when the statement goes back to its cache makes SQLite prepare it again on the next
/// use: more than half of the search index's time in an import went there.
fn stable_plans(connection: &Connection) -> Result<(), StoreError> {
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    Ok(())
}
