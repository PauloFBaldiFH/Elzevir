// SPDX-License-Identifier: GPL-3.0-or-later
//! The folders an interrupted restore leaves beside the institution, and their removal
//! on the operator's confirmation (docs/specs/operations/backup.md, "The previous copy",
//! item 7).
//!
//! A restore stages the archive's files in a private folder and makes the folder of its
//! previous copy before it writes its journal. A restore killed between those steps,
//! or before its staging folder is deleted, leaves them behind. They may hold a copy of
//! the database, so they are private to the operator, and only the operator's tools see
//! and remove them. Nothing here touches the institution's own directory, a previous
//! copy that has its journal, or a restore still pending.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::previous_copy::RestoreLeftoversRemoval;
use std::path::{Path, PathBuf};

/// The names a restore puts in its staging folder: the institution's files and the
/// server configuration. A `.tmp` folder holding only these is a staging folder that a
/// version before the institution prefix left.
const STAGED: &[&str] = &[
    "elzevir.db",
    "elzevir.toml",
    "operations.toml",
    "author-table.txt",
    "cloud.json",
    "cloud-plans.json",
    "cloud-artifacts.json",
    "secrets",
    "webdav-credentials",
    "index",
    "server.toml",
];

/// What a leftover folder is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A staging folder named with this institution's prefix.
    Staging,
    /// The folder of a previous copy that never got its journal: the restore stopped
    /// before it moved anything, so the institution's files are all still in place.
    UnfinishedCopy,
    /// A `.tmp` folder holding only names a restore stages, from a version before the
    /// prefix. Nothing ties it to this institution, so it goes only when named.
    UnscopedStaging,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Staging => "staging",
            Self::UnfinishedCopy => "unfinished_previous_copy",
            Self::UnscopedStaging => "unscoped_staging",
        }
    }
}

/// One leftover folder.
#[derive(Debug, Clone)]
pub(crate) struct Leftover {
    /// The folder's own name.
    pub name: String,
    /// Where it is.
    pub path: PathBuf,
    /// What it is.
    pub kind: Kind,
    /// The bytes of its regular files.
    pub bytes: u64,
    /// Its `original-*` entries: files a restore moved aside, kept unless confirmed.
    pub originals: Vec<String>,
}

impl Leftover {
    /// The folder as the CLI lists it.
    pub(crate) fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "name": self.name,
            "path": self.path,
            "kind": self.kind.label(),
            "bytes": self.bytes,
            "originals": self.originals,
        })
    }
}

