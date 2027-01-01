// SPDX-License-Identifier: GPL-3.0-or-later
//! Consistent images from read-only sources; destinations are new standalone files.

use crate::{ReadPool, StoreError, schema};
use rusqlite::{
    Connection, OpenFlags,
    backup::{Backup, StepResult},
};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

/// Verified properties of a standalone Elzevir database image.
#[derive(Debug, Clone, Copy)]
pub struct SnapshotInfo {
    /// Schema version stored in the image.
    pub schema_version: i64,
    /// Image size in bytes.
    pub bytes: u64,
}

fn failure(message: &str) -> StoreError {
    StoreError::Backup(message.to_owned())
}

/// Newest database schema this binary can restore.
#[must_use]
pub fn supported_schema_version() -> i64 {
    schema::latest_version()
}

/// Verifies integrity and supported schema without opening a writable connection.
///
/// # Errors
/// Refuses links, non-files, corrupt/foreign images and newer schemas.
pub fn inspect_snapshot(path: &Path) -> Result<SnapshotInfo, StoreError> {
    inspect_snapshot_controlled(path, Arc::new(|| false))
}

/// Verifies an image with cooperative interruption of integrity checks.
///
/// # Errors
/// Returns cancellation, integrity, schema or SQLite failures.
pub fn inspect_snapshot_controlled(
    path: &Path,
    control: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<SnapshotInfo, StoreError> {
    if control() {
        return Err(failure("image verification interrupted"));
    }
    let metadata = std::fs::symlink_metadata(path).map_err(|_| failure("image unavailable"))?;
    if !metadata.is_file() || metadata.is_symlink() {
        return Err(failure("image must be a regular file"));
    }
    let mut connection = schema::open_reader(path)?;
    let check = Arc::clone(&control);
    connection.progress_handler(4096, Some(move || control()))?;
    let version: i64 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if version > supported_schema_version() {
        return Err(StoreError::SchemaTooNew {
            found: version,
            supported: supported_schema_version(),
        });
    }
    let tables: bool = connection.query_row("SELECT COUNT(*) = 2 FROM sqlite_schema WHERE type='table' AND name IN ('audit_log','effect_outbox')", [], |row| row.get(0))?;
    if version < 1 || !tables {
        return Err(failure("image is not an Elzevir database"));
    }
    let result: String = connection.query_row("PRAGMA integrity_check(1)", [], |row| row.get(0))?;
    if result != "ok" {
        return Err(failure("image integrity failed"));
    }
    crate::author_tables::verify(&connection, version, check.as_ref())?;
    Ok(SnapshotInfo {
        schema_version: version,
        bytes: metadata.len(),
    })
}

/// The number of the last command that the library in `path` recorded, 0 when none. It tells
/// a database that went on from a copy of it, whatever the schema of each.
///
/// # Errors
/// Fails when the file is not a readable Elzevir database.
pub fn last_recorded(path: &Path) -> Result<i64, StoreError> {
    let connection = schema::open_reader(path)?;
    Ok(
        connection.query_row("SELECT COALESCE(MAX(seq), 0) FROM audit_log", [], |row| {
            row.get(0)
        })?,
    )
}

fn snapshot(
    connection: &Connection,
    path: &Path,
    control: Arc<dyn Fn() -> bool + Send + Sync>,
) -> Result<SnapshotInfo, StoreError> {
    if control() {
        return Err(failure("snapshot interrupted"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(
        options
            .open(path)
            .map_err(|_| failure("snapshot destination must be new"))?,
    );
    let result = (|| {
        let mut destination = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        {
            // The copy goes on in the reading that is open. Without one, each command that is
            // recorded meanwhile makes it start again, and a busy desk keeps it from ending.
            let moment = connection.unchecked_transaction()?;
            moment.query_row("SELECT COUNT(*) FROM sqlite_schema", [], |_| Ok(()))?;
            let backup = Backup::new(&moment, &mut destination)?;
            let started = Instant::now();
            loop {
                if control() {
                    return Err(failure("snapshot interrupted"));
                }
                if started.elapsed() > Duration::from_mins(15) {
                    return Err(failure("snapshot deadline exceeded"));
                }
                match backup.step(128)? {
                    StepResult::Done => break,
                    StepResult::More => {}
                    StepResult::Busy | StepResult::Locked => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    _ => return Err(failure("unsupported snapshot state")),
                }
            }
        }
        // The artifact must not need a WAL or SHM file to be verified/restored.
        destination.execute_batch("PRAGMA journal_mode=DELETE; PRAGMA synchronous=FULL;")?;
        drop(destination);
        inspect_snapshot_controlled(path, control)
    })();
    if result.is_err() {
        // Only the file exclusively created above belongs to this operation.
        if std::fs::remove_file(path).is_err() {
            return Err(failure("snapshot failed and cleanup failed"));
        }
    }
    result
}

impl ReadPool {
    /// Whether the library has a bibliographic record or a patron: what a person registers.
    ///
    /// # Errors
    /// When SQLite cannot read the database.
    pub fn has_registered_anything(&self) -> Result<bool, StoreError> {
        self.read(|connection| {
            Ok(connection.query_row(
                "SELECT EXISTS (SELECT 1 FROM instances) OR EXISTS (SELECT 1 FROM patrons)",
                [],
                |row| row.get(0),
            )?)
        })
    }
    /// Copies a live WAL database through a pooled reader into a new standalone file.
    ///
    /// # Errors
    /// Returns SQLite, integrity, deadline or exclusive-destination failures.
    pub fn snapshot(&self, path: &Path) -> Result<SnapshotInfo, StoreError> {
        self.snapshot_controlled(path, Arc::new(|| false))
    }
    /// Copies an image while allowing an operational shutdown to interrupt it.
    ///
    /// # Errors
    /// Returns interruption, integrity, deadline or exclusive-destination failures.
    pub fn snapshot_controlled(
        &self,
        path: &Path,
        control: Arc<dyn Fn() -> bool + Send + Sync>,
    ) -> Result<SnapshotInfo, StoreError> {
        self.read(|connection| snapshot(connection, path, control))
    }
}

/// Makes a cold snapshot while the caller holds the institution lock.
///
/// # Errors
/// Refuses missing/invalid sources and existing destinations; never migrates the source.
pub fn snapshot_offline(source: &Path, destination: &Path) -> Result<SnapshotInfo, StoreError> {
    let metadata = std::fs::symlink_metadata(source).map_err(|_| failure("source unavailable"))?;
    if !metadata.is_file() || metadata.is_symlink() {
        return Err(failure("source must be a regular file"));
    }
    let connection = Connection::open_with_flags(
        source,
        OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_NO_MUTEX
            | OpenFlags::SQLITE_OPEN_NOFOLLOW,
    )?;
    connection.busy_timeout(Duration::from_secs(5))?;
    snapshot(&connection, destination, Arc::new(|| false))
}
