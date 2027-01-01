// SPDX-License-Identifier: GPL-3.0-or-later
//! A copy that leaves the library opens only with its password.
use super::*;
use crate::backup_archive::{self as archive, ReadError};
use elzevir_panel::BackupFormat;

const PASSWORD: &str = "fictional phrase";

fn password(text: &str) -> Unlock {
    Unlock::Password(Zeroizing::new(text.to_owned()))
}

/// A stopped library with one record, one backup in its folder, and a place outside it.
struct Library {
    root: tempfile::TempDir,
    id: String,
}

impl Library {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("library");
        let crate::DataDir { store, _lock: lock } = crate::open_store(&folder).unwrap();
        store.shutdown().unwrap();
        rusqlite::Connection::open(folder.join("elzevir.db"))
            .unwrap()
            .execute_batch(
                "INSERT INTO works (id, title) VALUES (1, 'Dom Casmurro');
                 INSERT INTO instances (id, work_id, title) VALUES (1, 1, 'Dom Casmurro');
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .unwrap();
        drop(lock);
        let id = archive::identifier().unwrap();
        let backups = folder.join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        let output = backups.join(BackupFormat::Zstandard.filename(&id));
        crate::backup_cli::snapshot_zst(&folder, Some(output), false, None).unwrap();
        Self { root, id }
    }

    fn folder(&self) -> PathBuf {
        self.root.path().join("library")
    }

    fn outside(&self, suffix: &str) -> PathBuf {
        let name = BackupFormat::Zstandard.filename(&self.id);
        self.root.path().join(format!("{name}{suffix}"))
    }

    fn export(&self, output: &Path, password: Option<&str>) -> Result<(), String> {
        let password = password.map(|text| Zeroizing::new(text.to_owned()));
        crate::backup_cli::export_managed(&self.folder(), &self.id, output, password.as_ref())
    }

    fn titles(&self) -> i64 {
        rusqlite::Connection::open(self.folder().join("elzevir.db"))
            .unwrap()
            .query_row("SELECT COUNT(*) FROM instances", [], |row| row.get(0))
            .unwrap()
    }
}

#[test]
fn a_copy_with_a_password_opens_only_with_it_and_restores_the_library() {
    let library = Library::new();
    let copy = library.outside(SUFFIX);
    library.export(&copy, Some(PASSWORD)).unwrap();
    assert!(is_protected(&copy));
    let bytes = std::fs::read(&copy).unwrap();
    assert!(
        !bytes
            .windows(4)
            .any(|four| four == [0x28, 0xb5, 0x2f, 0xfd])
    );

    for (unlock, wrong) in [
        (Unlock::Key(PathBuf::new()), false),
        (Unlock::Key(copy.clone()), false),
        (password("another phrase"), true),
        (password(""), true),
    ] {
        let refused = archive::extract(&copy, &unlock).err().unwrap();
        assert!(
            matches!(
                (&refused, wrong),
                (ReadError::Protected, false) | (ReadError::WrongPassword, true)
            ),
            "{refused}"
        );
    }

    rusqlite::Connection::open(library.folder().join("elzevir.db"))
        .unwrap()
        .execute_batch("DELETE FROM instances;")
        .unwrap();
    assert_eq!(library.titles(), 0);
    crate::backup_cli::restore(&copy, password(PASSWORD), &library.folder(), None).unwrap();
    assert_eq!(library.titles(), 1);
}

#[test]
fn a_copy_without_a_password_and_the_backup_of_the_library_stay_plain() {
    let library = Library::new();
    let plain = library.outside("");
    library.export(&plain, None).unwrap();
    library
        .export(&library.outside(SUFFIX), Some(PASSWORD))
        .unwrap();
    let own = crate::backup_cli::artifact(&library.folder(), &library.id).unwrap();
    for path in [&plain, &own] {
        assert!(!is_protected(path));
        archive::verify(path, Path::new("")).unwrap();
    }
    assert_eq!(std::fs::read(plain).unwrap(), std::fs::read(own).unwrap());
}

#[test]
fn a_refused_export_leaves_no_file() {
    let library = Library::new();
    for (suffix, text) in [
        (SUFFIX, Some("short")),
        ("", Some(PASSWORD)),
        (SUFFIX, None),
    ] {
        let output = library.outside(suffix);
        library.export(&output, text).unwrap_err();
        assert!(!output.exists());
    }
    let names: Vec<_> = std::fs::read_dir(library.root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["library"]);
}

#[test]
fn a_damaged_copy_or_one_that_asks_too_much_work_is_refused() {
    let library = Library::new();
    let copy = library.outside(SUFFIX);
    library.export(&copy, Some(PASSWORD)).unwrap();
    let good = std::fs::read(&copy).unwrap();

    let mut damaged = good.clone();
    let middle = damaged.len() / 2;
    damaged[middle] ^= 1;
    std::fs::write(&copy, damaged).unwrap();
    archive::extract(&copy, password(PASSWORD)).err().unwrap();

    std::fs::write(&copy, &good[..good.len() - 8]).unwrap();
    archive::extract(&copy, password(PASSWORD)).err().unwrap();

    // The header says how much work each try takes: "-> scrypt SALT 17".
    let line = good
        .iter()
        .skip(HEADER.len())
        .position(|byte| *byte == b'\n');
    let end = HEADER.len() + line.unwrap();
    assert_eq!(&good[end - 3..end], b" 17");
    let mut heavy = good;
    heavy[end - 2..end].copy_from_slice(b"40");
    std::fs::write(&copy, heavy).unwrap();
    let begun = std::time::Instant::now();
    archive::extract(&copy, password(PASSWORD)).err().unwrap();
    assert!(begun.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn the_password_enters_no_debug_output() {
    assert_eq!(format!("{:?}", password(PASSWORD)), "Password");
}
