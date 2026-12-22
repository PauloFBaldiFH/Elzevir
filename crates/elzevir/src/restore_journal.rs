// SPDX-License-Identifier: GPL-3.0-or-later
//! Crash recovery retains a fixed set of original paths under the original lock.

use crate::restore_access::Keeper;
use serde::{Deserialize, Serialize};
use std::{
    io::Read,
    path::{Path, PathBuf},
};
const NAME: &str = "elzevir-restore.json";
const DATABASE_FILES: &[&str] = &["elzevir.db", "elzevir.db-wal", "elzevir.db-shm", "index"];
const FILES: &[&str] = &[
    "elzevir.db",
    "elzevir.db-wal",
    "elzevir.db-shm",
    "index",
    "elzevir.toml",
    "operations.toml",
    "cloud.json",
    "cloud-plans.json",
    "cloud-artifacts.json",
    "author-table.txt",
    "secrets",
    "server-config",
    "webdav-credentials",
];
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Journal {
    schema: u8,
    id: String,
    config: PathBuf,
    entries: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    name: String,
    existed: bool,
}

pub(crate) fn pending(directory: &Path) -> bool {
    std::fs::symlink_metadata(directory.join(NAME)).is_ok()
}

fn absolute(path: &Path) -> Result<PathBuf, String> {
    crate::installation::absolute(path)
}

fn scope(directory: &Path) -> Result<String, String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution unavailable")?;
    Ok(scope_of(&directory))
}
fn scope_of(canonical: &Path) -> String {
    use sha2::{Digest as _, Sha256};
    format!(
        "{:x}",
        Sha256::digest(canonical.as_os_str().as_encoded_bytes())
    )
    .chars()
    .take(16)
    .collect()
}
pub(crate) fn trusted_parent(directory: &Path) -> Result<PathBuf, String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution unavailable")?;
    let parent = directory
        .parent()
        .ok_or("institution directory needs an administrator-controlled parent")?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let owner = std::fs::metadata(&directory).map_err(|_| "institution unavailable")?;
        let metadata =
            std::fs::symlink_metadata(parent).map_err(|_| "institution parent unavailable")?;
        if rustix::process::geteuid().is_root()
            && (metadata.uid() != 0
                || metadata.mode() & 0o022 != 0
                    && !(metadata.mode() & 0o1000 != 0 && owner.uid() == 0))
        {
            return Err(
                "privileged restore requires an administrator-controlled institution parent"
                    .to_owned(),
            );
        }
    }
    Ok(parent.to_owned())
}
pub(crate) fn safety_path(directory: &Path, id: &str) -> Result<PathBuf, String> {
    if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("invalid restore identity".to_owned());
    }
    Ok(trusted_parent(directory)?.join(format!(".elzevir-restore-{}-{id}", scope(directory)?)))
}
/// The folder name every previous copy of this institution starts with; the copy's
/// 32-digit identity follows it.
pub(crate) fn copy_prefix(directory: &Path) -> Result<String, String> {
    Ok(format!(".elzevir-restore-{}-", scope(directory)?))
}
/// The name every staging folder of a restore of this institution starts with, so the
/// staging folder of a killed restore is known as this institution's.
pub(crate) fn stage_prefix(directory: &Path) -> Result<String, String> {
    Ok(format!(".elzevir-stage-{}-", scope(directory)?))
}
/// The same name for an institution that does not exist yet, `name` inside `parent`. Once
/// it does, a folder that an interruption left behind is known as its own.
pub(crate) fn new_stage_prefix(parent: &Path, name: &std::ffi::OsStr) -> Result<String, String> {
    let parent = parent
        .canonicalize()
        .map_err(|_| "institution parent unavailable")?;
    Ok(format!(".elzevir-stage-{}-", scope_of(&parent.join(name))))
}

