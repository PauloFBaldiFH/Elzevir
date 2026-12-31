// SPDX-License-Identifier: GPL-3.0-or-later
//! A good backup is restored over a database that is damaged, missing or newer.
use super::{Kept, archive, recovery_key, restore, snapshot_zst};
use std::path::{Path, PathBuf};

/// A library with one record, stopped, and its backup beside it.
struct Library {
    root: tempfile::TempDir,
}

impl Library {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let library = Self { root };
        let crate::DataDir { store, _lock: lock } = crate::open_store(&library.folder()).unwrap();
        store.shutdown().unwrap();
        library.sql(
            "INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro');
             INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro');",
        );
        drop(lock);
        snapshot_zst(&library.folder(), Some(library.backup()), false, None).unwrap();
        library
    }

    fn folder(&self) -> PathBuf {
        self.root.path().join("library")
    }

    fn database(&self) -> PathBuf {
        self.folder().join("elzevir.db")
    }

    fn backup(&self) -> PathBuf {
        self.root.path().join("good.elzevir.zst")
    }

    fn sql(&self, statements: &str) {
        let connection = rusqlite::Connection::open(self.database()).unwrap();
        connection.execute_batch(statements).unwrap();
        connection
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
    }

    fn titles(&self) -> i64 {
        rusqlite::Connection::open(self.database())
            .unwrap()
            .query_row("SELECT COUNT(*) FROM instances", [], |row| row.get(0))
            .unwrap()
    }

    fn restore(&self) -> Result<Kept, String> {
        restore(&self.backup(), Path::new(""), &self.folder(), None)
    }
}

fn zero(path: &Path, from: usize, length: usize) {
    let mut bytes = std::fs::read(path).unwrap();
    bytes[from..from + length].fill(0);
    std::fs::write(path, bytes).unwrap();
}

type Damage = fn(&Library);

const DAMAGES: &[(&str, Damage)] = &[
    ("start zeroed", |library| zero(&library.database(), 0, 4096)),
    ("middle zeroed", |library| {
        let pages = std::fs::metadata(library.database()).unwrap().len() / 4096;
        let middle = usize::try_from(pages / 2).unwrap() * 4096;
        zero(&library.database(), middle, 3 * 4096);
    }),
    ("cut in half", |library| {
        let bytes = std::fs::read(library.database()).unwrap();
        std::fs::write(library.database(), &bytes[..bytes.len() / 2]).unwrap();
    }),
    ("empty", |library| {
        std::fs::write(library.database(), b"").unwrap();
    }),
    ("missing", |library| {
        std::fs::remove_file(library.database()).unwrap();
    }),
    ("newer", |library| {
        library.sql("PRAGMA user_version = 1000000; DELETE FROM instances;");
    }),
];

#[test]
fn a_good_backup_is_restored_over_any_database_and_the_replaced_files_are_kept() {
    let library = Library::new();
    let good = std::fs::read(library.database()).unwrap();
    for (name, damage) in DAMAGES {
        std::fs::write(library.database(), &good).unwrap();
        damage(&library);
        let replaced = std::fs::read(library.database()).ok();
        let kept = library
            .restore()
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(library.titles(), 1, "{name}");
        assert!(!kept.replaced_readable, "{name}");
        assert!(
            !crate::restore_journal::pending(&library.folder()),
            "{name}"
        );
        let copy = crate::restore_journal::safety_path(&library.folder(), &kept.id).unwrap();
        assert_eq!(
            std::fs::read(copy.join("original-elzevir.db")).ok(),
            replaced,
            "{name}: the replaced file is kept as it was"
        );
        assert!(!copy.join("database.sqlite").exists(), "{name}");
        // The library opens, and that copy is not put back as if it were a good one.
        let crate::DataDir { store, _lock: lock } = crate::open_store(&library.folder()).unwrap();
        store.shutdown().unwrap();
        drop(lock);
        let refused = crate::previous_copies::put_back(
            &library.folder(),
            &kept.id,
            crate::previous_copies::PutBack::Confirmed,
            |_, _| Err("the check comes before the backup".to_owned()),
        )
        .unwrap_err();
        assert!(refused.contains("nothing was changed"), "{name}: {refused}");
        assert_eq!(library.titles(), 1, "{name}");
    }
}

#[test]
fn a_readable_database_still_gets_its_independent_image() {
    let library = Library::new();
    library.sql("DELETE FROM instances;");
    let kept = library.restore().unwrap();
    assert!(kept.replaced_readable);
    let copy = crate::restore_journal::safety_path(&library.folder(), &kept.id).unwrap();
    elzevir_store::inspect_snapshot(&copy.join("database.sqlite")).unwrap();
    assert_eq!(library.titles(), 1);
}

#[cfg(unix)]
#[test]
fn a_link_in_the_place_of_the_database_is_still_refused() {
    let library = Library::new();
    let elsewhere = library.root.path().join("elsewhere.db");
    std::fs::rename(library.database(), &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, library.database()).unwrap();
    library.restore().unwrap_err();
    assert!(elsewhere.is_file());
}

#[test]
fn an_older_encrypted_backup_uses_the_key_of_the_library_folder() {
    let library = Library::new();
    let folder = library.folder();
    let key = folder.join("backup.key");
    let age = Path::new("copy.age");
    assert_eq!(recovery_key(None, age, &folder), PathBuf::new());
    archive::key(&key, true).unwrap();
    assert_eq!(recovery_key(None, age, &folder), key);
    assert_eq!(
        recovery_key(None, &library.backup(), &folder),
        PathBuf::new(),
        "the current format has no key"
    );
    let given = Path::new("elsewhere.key");
    assert_eq!(recovery_key(Some(given), age, &folder), given);
}
