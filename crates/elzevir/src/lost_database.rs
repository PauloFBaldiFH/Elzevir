// SPDX-License-Identifier: GPL-3.0-or-later
//! Tells a new data folder from one whose database is gone.
//!
//! `SQLite` creates a missing file, and takes an empty one for a new database. Without this
//! check, a library whose `elzevir.db` was deleted, quarantined or emptied opened as a new
//! one (docs/specs/operations/startup.md, "A folder that lost its database").

use std::path::Path;

/// The files that only a folder that already held a library has. `server.toml`,
/// `elzevir.toml`, the lock and the logs are not here: they can be written before the first
/// start.
const FILES: &[&str] = &[
    "elzevir.db-wal",
    "elzevir.db-shm",
    "backup-artifacts.json",
    "operations-history.json",
];

/// The folders that only it has.
const FOLDERS: &[&str] = &["index", "repository"];

/// Refuses to open `directory` when it held a library and its database is missing or empty.
///
/// A new or empty folder passes, and the caller creates the library in it.
pub(crate) fn refuse(directory: &Path) -> Result<(), String> {
    let database = directory.join("elzevir.db");
    let problem = match std::fs::symlink_metadata(&database) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => "is missing",
        Ok(file) if file.is_file() && file.len() == 0 => "is empty",
        // Anything else is for the database engine to open or to refuse with its reason.
        _ => return Ok(()),
    };
    if !held_a_library(directory) {
        return Ok(());
    }
    Err(format!(
        "the library's database {problem}: {}. Nothing was created in its place, so the \
         backups stay as they are. If the folder is on a disk that is not connected, connect \
         it and start again. If not, restore a backup: open `elzevir panel`, section Backup, \
         or run `elzevir backup restore`. For a new library, choose another folder",
        database.display()
    ))
}

/// Whether the database in `directory` cannot be read: damaged, missing, or of a newer
/// version. It reads the whole file, so it is only for a start that already failed.
pub(crate) fn unreadable(directory: &Path) -> bool {
    elzevir_store::inspect_snapshot(&directory.join("elzevir.db")).is_err()
}

/// Why the database in `directory` did not open, with what to do about it.
pub(crate) fn explain(directory: &Path, error: &elzevir_store::StoreError) -> String {
    use elzevir_store::StoreError;
    match error {
        StoreError::SchemaTooNew { .. } => {
            format!("{error}. Update Elzevir, or restore a backup made by this version")
        }
        StoreError::Database(..) | StoreError::Sqlite(_) if unreadable(directory) => format!(
            "the library's database could not be read ({error}): {}. Restore a backup: open \
             `elzevir panel`, section Backup, or run `elzevir backup restore`. The damaged \
             files stay kept beside the data folder",
            directory.join("elzevir.db").display()
        ),
        _ => error.to_string(),
    }
}

fn held_a_library(directory: &Path) -> bool {
    let is = |name: &str, folder: bool| {
        std::fs::symlink_metadata(directory.join(name)).is_ok_and(|found| found.is_dir() == folder)
    };
    let has_backup = || {
        std::fs::read_dir(directory.join("backups"))
            .is_ok_and(|mut entries| entries.next().is_some())
    };
    FILES.iter().any(|name| is(name, false))
        || FOLDERS.iter().any(|name| is(name, true))
        || has_backup()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(data: crate::DataDir) {
        let crate::DataDir { store, _lock } = data;
        store.shutdown().unwrap();
    }

    #[test]
    fn a_library_without_its_database_is_not_opened_as_a_new_one() {
        let inside = [
            "index/meta.json",
            "repository/one",
            "backups/one.elzevir.zst",
        ];
        for sign in FILES.iter().copied().chain(inside) {
            for empty in [false, true] {
                let root = tempfile::tempdir().unwrap();
                let database = root.path().join("elzevir.db");
                std::fs::write(root.path().join("elzevir.lock"), b"").unwrap();
                if empty {
                    std::fs::write(&database, b"").unwrap();
                }
                let sign = root.path().join(sign);
                std::fs::create_dir_all(sign.parent().unwrap()).unwrap();
                std::fs::write(&sign, b"kept").unwrap();
                let refused = crate::open_store(root.path()).err().unwrap();
                assert!(refused.contains("restore a backup"), "{refused}");
                assert!(refused.contains("elzevir.db"), "{refused}");
                assert_eq!(database.exists(), empty, "{}", sign.display());
                assert_eq!(std::fs::read(&sign).unwrap(), b"kept");
            }
        }
    }

    #[test]
    fn a_database_that_cannot_be_read_says_what_to_do() {
        let root = tempfile::tempdir().unwrap();
        close(crate::open_store(root.path()).unwrap());
        let database = root.path().join("elzevir.db");
        let connection = rusqlite::Connection::open(&database).unwrap();
        connection
            .pragma_update(None, "user_version", 1_000_000)
            .unwrap();
        drop(connection);
        let refused = crate::open_store(root.path()).err().unwrap();
        assert!(refused.contains("Update Elzevir"), "{refused}");
        std::fs::write(&database, b"damaged by the disk, and longer than a header").unwrap();
        let refused = crate::open_store(root.path()).err().unwrap();
        assert!(refused.contains("Restore a backup"), "{refused}");
        assert!(
            std::fs::read(&database)
                .unwrap()
                .starts_with(b"damaged by the disk")
        );
    }

    #[test]
    fn a_new_folder_still_becomes_a_library() {
        let root = tempfile::tempdir().unwrap();
        refuse(&root.path().join("absent")).unwrap();
        // Prepared by the operator before the first start, or left by one that failed.
        let prepared = root.path().join("prepared");
        std::fs::create_dir(&prepared).unwrap();
        std::fs::create_dir(prepared.join("backups")).unwrap();
        for name in ["server.toml", "elzevir.toml", "elzevir.lock", "elzevir.db"] {
            std::fs::write(prepared.join(name), b"").unwrap();
        }
        close(crate::open_store(&prepared).unwrap());
        // And opens again as the library it is now.
        std::fs::create_dir(prepared.join("index")).unwrap();
        close(crate::open_store(&prepared).unwrap());
    }
}
