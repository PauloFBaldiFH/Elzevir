// SPDX-License-Identifier: GPL-3.0-or-later
//! What a backup cut short leaves in the library's data folder, removed when the server
//! starts (docs/specs/operations/backup.md, "A backup cut short").
//!
//! A backup works on a whole copy of the database in a private folder. A power cut, or a
//! process killed, leaves it there. Nothing else shows it, and nobody would remove it.

use std::path::{Path, PathBuf};

/// How the folders and files a backup works on start their names.
pub(crate) const PREFIX: &str = ".elzevir-backup-";

/// What was removed.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Removed {
    /// How many folders and files.
    pub(crate) items: u64,
    /// The bytes of the files at their top level.
    pub(crate) bytes: u64,
    /// How many could not be removed.
    pub(crate) kept: u64,
}

/// Whether an entry of a folder, by its path and name, is what a backup left there.
type Ours = fn(&Path, &str) -> bool;

/// Removes what backups cut short left in the library's `directory`. The caller holds the
/// library's lock and starts no backup before this answers, so none of it is in use.
pub(crate) fn remove(directory: &Path) -> Removed {
    let mut removed = Removed::default();
    let places: [(PathBuf, Ours); 3] = [
        (directory.to_path_buf(), scratch),
        (directory.join("backups"), unfinished),
        (directory.join("cloud-downloads"), download),
    ];
    for (place, ours) in places {
        // A link in the place of a folder leads to files that are not the library's.
        if !std::fs::symlink_metadata(&place).is_ok_and(|found| found.is_dir()) {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&place) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if entry
                .file_name()
                .to_str()
                .is_some_and(|name| ours(&path, name))
            {
                take(&path, &mut removed);
            }
        }
    }
    removed
}

fn take(path: &Path, removed: &mut Removed) {
    let folder = is_folder(path);
    let bytes = if folder {
        names(path)
            .iter()
            .map(|name| size(&path.join(name)))
            .fold(0, u64::saturating_add)
    } else {
        size(path)
    };
    let done = if folder {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    if done.is_ok() {
        removed.items += 1;
        removed.bytes = removed.bytes.saturating_add(bytes);
    } else {
        removed.kept += 1;
    }
}

/// The folder where a backup, or the check that follows it, keeps the copy of the database.
fn scratch(path: &Path, name: &str) -> bool {
    if !is_folder(path) {
        return false;
    }
    if name.starts_with(PREFIX) {
        return true;
    }
    // Before the prefix the name was any temporary one, so what is inside has to say it.
    let inside = names(path);
    temporary(name)
        && inside.iter().any(|name| name == "database.sqlite")
        && inside.iter().all(|name| staged(name))
}

/// The compressed file a backup was writing.
fn unfinished(path: &Path, name: &str) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_file())
        && [".zst", ".age"].iter().any(|ending| {
            name.strip_suffix(ending)
                .is_some_and(|stem| stem.starts_with(PREFIX) || temporary(stem))
        })
}

/// The folder where a backup was arriving from the cloud.
fn download(path: &Path, name: &str) -> bool {
    temporary(name)
        && is_folder(path)
        && names(path).iter().all(|name| name.starts_with("elzevir-"))
}

/// A name `tempfile` gives: `.tmp` and six letters or digits.
fn temporary(name: &str) -> bool {
    name.strip_prefix(".tmp")
        .is_some_and(|rest| rest.len() == 6 && rest.bytes().all(|b| b.is_ascii_alphanumeric()))
}

/// Whether a backup gives this name to something in its folder.
fn staged(name: &str) -> bool {
    matches!(
        name,
        "database.sqlite"
            | "database.sqlite-journal"
            | "database.sqlite-shm"
            | "database.sqlite-wal"
            | "secrets"
    ) || crate::backup_archive::allowed(name)
        || name.starts_with("secrets-")
        || name.starts_with("object-")
        || temporary(name)
}

fn is_folder(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|found| found.is_dir())
}

/// The names in the folder at `path`; one that cannot be read counts as somebody else's.
fn names(path: &Path) -> Vec<String> {
    std::fs::read_dir(path).map_or_else(
        |_| vec![String::new()],
        |entries| {
            entries
                .map(|entry| {
                    entry
                        .ok()
                        .and_then(|entry| entry.file_name().into_string().ok())
                        .unwrap_or_default()
                })
                .collect()
        },
    )
}

fn size(path: &Path) -> u64 {
    std::fs::symlink_metadata(path).map_or(0, |found| if found.is_file() { found.len() } else { 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(at: &Path, files: &[&str]) {
        std::fs::create_dir_all(at).unwrap();
        for file in files {
            std::fs::write(at.join(file), "1234").unwrap();
        }
    }

    #[test]
    fn what_backups_cut_short_left_goes() {
        let library = tempfile::tempdir().unwrap();
        let data = library.path();
        folder(&data.join(".elzevir-backup-aB3dE9"), &["database.sqlite"]);
        folder(
            &data.join(".tmpaB3dE9"),
            &["database.sqlite", "server.toml", "secrets-rclone.conf"],
        );
        folder(
            &data.join("backups"),
            &[".tmpaB3dE9.zst", ".elzevir-backup-aB3dE9.age"],
        );
        folder(
            &data.join("cloud-downloads/.tmpaB3dE9"),
            &["elzevir-0.elzevir.zst.partial"],
        );
        let removed = remove(data);
        assert_eq!((removed.items, removed.bytes, removed.kept), (5, 28, 0));
        for place in [data.to_path_buf(), data.join("cloud-downloads")] {
            assert!(names(&place).iter().all(|name| !name.starts_with('.')));
        }
        assert!(names(&data.join("backups")).is_empty());
        assert_eq!(remove(data), Removed::default());
    }

    #[test]
    fn what_is_not_of_a_backup_stays() {
        let library = tempfile::tempdir().unwrap();
        let data = library.path();
        // The same kind of name, with something a backup never writes.
        folder(&data.join(".tmpaB3dE9"), &["database.sqlite", "photos.zip"]);
        folder(&data.join(".tmpother1"), &["notes.txt"]);
        folder(&data.join("my-copy"), &["database.sqlite"]);
        folder(
            &data.join("backups"),
            &["elzevir-0.elzevir.zst", ".tmpaB3dE9.txt", "mine.zst"],
        );
        std::fs::write(data.join(".elzevir-backup-file"), "1").unwrap();
        assert_eq!(remove(data), Removed::default());
        assert!(data.join(".tmpaB3dE9/photos.zip").exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let library = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        folder(elsewhere.path(), &["database.sqlite", ".tmpaB3dE9.zst"]);
        let link = library.path().join(".elzevir-backup-aB3dE9");
        std::os::unix::fs::symlink(elsewhere.path(), link).unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), library.path().join("backups")).unwrap();
        assert_eq!(remove(library.path()), Removed::default());
        assert_eq!(names(elsewhere.path()).len(), 2);
    }
}
