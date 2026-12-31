// SPDX-License-Identifier: GPL-3.0-or-later
//! The previous copies that restores keep beside an institution: where they are, how
//! long they are kept, and their recorded removal (docs/specs/operations/backup.md,
//! "The previous copy"; decision D8 of the v7.5 audit).
//!
//! A previous copy holds the replaced database, so it holds patron data. The service
//! account cannot reach it (it sits in the administrator-controlled parent), so the
//! operator's own tools list it, apply the retention and remove it.

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::previous_copy::{PreviousCopyPutBack, PreviousCopyRemoval, RemovalCause};
use std::path::{Path, PathBuf};

/// Most folder levels walked to add up a copy's size; a search index is shallower.
const MAX_DEPTH: usize = 8;

/// The independent image of the replaced database, absent when it could not be read.
pub(crate) const IMAGE: &str = "database.sqlite";

/// The note a copy keeps once it has been put back, so a repeated request changes nothing.
const PUT_BACK: &str = "put-back.json";

/// One previous copy of this institution.
#[derive(Debug, Clone)]
pub(crate) struct PreviousCopy {
    /// The 32-digit identity at the end of the folder name.
    pub id: String,
    /// The folder, beside the institution's directory.
    pub path: PathBuf,
    /// When the restore wrote its private journal.
    pub created: jiff::Timestamp,
    /// The bytes of its regular files, when measured.
    pub bytes: u64,
}

impl PreviousCopy {
    /// The end of the retention for this copy.
    pub(crate) fn kept_until(&self, days: u16) -> jiff::Timestamp {
        self.created
            .checked_add(jiff::SignedDuration::from_hours(24 * i64::from(days)))
            .unwrap_or(jiff::Timestamp::MAX)
    }

    /// Whether the retention has ended at `now`.
    pub(crate) fn expired(&self, now: jiff::Timestamp, days: u16) -> bool {
        self.kept_until(days) <= now
    }

    /// The copy as the CLI shows it.
    pub(crate) fn json(&self, now: jiff::Timestamp, days: u16) -> serde_json::Value {
        serde_json::json!({
            "id": self.id,
            "path": self.path,
            "created_at": self.created.to_string(),
            "kept_until": self.kept_until(days).to_string(),
            "expired": self.expired(now, days),
            "bytes": self.bytes,
            "put_back": self.path.join(PUT_BACK).is_file(),
        })
    }
}

/// The previous copies of the institution in `directory`, oldest first. A folder of an
/// update's cold backup, which has no restore journal, is not one. Without `measure`,
/// sizes are left at zero, so the panel's frequent look stays a single folder read.
pub(crate) fn list(directory: &Path, measure: bool) -> Result<Vec<PreviousCopy>, String> {
    let parent = crate::restore_journal::trusted_parent(directory)?;
    let prefix = crate::restore_journal::copy_prefix(directory)?;
    let mut copies = Vec::new();
    for entry in std::fs::read_dir(&parent).map_err(|_| "institution parent unavailable")? {
        let entry = entry.map_err(|_| "institution parent unavailable")?;
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(|name| name.strip_prefix(&prefix)) else {
            continue;
        };
        if id.len() != 32 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            continue;
        }
        let path = entry.path();
        let folder = std::fs::symlink_metadata(&path).map_err(|_| "previous copy unavailable")?;
        let Ok(journal) = std::fs::symlink_metadata(path.join("journal.json")) else {
            continue;
        };
        if !folder.is_dir() || folder.is_symlink() || !journal.is_file() {
            continue;
        }
        let created = journal
            .modified()
            .ok()
            .and_then(|time| jiff::Timestamp::try_from(time).ok())
            .ok_or("previous copy time unavailable")?;
        copies.push(PreviousCopy {
            id: id.to_owned(),
            bytes: if measure { size(&path, 0)? } else { 0 },
            path,
            created,
        });
    }
    copies.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    Ok(copies)
}