/// Deletes the previous copy `id` that a completed restore kept: its folder and the
/// original server configuration saved beside that configuration. Refuses while any
/// restore is pending, since its recovery reads these files, and refuses a folder
/// without a restore's private journal, as an update's cold backup has.
pub(crate) fn discard(directory: &Path, id: &str) -> Result<(), String> {
    if pending(directory) {
        return Err(
            "a restore is still pending; run `elzevir backup recover-restore` first".to_owned(),
        );
    }
    let safety = safety_path(directory, id)?;
    let metadata =
        std::fs::symlink_metadata(&safety).map_err(|_| "no previous copy with that identity")?;
    if !metadata.is_dir() || metadata.is_symlink() {
        return Err("invalid previous copy".to_owned());
    }
    let journal = previous(directory, id)?;
    remove(&journal.saved(directory, "server-config")?)?;
    std::fs::remove_dir_all(&safety).map_err(|_| "cannot remove the previous copy".to_owned())
}

/// The private journal that the previous copy `id` keeps.
pub(crate) fn previous(directory: &Path, id: &str) -> Result<Journal, String> {
    let safety = safety_path(directory, id)?;
    let bytes = crate::installation::read_private(&safety.join("journal.json"), 16_384)
        .map_err(|_| "this folder is not a restore's previous copy")?;
    let journal: Journal =
        serde_json::from_slice(&bytes).map_err(|_| "invalid previous copy journal")?;
    if journal.id != id {
        return Err("previous copy journal does not match its folder".to_owned());
    }
    Ok(journal)
}

pub(crate) fn create_safety(directory: &Path, keeper: Keeper) -> Result<PathBuf, String> {
    let path = safety_path(directory, &crate::backup_archive::identifier()?)?;
    #[cfg(unix)]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(not(unix))]
    let builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder
        .create(&path)
        .map_err(|_| "restore safety directory must be new")?;
    crate::file_owner::private_to(&path, keeper)?;
    Ok(path)
}

// The last entry was added for keyless full restores. Keep v1 journals recoverable.
fn journal_files(schema: u8) -> Result<&'static [&'static str], String> {
    match schema {
        1 => FILES
            .split_last()
            .map(|(_, original)| original)
            .ok_or_else(|| "invalid restore targets".to_owned()),
        2 => Ok(DATABASE_FILES),
        3 => Ok(FILES),
        _ => Err("unsupported restore journal".into()),
    }
}

