// SPDX-License-Identifier: GPL-3.0-or-later
//! Ownership survives truncation of the presentation job history.
use serde::{Deserialize, Serialize};
use std::{io::Read as _, path::Path};
#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    ids: Vec<String>,
}
fn load(directory: &Path) -> Result<Catalog, String> {
    let path = directory.join("backup-artifacts.json");
    if matches!(std::fs::symlink_metadata(&path), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(Catalog::default());
    }
    if crate::backup_archive::regular(&path)? > 524_288 {
        return Err("backup artifact catalog exceeds limit".to_owned());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(524_289).read_to_end(&mut bytes))
        .map_err(|_| "backup artifact catalog unavailable")?;
    let catalog: Catalog =
        serde_json::from_slice(&bytes).map_err(|_| "invalid backup artifact catalog")?;
    let unique = catalog
        .ids
        .iter()
        .collect::<std::collections::BTreeSet<_>>();
    if catalog.ids.len() > 8192
        || unique.len() != catalog.ids.len()
        || catalog.ids.iter().any(|id| !crate::cloud::valid_id(id))
    {
        return Err("invalid backup artifact catalog".to_owned());
    }
    Ok(catalog)
}
pub(crate) fn ids(directory: &Path) -> Result<Vec<String>, String> {
    Ok(load(directory)?.ids)
}
/// Inspect only the newest entry; verification was performed by the publisher.
pub(crate) fn observation(directory: &Path, ids: &[String]) -> elzevir_panel::LocalBackup {
    use elzevir_panel::LocalBackup;
    let folder = directory.join("backups");
    match std::fs::symlink_metadata(&folder) {
        Ok(meta) if meta.is_dir() => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && ids.is_empty() => {
            return LocalBackup::Empty;
        }
        _ => return LocalBackup::Unknown,
    }
    if let Some(id) = ids.last() {
        if crate::backup_cli::artifact(directory, id)
            .and_then(|path| crate::backup_archive::regular(&path))
            .is_ok_and(|size| size > 0)
        {
            return LocalBackup::Verified;
        }
    } else if std::fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none()) {
        return LocalBackup::Empty;
    }
    LocalBackup::Unknown
}

/// Bound the filesystem work per observation to the policy's maximum retention.
pub(crate) fn panel_history(
    directory: &Path,
    ids: &[String],
) -> Vec<elzevir_panel::BackupArtifact> {
    let regular_folder =
        std::fs::symlink_metadata(directory.join("backups")).is_ok_and(|m| m.is_dir());
    ids.iter()
        .rev()
        .take(365)
        .map(|id| {
            // A missing or unreadable file remains a visible catalogue entry.
            let archive = regular_folder
                .then(|| crate::backup_cli::artifact(directory, id).ok())
                .flatten();
            let metadata = archive
                .as_ref()
                .and_then(|p| std::fs::symlink_metadata(p).ok())
                .filter(|m| m.is_file() && m.len() > 0);
            elzevir_panel::BackupArtifact {
                format: archive
                    .as_deref()
                    .map(elzevir_panel::BackupFormat::from_path)
                    .unwrap_or_default(),
                id: id.clone(),
                bytes: metadata.as_ref().map(std::fs::Metadata::len),
                modified: metadata
                    .and_then(|m| m.modified().ok())
                    .and_then(|at| jiff::Timestamp::try_from(at).ok())
                    .map(|at| at.strftime("%F %R UTC").to_string()),
                export: None,
                export_at: None,
                recheck: None,
            }
        })
        .collect()
}

fn save(directory: &Path, catalog: &Catalog) -> Result<(), String> {
    crate::private_record::publish(
        directory,
        &directory.join("backup-artifacts.json"),
        &serde_json::to_vec(catalog).map_err(|_| "cannot encode backup artifact catalog")?,
    )
}
pub(crate) fn record(directory: &Path, id: &str) -> Result<(), String> {
    crate::backup_archive::regular(&crate::backup_cli::artifact(directory, id)?)?;
    let mut catalog = load(directory)?;
    if !catalog.ids.iter().any(|current| current == id) {
        catalog.ids.push(id.to_owned());
    }
    if catalog.ids.len() > 8192 {
        return Err("backup artifact catalog limit exceeded; review retention".to_owned());
    }
    save(directory, &catalog)
}
/// Whether the copy `id` is whole, read to its end.
pub(crate) fn opens(directory: &Path, id: &str) -> bool {
    let whole = crate::backup_cli::artifact(directory, id)
        .and_then(|path| crate::backup_archive::verify(&path, &directory.join("backup.key")));
    if whole.is_err() {
        tracing::warn!(event = "backup.damaged_copy_kept", id);
    }
    whole.is_ok()
}