/// The bytes of regular files under `path`, without following links.
pub(crate) fn size(path: &Path, depth: usize) -> Result<u64, String> {
    if depth > MAX_DEPTH {
        return Err("previous copy is nested too deeply".to_owned());
    }
    let mut total = 0_u64;
    for entry in std::fs::read_dir(path).map_err(|_| "previous copy unavailable")? {
        let entry = entry.map_err(|_| "previous copy unavailable")?;
        let metadata =
            std::fs::symlink_metadata(entry.path()).map_err(|_| "previous copy unavailable")?;
        let bytes = if metadata.is_dir() {
            size(&entry.path(), depth + 1)?
        } else if metadata.is_file() {
            metadata.len()
        } else {
            0
        };
        total = total.saturating_add(bytes);
    }
    Ok(total)
}

/// Where a removal is recorded: the database itself while the institution is stopped,
/// or the running server through the administration channel.
enum Recorder {
    Stopped(
        Box<elzevir_store::ElzevirStore>,
        // Held until the store is closed, so the institution cannot start meanwhile.
        crate::InstitutionLock,
    ),
    Running(crate::runtime_info::RuntimeInfo),
}

impl Recorder {
    fn open(directory: &Path) -> Result<Self, String> {
        if let Ok(lock) = crate::backup_cli::lock(directory) {
            let store = elzevir_store::ElzevirStore::open(
                &directory.join("elzevir.db"),
                &elzevir_store::StoreConfig::default(),
                elzevir_store::ElzevirHandler,
            )
            .map_err(|_| "cannot open the institution's database to record the removal")?;
            return Ok(Self::Stopped(Box::new(store), lock));
        }
        crate::runtime_info::read(&directory.join(crate::runtime_info::NAME))
            .map(Self::Running)
            .map_err(|_| {
                "the institution is starting or stopping; wait until it is running or stopped"
                    .to_owned()
            })
    }

    fn record(&self, removal: PreviousCopyRemoval) -> Result<(), String> {
        match self {
            Self::Stopped(store, _) => record(store, removal),
            Self::Running(info) => crate::admin::record_previous_copy_removal(info, removal),
        }
    }

    fn close(self) -> Result<(), String> {
        match self {
            Self::Stopped(store, lock) => {
                let closed = store
                    .shutdown()
                    .map_err(|_| "cannot close the institution's database".to_owned());
                drop(lock);
                closed
            }
            Self::Running(_) => Ok(()),
        }
    }
}

/// Removes `copies` and records each removal in the institution's audit log. Returns the
/// identities removed. Where the removal will be recorded is settled before the first
/// file goes, so an institution that cannot record refuses with nothing removed.
pub(crate) fn remove(
    directory: &Path,
    copies: &[PreviousCopy],
    cause: RemovalCause,
) -> Result<Vec<String>, String> {
    if copies.is_empty() {
        return Ok(Vec::new());
    }
    let recorder = Recorder::open(directory)?;
    let result = (|| -> Result<Vec<String>, String> {
        let mut removed = Vec::new();
        for copy in copies {
            crate::restore_journal::discard(directory, &copy.id)?;
            let removal = PreviousCopyRemoval {
                id: copy.id.clone(),
                created_at: copy.created.to_string(),
                bytes: copy.bytes,
                cause,
            };
            recorder.record(removal).map_err(|error| {
                format!(
                    "previous copy {} was removed but not recorded: {error}",
                    copy.id
                )
            })?;
            removed.push(copy.id.clone());
        }
        Ok(removed)
    })();
    let closed = recorder.close();
    let removed = result?;
    closed?;
    Ok(removed)
}