impl Journal {
    /// The identity of the previous copy this restore keeps.
    pub(crate) fn id(&self) -> &str {
        &self.id
    }
    #[cfg(test)]
    fn begin(directory: &Path, safety: &Path, config: &Path) -> Result<Self, String> {
        Self::begin_scoped(directory, safety, config, true, false)
    }
    pub(crate) fn begin_scoped(
        directory: &Path,
        safety: &Path,
        config: &Path,
        full: bool,
        reset_webdav: bool,
    ) -> Result<Self, String> {
        let config = absolute(config)?;
        let prefix = format!(".elzevir-restore-{}-", scope(directory)?);
        let id = safety
            .file_name()
            .and_then(|name| name.to_str())
            .and_then(|name| name.strip_prefix(&prefix))
            .ok_or("invalid restore safety path")?
            .to_owned();
        let mut journal = Self {
            schema: if !full {
                2
            } else if reset_webdav {
                3
            } else {
                1
            },
            id,
            config,
            entries: Vec::new(),
        };
        if safety != safety_path(directory, &journal.id)? {
            return Err("restore safety directory does not match its institution".to_owned());
        }
        for name in journal_files(journal.schema)? {
            let target = journal.target(directory, name)?;
            if std::fs::symlink_metadata(journal.saved(directory, name)?).is_ok() {
                return Err("restore original destination must be new".to_owned());
            }
            let existed = match std::fs::symlink_metadata(target) {
                Ok(metadata)
                    if !metadata.is_symlink() && (metadata.is_file() || metadata.is_dir()) =>
                {
                    true
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
                _ => return Err("restore target must be regular and without symlinks".to_owned()),
            };
            journal.entries.push(Entry {
                name: (*name).to_owned(),
                existed,
            });
        }
        let bytes = serde_json::to_vec(&journal).map_err(|_| "cannot encode restore journal")?;
        crate::backup_archive::write_new(&safety.join("journal.json"), &bytes)?;
        crate::backup_archive::write_new(&directory.join(NAME), &bytes)?;
        sync(directory)?;
        Ok(journal)
    }
    fn target(&self, directory: &Path, name: &str) -> Result<PathBuf, String> {
        if !FILES.contains(&name) {
            return Err("invalid restore target".to_owned());
        }
        Ok(if name == "server-config" {
            self.config.clone()
        } else {
            directory.join(name)
        })
    }
    fn saved(&self, directory: &Path, name: &str) -> Result<PathBuf, String> {
        if name == "server-config" {
            return Ok(self.config.with_file_name(format!(
                ".elzevir-restore-{}-{}.server-config",
                scope(directory)?,
                self.id
            )));
        }
        Ok(safety_path(directory, &self.id)?.join(format!("original-{name}")))
    }
    pub(crate) fn preserve(&self, directory: &Path, target: &Path) -> Result<(), String> {
        let canonical_directory = directory
            .canonicalize()
            .map_err(|_| "restore directory unavailable")?;
        let directory = canonical_directory.as_path();
        let target = absolute(target)?;
        let entry = self
            .entries
            .iter()
            .find(|entry| {
                self.target(directory, &entry.name)
                    .is_ok_and(|path| path == target)
            })
            .ok_or("undeclared restore target")?;
        if entry.existed {
            std::fs::rename(&target, self.saved(directory, &entry.name)?)
                .map_err(|_| "cannot retain restore original")?;
            sync(directory)?;
            sync(&safety_path(directory, &self.id)?)?;
            if entry.name == "server-config" {
                sync(
                    self.config
                        .parent()
                        .ok_or("configuration parent required")?,
                )?;
            }
        }
        Ok(())
    }
    pub(crate) fn rollback(&self, directory: &Path) -> Result<(), String> {
        // Remove a replacement database/index before restoring their original sidecars.
        for entry in &self.entries {
            let target = self.target(directory, &entry.name)?;
            let saved = self.saved(directory, &entry.name)?;
            if std::fs::symlink_metadata(&saved).is_ok() {
                remove(&target)?;
                std::fs::rename(saved, target).map_err(
                    |_| "restore recovery failed; original retained in safety directory",
                )?;
            } else if !entry.existed {
                remove(&target)?;
            }
        }
        Self::commit(directory)
    }
    pub(crate) fn recover_committed(&self, directory: &Path) -> Result<(), String> {
        if !pending(directory) {
            let proof = safety_path(directory, &self.id)?.join("journal.json");
            let bytes = crate::installation::read_private(&proof, 16_384)?;
            let expected = serde_json::to_vec(self).map_err(|_| "cannot encode restore journal")?;
            if bytes != expected {
                return Err("private restore proof changed".to_owned());
            }
            crate::backup_archive::write_new(&directory.join(NAME), &bytes)?;
            sync(directory)?;
        }
        recover(directory, Some(&self.config))
    }
    /// The names of the files this copy still holds and would put back.
    pub(crate) fn held(&self, directory: &Path) -> Result<Vec<String>, String> {
        let mut held = Vec::new();
        for entry in &self.entries {
            if std::fs::symlink_metadata(self.saved(directory, &entry.name)?).is_ok() {
                held.push(entry.name.clone());
            }
        }
        Ok(held)
    }
    /// The server configuration the restore replaced.
    pub(crate) fn config(&self) -> &Path {
        &self.config
    }
    /// Puts this copy back in place: the same marker and steps as recovering an
    /// interrupted restore, so an interruption here is finished by `recover-restore`.
    /// The caller holds the institution lock, so no server starts in between.
    pub(crate) fn put_back(
        &self,
        directory: &Path,
        lock: &crate::InstitutionLock,
    ) -> Result<(), String> {
        if pending(directory) {
            return Err(
                "a restore is still pending; run `elzevir backup recover-restore` first".to_owned(),
            );
        }
        let proof = safety_path(directory, &self.id)?.join("journal.json");
        let bytes = crate::installation::read_private(&proof, 16_384)?;
        crate::backup_archive::write_new(&directory.join(NAME), &bytes)?;
        sync(directory)?;
        recover_held(directory, Some(&self.config), lock)
    }
    pub(crate) fn commit(directory: &Path) -> Result<(), String> {
        std::fs::remove_file(directory.join(NAME))
            .map_err(|_| "cannot finalize restore journal")?;
        sync(directory)
    }
}

fn remove(path: &Path) -> Result<(), String> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => {
            std::fs::remove_dir_all(path)
        }
        Ok(_) => std::fs::remove_file(path),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
    .map_err(|_| "cannot clear restore replacement".to_owned())
}

