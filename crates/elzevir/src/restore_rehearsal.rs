// SPDX-License-Identifier: GPL-3.0-or-later
//! The rehearsal of a restore (docs/specs/operations/tasks.md, item 24): the last backup
//! with all the data is opened in a private folder of its own, as a restore would, and then
//! deleted. The library's own data is never touched.

use std::path::{Path, PathBuf};

use elzevir_app::system_health::{IndexName, StoredHealth as _};
use elzevir_app::tasks::TaskEnd;
use elzevir_panel::BackupScope;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use tokio::sync::watch::Receiver;

use crate::backup_archive::{self, Extracted};
use crate::cancellation::Control;
use crate::logging;

/// How many of the newest backups are opened in search of one with all the data.
const LOOKED: usize = 5;

/// Whether this server has a backup to rehearse with. A list that cannot be read counts as
/// one, so that the rehearsal fails and somebody learns of it.
pub(crate) fn possible(directory: &Path) -> bool {
    crate::local_artifacts::ids(directory).map_or(true, |ids| !ids.is_empty())
}

/// Rehearses the restore of the last backup of the installation in `directory`. A server
/// that closes stops it.
pub(crate) async fn run(directory: PathBuf, closing: Receiver<bool>, instance: &str) -> TaskEnd {
    let control: Control = std::sync::Arc::new(move || *closing.borrow());
    let done = tokio::task::spawn_blocking(move || rehearse(&directory, &control)).await;
    let done = done.unwrap_or_else(|_| Err("the rehearsal stopped".to_owned()));
    logging::restore_rehearsed(instance, &done);
    done.map_or(TaskEnd::FAILED, TaskEnd::done)
}

/// Opens the last backup and counts its records.
fn rehearse(directory: &Path, control: &Control) -> Result<u64, String> {
    let extracted = last_backup(directory, control)?;
    // The program that would restore it: it brings an older database to this version.
    let store = ElzevirStore::open(
        &extracted.database(),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .map_err(|_| "the database of the backup does not open")?;
    let records = store
        .rows_of(IndexName::Records)
        .map_err(|_| "the records of the backup cannot be read");
    store
        .shutdown()
        .map_err(|_| "the database of the backup does not close")?;
    Ok(records?)
}

/// The newest backup with all the data, checked whole and extracted.
fn last_backup(directory: &Path, control: &Control) -> Result<Extracted, String> {
    for id in crate::local_artifacts::ids(directory)?
        .iter()
        .rev()
        .take(LOOKED)
    {
        let extracted = backup_archive::rehearse(
            &crate::backup_cli::artifact(directory, id)?,
            directory,
            control,
        )?;
        if extracted.manifest.scope == BackupScope::Full {
            return Ok(extracted);
        }
    }
    Err("none of the last backups has all the data".to_owned())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    /// An installation with a database and one backup of it.
    fn installation(scope: BackupScope) -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let id = backup_archive::identifier().unwrap();
        crate::backup_cli::make_directory(&dir.path().join("backups")).unwrap();
        let artifact = crate::backup_cli::artifact(dir.path(), &id).unwrap();
        let control: Control = Arc::new(|| false);
        backup_archive::create_selected(
            dir.path(),
            "",
            &artifact,
            Some(store.readers()),
            &control,
            elzevir_panel::BackupOptions {
                scope,
                ..elzevir_panel::BackupOptions::default()
            },
            |_| Ok(()),
        )
        .unwrap();
        store.shutdown().unwrap();
        crate::local_artifacts::record(dir.path(), &id).unwrap();
        (dir, artifact)
    }

    fn names(directory: &Path) -> std::collections::BTreeSet<String> {
        std::fs::read_dir(directory)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn the_last_backup_opens_and_nothing_of_it_stays() {
        let (dir, _) = installation(BackupScope::Full);
        let before = names(dir.path());
        let database = std::fs::read(dir.path().join("elzevir.db")).unwrap();
        assert!(possible(dir.path()));
        assert_eq!(
            rehearse(dir.path(), &(Arc::new(|| false) as Control)),
            Ok(0)
        );
        assert_eq!(names(dir.path()), before);
        assert_eq!(
            std::fs::read(dir.path().join("elzevir.db")).unwrap(),
            database
        );
    }

    #[test]
    fn a_damaged_backup_and_one_without_all_the_data_fail() {
        let go: Control = Arc::new(|| false);
        let (dir, artifact) = installation(BackupScope::Full);
        let mut bytes = std::fs::read(&artifact).unwrap();
        let middle = bytes.len() / 2;
        for byte in bytes.iter_mut().skip(middle).take(64) {
            *byte ^= 0xff;
        }
        std::fs::remove_file(&artifact).unwrap();
        std::fs::write(&artifact, bytes).unwrap();
        assert!(rehearse(dir.path(), &go).is_err());
        std::fs::remove_file(&artifact).unwrap();
        assert!(rehearse(dir.path(), &go).is_err(), "the file is gone");

        let (dir, _) = installation(BackupScope::Database);
        assert!(
            rehearse(dir.path(), &go)
                .unwrap_err()
                .contains("all the data")
        );
        let empty = tempfile::tempdir().unwrap();
        assert!(!possible(empty.path()));
    }

    #[test]
    fn a_server_that_closes_stops_the_rehearsal() {
        let (dir, _) = installation(BackupScope::Full);
        assert!(rehearse(dir.path(), &(Arc::new(|| true) as Control)).is_err());
    }
}