/// Records one removal through the writer.
pub(crate) fn record(
    store: &elzevir_store::ElzevirStore,
    removal: PreviousCopyRemoval,
) -> Result<(), String> {
    match store
        .submit(WriteCommand::PreviousCopyRemoved(Box::new(removal)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?
    {
        WriteOutput::PreviousCopyRemovalRecorded => Ok(()),
        _ => Err("unexpected answer from the store".to_owned()),
    }
}

/// What `restore-previous-copy` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PutBack {
    /// Check the copy and say what would change, changing nothing.
    DryRun,
    /// Put it back; the operator confirmed.
    Confirmed,
}

/// Puts the previous copy `id` back in place of the stopped institution in `directory`.
///
/// Nothing changes until the copy's own database image passes its integrity check and a
/// full backup of the current state exists. The swap uses the restore journal, so an
/// interruption is finished by `recover-restore`. A copy already put back is reported
/// as such, and nothing changes.
pub(crate) fn put_back(
    directory: &Path,
    id: &str,
    mode: PutBack,
    backup: impl FnOnce(&Path, &Path) -> Result<(), String>,
) -> Result<serde_json::Value, String> {
    let directory = directory
        .canonicalize()
        .map_err(|_| "institution directory unavailable")?;
    let copy = list(&directory, true)?
        .into_iter()
        .find(|copy| copy.id == id)
        .ok_or("no previous copy with that identity; list them with `previous-copies`")?;
    if copy.path.join(PUT_BACK).is_file() {
        return Ok(serde_json::json!({"state": "already_put_back", "id": copy.id}));
    }
    let journal = crate::restore_journal::previous(&directory, id)?;
    let held = journal.held(&directory)?;
    if !held.iter().any(|name| name == "elzevir.db") {
        return Err(
            "this previous copy no longer holds a database; nothing was changed".to_owned(),
        );
    }
    if !copy.path.join(IMAGE).is_file() {
        return Err(format!(
            "this Elzevir could not read the database that this copy keeps when the restore \
             replaced it: it was damaged or of a newer version. Its files are in {}; \
             nothing was changed",
            copy.path.display()
        ));
    }
    elzevir_store::inspect_snapshot_controlled(
        &copy.path.join(IMAGE),
        std::sync::Arc::new(|| false),
    )
    .map_err(|error| {
        format!("the previous copy failed its integrity check ({error}); nothing was changed")
    })?;
    // Kept inside the copy: private to the operator, and kept and removed with it.
    let replaced_state = copy.path.join(format!(
        "replaced-state-{}.elzevir.zst",
        crate::backup_archive::identifier()?
    ));
    if mode == PutBack::DryRun {
        return Ok(serde_json::json!({
            "state": "dry_run",
            "id": copy.id,
            "path": copy.path,
            "integrity": "ok",
            "would_put_back": held,
            "current_state_would_be_saved_to": replaced_state,
        }));
    }
    // The current state may hold work done since the restore; keep it first.
    backup(&replaced_state, journal.config())?;
    let lock = crate::backup_cli::lock(&directory)?;
    journal.put_back(&directory, &lock)?;
    let note = serde_json::json!({
        "put_back_at": jiff::Timestamp::now().to_string(),
        "replaced_state_backup": replaced_state,
    });
    crate::backup_archive::write_new(
        &copy.path.join(PUT_BACK),
        &serde_json::to_vec(&note).map_err(|_| "cannot encode the put-back note")?,
    )?;
    let record = PreviousCopyPutBack {
        id: copy.id.clone(),
        created_at: copy.created.to_string(),
        replaced_state_backup: replaced_state.display().to_string(),
    };
    let recorded = record_put_back(&directory, record, lock);
    let mut answer = serde_json::json!({
        "state": "put_back",
        "id": copy.id,
        "put_back": held,
        "replaced_state_backup": replaced_state,
        "next": "Start the institution and check its local catalog.",
    });
    if let (Err(error), Some(object)) = (recorded, answer.as_object_mut()) {
        // The files are back either way; say plainly that the History lacks the row.
        object.insert("record_error".to_owned(), error.into());
    }
    Ok(answer)
}

/// Records the return in the database that is now in place, still under `lock`.
fn record_put_back(
    directory: &Path,
    record: PreviousCopyPutBack,
    lock: crate::InstitutionLock,
) -> Result<(), String> {
    let store = elzevir_store::ElzevirStore::open(
        &directory.join("elzevir.db"),
        &elzevir_store::StoreConfig::default(),
        elzevir_store::ElzevirHandler,
    )
    .map_err(|_| "cannot open the database put back to record the return")?;
    let written = match store
        .submit(WriteCommand::PreviousCopyPutBack(Box::new(record)))
        .map_err(|e| e.to_string())?
        .wait()
        .map_err(|e| e.to_string())?
    {
        WriteOutput::PreviousCopyPutBackRecorded => Ok(()),
        _ => Err("unexpected answer from the store".to_owned()),
    };
    let closed = store
        .shutdown()
        .map_err(|_| "cannot close the institution's database".to_owned());
    drop(lock);
    written.and(closed)
}

/// Removes, and records, every previous copy past the retention at `now`, except `keep`.
pub(crate) fn apply_retention(
    directory: &Path,
    now: jiff::Timestamp,
    days: u16,
    keep: Option<&str>,
) -> Result<Vec<String>, String> {
    let expired: Vec<PreviousCopy> = list(directory, true)?
        .into_iter()
        .filter(|copy| copy.expired(now, days) && Some(copy.id.as_str()) != keep)
        .collect();
    remove(directory, &expired, RemovalCause::Retention { days })
}

/// Applies the retention after a restore that the panel ran, keeping its new copy. The
/// restore is complete whatever happens here, and the panel lists the copies that remain,
/// so a failure is left for the next restore or for `remove-previous-copy --expired`.
pub(crate) fn after_restore(directory: &Path, kept: &str) {
    if let Ok(policy) = crate::operations_config::load(directory) {
        // Deliberately ignored, as said above: the copies stay listed, nothing is lost.
        apply_retention(
            directory,
            jiff::Timestamp::now(),
            policy.previous_copy_days,
            Some(kept),
        )
        .ok();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup_cli::{remove_previous, restore, restored, snapshot_zst};

    /// A stopped institution in its own parent, so its previous copies stay in `root`.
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

    fn backup(directory: &Path, root: &Path, name: &str) -> PathBuf {
        let output = root.join(format!("{name}.elzevir.zst"));
        snapshot_zst(directory, Some(output.clone()), false, None).unwrap();
        output
    }

    /// The commands of the recorded removals, oldest first.
    fn removals(directory: &Path) -> Vec<serde_json::Value> {
        let db = rusqlite::Connection::open(directory.join("elzevir.db")).unwrap();
        let mut query = db
            .prepare(
                "SELECT command FROM audit_log WHERE kind = 'operations.previous_copy_removed'
                 ORDER BY seq",
            )
            .unwrap();
        query
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|raw| serde_json::from_str(&raw.unwrap()).unwrap())
            .collect()
    }

    #[test]
    fn a_restore_names_its_previous_copy_and_keeps_it_for_the_retention() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        assert!(!kept.written_after_backup);
        let now = jiff::Timestamp::now();
        let report = restored(&directory, &kept.id, now).unwrap();
        assert_eq!(report.removed, Ok(Vec::new()));
        let path = PathBuf::from(report.copy["path"].as_str().unwrap());
        assert_eq!(path.parent(), directory.parent());
        assert!(path.join("database.sqlite").is_file());
        assert!(path.join("original-elzevir.db").is_file());
        assert_eq!(report.copy["id"], kept.id.as_str());
        assert_eq!(report.copy["expired"], false);
        assert!(report.copy["bytes"].as_u64().unwrap() > 0);
        let created: jiff::Timestamp = report.copy["created_at"].as_str().unwrap().parse().unwrap();
        let until: jiff::Timestamp = report.copy["kept_until"].as_str().unwrap().parse().unwrap();
        assert_eq!(until.duration_since(created).as_hours(), 30 * 24);

        let copies = list(&directory, true).unwrap();
        assert_eq!(copies.len(), 1);
        assert!(
            !copies[0].expired(
                until
                    .checked_sub(jiff::SignedDuration::from_secs(1))
                    .unwrap(),
                30
            )
        );
        assert!(copies[0].expired(until, 30));
    }

    #[test]
    fn removal_needs_confirmation_refuses_unknown_copies_and_is_recorded() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        let now = jiff::Timestamp::now();
        assert_eq!(
            remove_previous(&directory, Some(&kept.id), false, false, now).unwrap_err(),
            "removing a previous copy cannot be undone; repeat with --confirm-removal"
        );
        assert_eq!(
            remove_previous(&directory, Some(&"ab".repeat(16)), false, true, now).unwrap_err(),
            "no previous copy with that identity; list them with `previous-copies`"
        );
        assert_eq!(list(&directory, false).unwrap().len(), 1);
        assert!(removals(&directory).is_empty());

        let path = list(&directory, false).unwrap()[0].path.clone();
        let removed = remove_previous(&directory, Some(&kept.id), false, true, now).unwrap();
        assert_eq!(removed, std::slice::from_ref(&kept.id));
        assert!(!path.exists());
        assert!(list(&directory, false).unwrap().is_empty());
        let recorded = removals(&directory);
        assert_eq!(recorded.len(), 1);
        let removal = &recorded[0]["PreviousCopyRemoved"];
        assert_eq!(removal["id"], kept.id.as_str());
        assert_eq!(removal["cause"], "confirmed");
        assert!(removal["bytes"].as_u64().unwrap() > 0);
    }

    /// Writes one audit row into the stopped institution, as work done since a backup.
    fn work(directory: &Path) {
        let crate::DataDir {
            store, _lock: lock, ..
        } = crate::open_store(directory).unwrap();
        record(
            &store,
            PreviousCopyRemoval {
                id: "cd".repeat(16),
                created_at: jiff::Timestamp::now().to_string(),
                bytes: 1,
                cause: RemovalCause::Confirmed,
            },
        )
        .unwrap();
        store.shutdown().unwrap();
        drop(lock);
    }

    fn rows(directory: &Path, kind: &str) -> usize {
        let db = rusqlite::Connection::open(directory.join("elzevir.db")).unwrap();
        db.query_row(
            "SELECT COUNT(*) FROM audit_log WHERE kind = ?1",
            [kind],
            |row| row.get::<_, i64>(0),
        )
        .map(|count| usize::try_from(count).unwrap())
        .unwrap()
    }

    fn save_current(directory: &Path) -> impl FnOnce(&Path, &Path) -> Result<(), String> + '_ {
        |output, _config| snapshot_zst(directory, Some(output.to_path_buf()), false, None)
    }

    #[test]
    fn a_previous_copy_is_put_back_after_saving_the_current_state_and_only_once() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        // Work done after the backup lives only in the previous copy once restored.
        work(&directory);
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        assert!(kept.written_after_backup);
        assert_eq!(rows(&directory, "operations.previous_copy_removed"), 0);

        let dry = put_back(
            &directory,
            &kept.id,
            PutBack::DryRun,
            save_current(&directory),
        )
        .unwrap();
        assert_eq!(dry["state"], "dry_run");
        assert_eq!(dry["integrity"], "ok");
        assert!(
            dry["would_put_back"]
                .as_array()
                .unwrap()
                .iter()
                .any(|name| name == "elzevir.db")
        );
        assert_eq!(rows(&directory, "operations.previous_copy_removed"), 0);
        let copy = list(&directory, false).unwrap().remove(0);
        assert!(!std::fs::read_dir(&copy.path).unwrap().any(|entry| {
            entry
                .unwrap()
                .file_name()
                .to_string_lossy()
                .starts_with("replaced-state-")
        }));

        let done = put_back(
            &directory,
            &kept.id,
            PutBack::Confirmed,
            save_current(&directory),
        )
        .unwrap();
        assert_eq!(done["state"], "put_back");
        assert!(done.get("record_error").is_none());
        // The work is back, and the return is in the History of the database put back.
        assert_eq!(rows(&directory, "operations.previous_copy_removed"), 1);
        assert_eq!(rows(&directory, "operations.previous_copy_put_back"), 1);
        assert!(!crate::restore_journal::pending(&directory));
        let saved = PathBuf::from(done["replaced_state_backup"].as_str().unwrap());
        assert_eq!(saved.parent(), Some(copy.path.as_path()));
        crate::backup_archive::verify(&saved, Path::new("")).unwrap();
        let listed = list(&directory, false).unwrap();
        assert_eq!(listed[0].json(jiff::Timestamp::now(), 30)["put_back"], true);

        let again = put_back(
            &directory,
            &kept.id,
            PutBack::Confirmed,
            save_current(&directory),
        )
        .unwrap();
        assert_eq!(again["state"], "already_put_back");
        assert_eq!(rows(&directory, "operations.previous_copy_put_back"), 1);
    }

    #[test]
    fn a_damaged_or_unknown_copy_is_refused_before_anything_changes() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        work(&directory);
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        assert_eq!(
            put_back(
                &directory,
                &"ab".repeat(16),
                PutBack::Confirmed,
                save_current(&directory)
            )
            .unwrap_err(),
            "no previous copy with that identity; list them with `previous-copies`"
        );
        let copy = list(&directory, false).unwrap().remove(0);
        std::fs::write(copy.path.join("database.sqlite"), b"not a database").unwrap();
        let refusal = put_back(
            &directory,
            &kept.id,
            PutBack::Confirmed,
            save_current(&directory),
        )
        .unwrap_err();
        assert!(refusal.contains("integrity check"), "{refusal}");
        assert!(refusal.ends_with("nothing was changed"));
        assert_eq!(rows(&directory, "operations.previous_copy_removed"), 0);
        assert!(copy.path.join("original-elzevir.db").is_file());
        assert!(!crate::restore_journal::pending(&directory));
    }

    #[test]
    fn the_retention_removes_older_copies_but_never_the_newest_restore() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        let first = restore(&image, Path::new(""), &directory, None).unwrap();
        let second = restore(&image, Path::new(""), &directory, None).unwrap();
        // 31 days on, both copies are past the default 30 days; the restore that has just
        // finished keeps its own.
        let later = jiff::Timestamp::now()
            .checked_add(jiff::SignedDuration::from_hours(31 * 24))
            .unwrap();
        let report = restored(&directory, &second.id, later).unwrap();
        assert_eq!(report.removed, Ok(vec![first.id.clone()]));
        assert_eq!(report.copy["expired"], true);
        let left: Vec<String> = list(&directory, false)
            .unwrap()
            .into_iter()
            .map(|copy| copy.id)
            .collect();
        assert_eq!(left, std::slice::from_ref(&second.id));
        // On request, every expired copy goes.
        assert_eq!(
            remove_previous(&directory, None, true, true, later).unwrap(),
            std::slice::from_ref(&second.id)
        );
        let causes: Vec<_> = removals(&directory)
            .iter()
            .map(|command| command["PreviousCopyRemoved"]["cause"].clone())
            .collect();
        assert_eq!(causes, ["retention", "retention"]);
        assert_eq!(removals(&directory)[0]["PreviousCopyRemoved"]["days"], 30);
        // Nothing past retention: nothing removed, nothing recorded.
        assert_eq!(
            apply_retention(&directory, later, 30, None).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_pending_restore_an_update_backup_and_another_institution_are_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        // An update's cold backup: same folder shape, no restore journal.
        let update = crate::restore_journal::create_safety(
            &directory,
            crate::restore_access::Keeper::Operator,
        )
        .unwrap();
        std::fs::write(update.join("update.age"), b"cold backup").unwrap();
        // Another institution's copy in the same parent.
        let other = root.path().join(format!(
            ".elzevir-restore-{}-{}",
            "0".repeat(16),
            "cd".repeat(16)
        ));
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("journal.json"), b"{}").unwrap();
        let ids: Vec<String> = list(&directory, false)
            .unwrap()
            .into_iter()
            .map(|c| c.id)
            .collect();
        assert_eq!(ids, std::slice::from_ref(&kept.id));
        let update_id = update
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .rsplit('-')
            .next()
            .unwrap();
        assert_eq!(
            crate::restore_journal::discard(&directory, update_id).unwrap_err(),
            "this folder is not a restore's previous copy"
        );
        assert!(update.join("update.age").exists());

        // A restore interrupted mid-swap leaves its marker: nothing may be removed.
        std::fs::write(directory.join("elzevir-restore.json"), b"{}").unwrap();
        let now = jiff::Timestamp::now();
        assert_eq!(
            remove_previous(&directory, Some(&kept.id), false, true, now).unwrap_err(),
            "a restore is still pending; run `elzevir backup recover-restore` first"
        );
        assert!(list(&directory, false).unwrap()[0].path.exists());
        assert!(other.exists());
    }

    #[test]
    fn a_database_written_after_the_backup_is_reported() {
        let root = tempfile::tempdir().unwrap();
        let directory = institution(root.path());
        let image = backup(&directory, root.path(), "first");
        // The live database is written after the backup was made.
        let later = std::fs::File::options()
            .write(true)
            .open(directory.join("elzevir.db"))
            .unwrap();
        later
            .set_modified(std::time::SystemTime::now() + std::time::Duration::from_secs(5))
            .unwrap();
        drop(later);
        let kept = restore(&image, Path::new(""), &directory, None).unwrap();
        assert!(kept.written_after_backup);
    }
}