/// The leftover folders of the institution in `directory`: beside it, and beside its
/// server configuration `config`, where a full restore stages the configuration.
pub(crate) fn find(directory: &Path, config: &Path) -> Result<Vec<Leftover>, String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution directory unavailable")?;
    let parent = crate::restore_journal::trusted_parent(&directory)?;
    let stage = crate::restore_journal::stage_prefix(&directory)?;
    let copy = crate::restore_journal::copy_prefix(&directory)?;
    let mut places = vec![parent.clone()];
    if let Some(beside) = crate::installation::absolute(config)?
        .parent()
        .and_then(|folder| folder.canonicalize().ok())
        && beside != parent
    {
        places.push(beside);
    }
    let mut found = Vec::new();
    for place in places {
        for entry in std::fs::read_dir(&place).map_err(|_| "leftover folder unavailable")? {
            let entry = entry.map_err(|_| "leftover folder unavailable")?;
            let path = entry.path();
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !metadata.is_dir() || metadata.is_symlink() || path == directory {
                continue;
            }
            let kind = if name.starts_with(&stage) {
                Kind::Staging
            } else if place == parent && unfinished_copy(&path, &name, &copy) {
                Kind::UnfinishedCopy
            } else if name.starts_with(".tmp") && unscoped_staging(&path)? {
                Kind::UnscopedStaging
            } else {
                continue;
            };
            found.push(Leftover {
                bytes: crate::previous_copies::size(&path, 0)?,
                originals: originals(&path)?,
                name,
                path,
                kind,
            });
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(found)
}

/// Whether `path` is a previous copy's folder of this institution without a journal.
fn unfinished_copy(path: &Path, name: &str, prefix: &str) -> bool {
    name.strip_prefix(prefix)
        .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
        && matches!(
            std::fs::symlink_metadata(path.join("journal.json")),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound
        )
}

/// Whether the `.tmp` folder at `path` holds something, and only names a restore stages.
fn unscoped_staging(path: &Path) -> Result<bool, String> {
    let mut any = false;
    for entry in std::fs::read_dir(path).map_err(|_| "leftover folder unavailable")? {
        let entry = entry.map_err(|_| "leftover folder unavailable")?;
        if !entry
            .file_name()
            .to_str()
            .is_some_and(|name| STAGED.contains(&name))
        {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

fn originals(path: &Path) -> Result<Vec<String>, String> {
    let mut names = Vec::new();
    for entry in std::fs::read_dir(path).map_err(|_| "leftover folder unavailable")? {
        let entry = entry.map_err(|_| "leftover folder unavailable")?;
        if let Some(name) = entry.file_name().to_str()
            && name.starts_with("original-")
        {
            names.push(name.to_owned());
        }
    }
    names.sort();
    Ok(names)
}

/// What `remove-leftovers` was asked to do.
#[derive(Debug, Clone, Default)]
pub(crate) struct Removal {
    /// Say what would go, removing nothing.
    pub dry_run: bool,
    /// Also remove folders that hold `original-*` files.
    pub including_originals: bool,
    /// Unscoped staging folders to remove, by name.
    pub also: Vec<String>,
}

/// Splits `found` into the folders this removal takes and those it keeps, with why.
fn select(
    found: Vec<Leftover>,
    removal: &Removal,
) -> Result<(Vec<Leftover>, Vec<serde_json::Value>), String> {
    for name in &removal.also {
        if !found
            .iter()
            .any(|leftover| leftover.kind == Kind::UnscopedStaging && &leftover.name == name)
        {
            return Err(format!(
                "no unscoped staging folder named {name}; list them with --dry-run; \
                 nothing was removed"
            ));
        }
    }
    let mut taken = Vec::new();
    let mut kept = Vec::new();
    for leftover in found {
        let reason = if !leftover.originals.is_empty() && !removal.including_originals {
            Some("holds original files; repeat with --including-originals to remove it")
        } else if leftover.kind == Kind::UnscopedStaging && !removal.also.contains(&leftover.name) {
            Some("not named for this institution; check it and name it with --also")
        } else {
            None
        };
        match reason {
            Some(reason) => {
                let mut listed = leftover.json();
                if let Some(object) = listed.as_object_mut() {
                    object.insert("kept_because".to_owned(), reason.into());
                }
                kept.push(listed);
            }
            None => taken.push(leftover),
        }
    }
    Ok((taken, kept))
}

/// Removes the leftover folders of the stopped institution in `directory` that
/// `removal` allows, and records the removal in its audit log. Refuses while a restore
/// is pending or the institution runs, since a running restore's staging folder looks
/// the same as a killed one's; the institution lock tells them apart.
pub(crate) fn remove(
    directory: &Path,
    config: &Path,
    removal: &Removal,
) -> Result<serde_json::Value, String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution directory unavailable")?;
    if crate::restore_journal::pending(&directory) {
        return Err(
            "a restore is still pending; run `elzevir backup recover-restore` first".to_owned(),
        );
    }
    let lock = if removal.dry_run {
        None
    } else {
        Some(crate::backup_cli::lock(&directory)?)
    };
    let (taken, kept) = select(find(&directory, config)?, removal)?;
    let names: Vec<String> = taken.iter().map(|leftover| leftover.name.clone()).collect();
    let bytes = taken.iter().fold(0_u64, |total, leftover| {
        total.saturating_add(leftover.bytes)
    });
    let Some(lock) = lock else {
        return Ok(serde_json::json!({
            "state": "dry_run",
            "would_remove": taken.iter().map(Leftover::json).collect::<Vec<_>>(),
            "kept": kept,
        }));
    };
    if taken.is_empty() {
        return Ok(serde_json::json!({"state": "nothing_to_remove", "kept": kept}));
    }
    // Opened before the first folder goes, so an institution that cannot record refuses
    // with nothing removed.
    let store = elzevir_store::ElzevirStore::open(
        &directory.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .map_err(|_| "cannot open the institution's database to record the removal")?;
    let removed = taken.iter().try_for_each(|leftover| {
        std::fs::remove_dir_all(&leftover.path)
            .map_err(|_| format!("cannot remove {}", leftover.path.display()))
    });
    let recorded = record(
        &store,
        RestoreLeftoversRemoval {
            folders: names.clone(),
            bytes,
        },
    );
    let closed = store
        .shutdown()
        .map_err(|_| "cannot close the institution's database".to_owned());
    drop(lock);
    removed?;
    recorded?;
    closed?;
    Ok(serde_json::json!({
        "state": "removed",
        "removed": names,
        "bytes": bytes,
        "kept": kept,
    }))
}

fn record(
    store: &elzevir_store::ElzevirStore,
    removal: RestoreLeftoversRemoval,
) -> Result<(), String> {
    match store
        .submit(WriteCommand::RestoreLeftoversRemoved(Box::new(removal)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?
    {
        WriteOutput::RestoreLeftoversRemovalRecorded => Ok(()),
        _ => Err("unexpected answer from the store".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stopped institution in its own parent, with its configuration inside it.
    fn institution(root: &Path) -> PathBuf {
        let directory = root.join("library");
        std::fs::create_dir(&directory).unwrap();
        let crate::DataDir {
            store, _lock: lock, ..
        } = crate::open_store(&directory).unwrap();
        store.shutdown().unwrap();
        drop(lock);
        directory.canonicalize().unwrap()
    }

    fn folder(path: &Path, files: &[&str]) -> PathBuf {
        std::fs::create_dir(path).unwrap();
        for file in files {
            std::fs::write(path.join(file), b"staged").unwrap();
        }
        path.to_owned()
    }

    fn recorded(directory: &Path) -> Vec<serde_json::Value> {
        let db = rusqlite::Connection::open(directory.join("elzevir.db")).unwrap();
        let mut query = db
            .prepare(
                "SELECT command FROM audit_log WHERE kind = 'operations.restore_leftovers_removed'",
            )
            .unwrap();
        query
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|raw| serde_json::from_str(&raw.unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn leftovers_are_listed_first_and_removed_only_on_confirmation_and_recorded() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let config = directory.join("server.toml");
        let parent = root.path().canonicalize().unwrap();
        let stage = crate::restore_journal::stage_prefix(&directory).unwrap();
        let copy = crate::restore_journal::copy_prefix(&directory).unwrap();
        let staging = folder(&parent.join(format!("{stage}a1")), &["elzevir.db"]);
        let config_staging = folder(&directory.join(format!("{stage}b2")), &["server.toml"]);
        let unfinished = folder(
            &parent.join(format!("{copy}{}", "c".repeat(32))),
            &["database.sqlite"],
        );
        let with_originals = folder(
            &parent.join(format!("{copy}{}", "d".repeat(32))),
            &["original-elzevir.db"],
        );
        let unscoped = folder(&parent.join(".tmpAbC123"), &["elzevir.db", "secrets"]);
        // Not leftovers: someone else's temporary folder, and a previous copy that has
        // its journal (the previous copies' own commands handle it).
        let foreign = folder(&parent.join(".tmpXyZ789"), &["notes.txt"]);
        let kept_copy = folder(
            &parent.join(format!("{copy}{}", "e".repeat(32))),
            &["journal.json", "original-elzevir.db"],
        );

        let listed = find(&directory, &config).unwrap();
        let paths: Vec<_> = listed
            .iter()
            .map(|leftover| leftover.path.clone())
            .collect();
        for expected in [
            &staging,
            &config_staging,
            &unfinished,
            &with_originals,
            &unscoped,
        ] {
            assert!(paths.contains(expected), "{expected:?} not in {paths:?}");
        }
        assert_eq!(listed.len(), 5);

        let dry = remove(
            &directory,
            &config,
            &Removal {
                dry_run: true,
                ..Removal::default()
            },
        )
        .unwrap();
        assert_eq!(dry["state"], "dry_run");
        assert_eq!(dry["would_remove"].as_array().unwrap().len(), 3);
        assert_eq!(dry["kept"].as_array().unwrap().len(), 2);
        assert!(staging.exists() && unfinished.exists());
        assert!(recorded(&directory).is_empty());

        let done = remove(&directory, &config, &Removal::default()).unwrap();
        assert_eq!(done["state"], "removed");
        assert!(!staging.exists() && !config_staging.exists() && !unfinished.exists());
        assert!(with_originals.exists() && unscoped.exists());
        assert!(foreign.exists() && kept_copy.exists() && directory.join("elzevir.db").exists());

        let named = remove(
            &directory,
            &config,
            &Removal {
                including_originals: true,
                also: vec![".tmpAbC123".to_owned()],
                ..Removal::default()
            },
        )
        .unwrap();
        assert_eq!(named["removed"].as_array().unwrap().len(), 2);
        assert!(!with_originals.exists() && !unscoped.exists() && foreign.exists());

        let rows = recorded(&directory);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[0]["RestoreLeftoversRemoved"]["folders"]
                .as_array()
                .unwrap()
                .len(),
            3
        );
        assert_eq!(
            remove(&directory, &config, &Removal::default()).unwrap()["state"],
            "nothing_to_remove"
        );
    }

    #[test]
    fn nothing_goes_while_the_institution_runs_a_restore_is_pending_or_a_name_is_wrong() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let config = directory.join("server.toml");
        let stage = crate::restore_journal::stage_prefix(&directory).unwrap();
        let staging = folder(
            &root
                .path()
                .canonicalize()
                .unwrap()
                .join(format!("{stage}a1")),
            &["elzevir.db"],
        );

        let wrong = Removal {
            also: vec![".tmpNotThere".to_owned()],
            ..Removal::default()
        };
        assert!(
            remove(&directory, &config, &wrong)
                .unwrap_err()
                .contains("nothing was removed")
        );

        let running = crate::backup_cli::lock(&directory).unwrap();
        assert!(remove(&directory, &config, &Removal::default()).is_err());
        drop(running);

        std::fs::write(directory.join("elzevir-restore.json"), b"{}").unwrap();
        assert!(
            remove(&directory, &config, &Removal::default())
                .unwrap_err()
                .contains("pending")
        );
        assert!(staging.exists());
        assert!(recorded(&directory).is_empty());
    }
}