/// The answer to a recovery when no restore was interrupted.
pub(crate) const NOTHING_TO_RECOVER: &str =
    "no interrupted restore to recover: the institution is as the last restore left it";

pub(crate) fn recover(directory: &Path, config: Option<&Path>) -> Result<(), String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "restore directory unavailable")?;
    let lock = crate::backup_cli::lock_existing(&directory)?;
    recover_held(&directory, config, &lock)
}

/// [`recover`] for a caller that already holds the institution lock.
fn recover_held(
    directory: &Path,
    config: Option<&Path>,
    _lock: &crate::InstitutionLock,
) -> Result<(), String> {
    let directory = directory.to_path_buf();
    if !pending(&directory) {
        return Err(NOTHING_TO_RECOVER.to_owned());
    }
    let path = directory.join(NAME);
    if crate::backup_archive::regular(&path)? > 16_384 {
        return Err("invalid restore journal".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(16_385).read_to_end(&mut bytes))
        .map_err(|_| "restore journal unavailable")?;
    let journal: Journal = serde_json::from_slice(&bytes).map_err(|_| "invalid restore journal")?;
    let expected = journal_files(journal.schema)?;
    if journal.id.len() != 32
        || !journal.id.bytes().all(|byte| byte.is_ascii_hexdigit())
        || journal.entries.len() != expected.len()
        || journal
            .entries
            .iter()
            .zip(expected)
            .any(|(entry, name)| entry.name != *name)
        || journal.config
            != absolute(&config.map_or_else(|| directory.join("server.toml"), Path::to_owned))?
    {
        return Err("incompatible restore journal or configuration path".to_owned());
    }
    let safety = safety_path(&directory, &journal.id)?;
    let metadata =
        std::fs::symlink_metadata(&safety).map_err(|_| "restore safety directory unavailable")?;
    if !metadata.is_dir() || metadata.is_symlink() {
        return Err("invalid restore safety directory".to_owned());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        if metadata.uid() != rustix::process::geteuid().as_raw() || metadata.mode() & 0o077 != 0 {
            return Err(
                "restore safety directory must be private to the recovering operator".to_owned(),
            );
        }
    }
    let proof = safety.join("journal.json");
    if crate::backup_archive::regular(&proof)?
        != u64::try_from(bytes.len()).map_err(|_| "invalid restore proof")?
        || std::fs::read(proof).map_err(|_| "private restore proof unavailable")? != bytes
    {
        return Err("restore marker does not match its private journal".to_owned());
    }
    journal.rollback(&directory)
}

#[cfg(unix)]
fn sync(directory: &Path) -> Result<(), String> {
    std::fs::File::open(directory)
        .and_then(|file| file.sync_all())
        .map_err(|_| "cannot sync restore directory".to_owned())
}
#[cfg(not(unix))]
fn sync(_directory: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safety_storage_is_outside_service_writable_data_and_forged_markers_are_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        data.store.shutdown().unwrap();
        let crate::DataDir {
            _lock: lock_file, ..
        } = data;
        drop(lock_file);
        let safety = create_safety(directory.path(), Keeper::Operator).unwrap();
        assert_eq!(
            safety.parent(),
            directory.path().canonicalize().unwrap().parent()
        );
        assert!(!safety.starts_with(directory.path()));
        Journal::begin(
            directory.path(),
            &safety,
            &directory.path().join("server.toml"),
        )
        .unwrap();
        let marker = directory.path().join(NAME);
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
        value["entries"][0]["existed"] = false.into();
        std::fs::write(&marker, serde_json::to_vec(&value).unwrap()).unwrap();
        assert!(recover(directory.path(), None).is_err());
        assert!(directory.path().join("elzevir.db").exists());
        std::fs::remove_dir_all(safety).unwrap();
    }
    #[test]
    fn recovery_without_an_interrupted_restore_says_so() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        data.store.shutdown().unwrap();
        let crate::DataDir {
            _lock: lock_file, ..
        } = data;
        drop(lock_file);
        assert_eq!(
            recover(directory.path(), None).unwrap_err(),
            NOTHING_TO_RECOVER
        );
        assert!(directory.path().join("elzevir.db").exists());
    }
    #[test]
    fn crash_between_file_moves_is_recoverable_without_an_available_live_database() {
        let directory = tempfile::tempdir().unwrap();
        let data = crate::open_store(directory.path()).unwrap();
        data.store.shutdown().unwrap();
        let crate::DataDir {
            _lock: lock_file, ..
        } = data;
        drop(lock_file);
        let original = std::fs::read(directory.path().join("elzevir.db")).unwrap();
        let safety = create_safety(directory.path(), Keeper::Operator).unwrap();
        let journal = Journal::begin(
            directory.path(),
            &safety,
            &directory.path().join("server.toml"),
        )
        .unwrap();
        let outside = tempfile::tempdir().unwrap();
        let unrelated = outside.path().join("elzevir.db");
        std::fs::write(&unrelated, b"unrelated database").unwrap();
        assert!(journal.preserve(directory.path(), &unrelated).is_err());
        assert_eq!(std::fs::read(&unrelated).unwrap(), b"unrelated database");
        let alias = directory.path().join("alias");
        std::fs::create_dir(&alias).unwrap();
        journal
            .preserve(&alias.join(".."), &directory.path().join("elzevir.db"))
            .unwrap();
        assert!(crate::open_store(directory.path()).is_err());
        assert!(!directory.path().join("elzevir.db").exists());
        recover(directory.path(), None).unwrap();
        assert_eq!(
            std::fs::read(directory.path().join("elzevir.db")).unwrap(),
            original
        );
        assert!(!pending(directory.path()));
    }
    #[test]
    fn failed_service_start_can_recover_original_files_after_restore_commit() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("library");
        std::fs::create_dir(&directory).unwrap();
        let crate::DataDir {
            store,
            _lock: lock_file,
            ..
        } = crate::open_store(&directory).unwrap();
        store.shutdown().unwrap();
        drop(lock_file);
        let database = directory.join("elzevir.db");
        let original = std::fs::read(&database).unwrap();
        let config = root.path().join("server.toml");
        std::fs::write(&config, b"original configuration").unwrap();
        let safety = create_safety(&directory, Keeper::Operator).unwrap();
        let journal = Journal::begin(&directory, &safety, &config).unwrap();
        journal.preserve(&directory, &database).unwrap();
        journal.preserve(&directory, &config).unwrap();
        std::fs::write(&database, b"replacement database").unwrap();
        std::fs::write(&config, b"replacement configuration").unwrap();
        Journal::commit(&directory).unwrap();
        journal.recover_committed(&directory).unwrap();
        assert_eq!(std::fs::read(database).unwrap(), original);
        assert_eq!(std::fs::read(config).unwrap(), b"original configuration");
        assert!(!pending(&directory));
    }
}