/// Keeps the newest `keep` copies, asking `opens` of the oldest of them.
pub(crate) fn retain(
    directory: &Path,
    keep: u16,
    opens: impl Fn(&Path, &str) -> bool,
) -> Result<(), String> {
    let mut catalog = load(directory)?;
    let remove = catalog.ids.len().saturating_sub(usize::from(keep.max(1)));
    let pinned = crate::cloud_plans::pinned(directory)?;
    // The oldest copy that would stay has to open, or the one before it stays too: a damaged
    // copy does not take the place of a good one.
    let spare = remove > 0
        && catalog
            .ids
            .get(remove)
            .is_some_and(|oldest| !opens(directory, oldest));
    let expired = catalog
        .ids
        .iter()
        .take(remove.saturating_sub(usize::from(spare)))
        .filter(|id| !pinned.contains(*id))
        .cloned()
        .collect::<std::collections::BTreeSet<_>>();
    for id in &expired {
        let path = crate::backup_cli::artifact(directory, id)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() && !metadata.is_symlink() => {
                std::fs::remove_file(path).map_err(|_| "local backup retention failed")?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            _ => return Err("local backup retention target refused".to_owned()),
        }
    }
    catalog.ids.retain(|id| !expired.contains(id));
    save(directory, &catalog)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_names_resolve_and_conflicting_ids_are_refused() {
        use elzevir_panel::BackupFormat;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("backups");
        std::fs::create_dir(&folder).unwrap();
        let id = "aa".repeat(16);
        let old = folder.join(BackupFormat::Age.filename(&id));
        std::fs::write(&old, b"legacy").unwrap();
        assert_eq!(crate::backup_cli::artifact(root.path(), &id).unwrap(), old);
        let current = folder.join(BackupFormat::Zstandard.filename(&id));
        std::fs::write(current, b"current").unwrap();
        assert!(crate::backup_cli::artifact(root.path(), &id).is_err());
    }
    #[test]
    fn observation_requires_a_retained_regular_file_and_an_intact_catalog() {
        use elzevir_panel::LocalBackup;
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let id = "42".repeat(16);
        assert_eq!(observation(dir, &[]), LocalBackup::Empty);
        std::fs::create_dir(dir.join("backups")).unwrap();
        let file = crate::backup_cli::artifact(dir, &id).unwrap();
        std::fs::write(&file, b"uncatalogued").unwrap();
        assert_eq!(observation(dir, &[]), LocalBackup::Unknown);
        record(dir, &id).unwrap();
        assert_eq!(observation(dir, &ids(dir).unwrap()), LocalBackup::Verified);
        std::fs::remove_file(file).unwrap();
        assert_eq!(observation(dir, &ids(dir).unwrap()), LocalBackup::Unknown);
        std::fs::write(dir.join("backup-artifacts.json"), b"invalid").unwrap();
        assert!(ids(dir).is_err());
    }
    /// A copy that does not open must not push out the good one before it.
    #[test]
    fn a_damaged_copy_does_not_take_the_place_of_a_good_one() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        std::fs::create_dir(root.join("backups")).unwrap();
        let ids = ["a", "b", "c", "d"].map(|letter| letter.repeat(32));
        let file = |id: &str| crate::backup_cli::artifact(root, id).unwrap();
        let publish = |id: &str| {
            crate::backup_archive::write_new(&file(id), b"fictional").unwrap();
            record(root, id).unwrap();
        };
        let [good, damaged, next, last] = &ids;
        for id in [good, damaged, next] {
            publish(id);
        }
        retain(root, 2, |_, id| id != damaged).unwrap();
        assert!(file(good).exists());
        // Once the oldest that stays opens, both older ones go.
        publish(last);
        retain(root, 2, |_, id| id != damaged).unwrap();
        assert!(!file(good).exists() && !file(damaged).exists());
        assert!(file(next).exists() && file(last).exists());
        // What the server asks of each copy.
        assert!(!opens(root, last));
    }
    #[test]
    fn retention_beyond_job_history_keeps_the_requested_count_and_preserves_unknown_files() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::create_dir(directory.path().join("backups")).unwrap();
        for number in 0_u32..90 {
            let id = format!("{number:032x}");
            crate::backup_archive::write_new(
                &crate::backup_cli::artifact(directory.path(), &id).unwrap(),
                b"fictional encrypted artifact",
            )
            .unwrap();
            record(directory.path(), &id).unwrap();
        }
        let unknown = directory.path().join("backups/other.age");
        std::fs::write(&unknown, b"unowned").unwrap();
        retain(directory.path(), 70, |_, _| true).unwrap();
        assert_eq!(
            std::fs::read_dir(directory.path().join("backups"))
                .unwrap()
                .count(),
            71
        );
        assert!(unknown.exists());
        assert!(
            !crate::backup_cli::artifact(directory.path(), &format!("{:032x}", 19))
                .unwrap()
                .exists()
        );
        assert!(
            crate::backup_cli::artifact(directory.path(), &format!("{:032x}", 20))
                .unwrap()
                .exists()
        );
    }
}

#[cfg(test)]
mod panel_history_tests {
    #[test]
    fn projection_keeps_a_missing_catalog_entry_distinct_from_a_verified_file() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        std::fs::create_dir(dir.join("backups")).unwrap();
        let first = "af".repeat(16);
        let missing = "bf".repeat(16);
        let path = crate::backup_cli::artifact(dir, &first).unwrap();
        std::fs::write(&path, b"fixture").unwrap();
        let rows = super::panel_history(dir, &[first.clone(), missing.clone()]);
        assert_eq!(rows[0].id, missing);
        assert_eq!(rows[0].bytes, None);
        assert_eq!(rows[1].id, first);
        assert_eq!(rows[1].bytes, Some(7));
    }
}
