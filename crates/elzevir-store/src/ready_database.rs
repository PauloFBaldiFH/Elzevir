// SPDX-License-Identifier: GPL-3.0-or-later
//! A ready database for tests: a new database starts as a copy of one already migrated,
//! instead of running every migration again (docs/development/ready-database.md).
//!
//! Compiled only for tests and with the `ready-database` feature, and used only when
//! [`FOLDER_VARIABLE`] is set, so no release build has it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use rusqlite::Connection;

use crate::StoreError;
use crate::schema::{latest_version, open_and_migrate};

/// The environment variable with the folder of the ready database. The folder must be new
/// for each build: the database in it is not checked against the migrations of this one.
const FOLDER_VARIABLE: &str = "ELZEVIR_READY_DATABASE_DIR";

/// Puts a copy of the ready database at `path` when a new database would be created there
/// and the folder is named; otherwise does nothing.
pub(crate) fn place(path: &Path) -> Result<(), StoreError> {
    match std::env::var_os(FOLDER_VARIABLE) {
        Some(folder) => place_from(Path::new(&folder), path),
        None => Ok(()),
    }
}

/// [`place`], with the ready database kept in `folder`.
fn place_from(folder: &Path, path: &Path) -> Result<(), StoreError> {
    // What SQLite refuses (a missing folder) or does not keep in a file (`:memory:`) is
    // left to it.
    let in_a_folder = path.parent().is_some_and(Path::is_dir);
    if !in_a_folder || path.try_exists().map_err(|error| failed(&error))? {
        return Ok(());
    }
    let ready = ready(folder)?;
    let copy = beside(path);
    std::fs::copy(ready, &copy).map_err(|error| failed(&error))?;
    // A link appears complete or not at all, and never replaces a database that another
    // process created in the meantime.
    let linked = std::fs::hard_link(&copy, path);
    std::fs::remove_file(&copy).map_err(|error| failed(&error))?;
    match linked {
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(failed(&error)),
        Ok(()) => own_identity(path),
    }
}

/// The ready database in `folder`, created by the first test that needs it. Tests that
/// start together may each create it; the copies are the same and the last one stays.
fn ready(folder: &Path) -> Result<PathBuf, StoreError> {
    let ready = folder.join(format!("elzevir-{}.db", latest_version()));
    if !ready.try_exists().map_err(|error| failed(&error))? {
        std::fs::create_dir_all(folder).map_err(|error| failed(&error))?;
        let new = beside(&ready);
        // Closing the only connection checkpoints the log and removes it, so the file is
        // the whole database.
        open_and_migrate(&new)?
            .close()
            .map_err(|(_, error)| error)?;
        std::fs::rename(&new, &ready).map_err(|error| failed(&error))?;
    }
    Ok(ready)
}

/// Gives the copy what a migration draws at random for each library.
fn own_identity(path: &Path) -> Result<(), StoreError> {
    Connection::open(path)?.execute("UPDATE capture_institution SET scope = randomblob(16)", [])?;
    Ok(())
}

/// A name in the folder of `path` that no other test uses.
fn beside(path: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    let next = NEXT.fetch_add(1, Ordering::Relaxed);
    name.push(format!(".{}-{next}", std::process::id()));
    path.with_file_name(name)
}

fn failed(error: &std::io::Error) -> StoreError {
    StoreError::Backup(format!("ready database: {error}"))
}

#[cfg(test)]
#[path = "ready_database_tests.rs"]
mod tests;
