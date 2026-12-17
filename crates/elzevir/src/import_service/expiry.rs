// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily removal of staged batches past their retention
//! (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 10).
//! A batch goes as a cancellation would take it: closed, then its files removed. Import
//! activities and source rows in the catalog stay (point 9).

use std::path::Path;
use std::time::SystemTime;

use crate::import_batches::Batches;
use crate::import_config::ImportRetention;

/// What one removal did.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Removal {
    /// Batches removed.
    pub(crate) removed: usize,
    /// Source sets past their retention left for the next day because a review reads
    /// them now.
    pub(crate) busy: usize,
    /// Batches whose removal failed; the next day tries again.
    pub(crate) failed: usize,
}

/// Removes every operator's batches whose last activity is at least their retention
/// before `now`, or says why the batches could not be opened (another command holds
/// them, or a restore waits for recovery).
pub(crate) fn remove_expired(
    data_dir: &Path,
    retention: ImportRetention,
    now: SystemTime,
) -> Result<Removal, String> {
    if crate::restore_journal::pending(data_dir) {
        return Err("interrupted restore requires recovery before removing import batches".into());
    }
    let Some(batches) = Batches::open_all(data_dir)? else {
        return Ok(Removal::default());
    };
    let expired = batches.expired(retention, now)?;
    let mut removal = Removal {
        busy: expired.busy,
        ..Removal::default()
    };
    for mut batch in expired.batches {
        super::close(&mut batch);
        match batches.save(&batch).and_then(|()| batches.clean(&batch)) {
            Ok(()) => removal.removed += 1,
            Err(_) => removal.failed += 1,
        }
    }
    Ok(removal)
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{Removal, remove_expired};
    use crate::import_batches::Batches;
    use crate::import_config::ImportRetention;

    const DAY: Duration = Duration::from_hours(24);

    fn stage(data: &std::path::Path, operator: u64, text: &str) -> String {
        let batches = Batches::open(data, operator, true).unwrap();
        let delimited = Some(elzevir_app::import_detection::ImportFormat::Delimited);
        let batch = batches.stage(text.as_bytes(), delimited, false).unwrap();
        batch.summary().id
    }

    fn ids(data: &std::path::Path, operator: u64) -> Vec<String> {
        Batches::open(data, operator, true)
            .unwrap()
            .list()
            .unwrap()
            .into_iter()
            .map(|summary| summary.id)
            .collect()
    }

    #[test]
    fn every_operators_batches_go_after_their_retention_and_not_before() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        assert_eq!(
            remove_expired(data, ImportRetention::default(), SystemTime::now()),
            Ok(Removal::default())
        );
        let first = stage(data, 1, "title,author\nOne,Ana\nTwo,Bia\n");
        let second = stage(data, 2, "title,author\nThree,Caio\nFour,Dora\n");
        let retention = ImportRetention {
            batches: 3,
            source_sets: 30,
        };
        let soon = SystemTime::now() + 2 * DAY;
        assert_eq!(
            remove_expired(data, retention, soon),
            Ok(Removal::default())
        );
        assert_eq!(ids(data, 1), [first]);
        assert_eq!(ids(data, 2), [second]);
        let later = SystemTime::now() + 4 * DAY;
        let removal = remove_expired(data, retention, later).unwrap();
        assert_eq!(removal.removed, 2);
        assert!(ids(data, 1).is_empty() && ids(data, 2).is_empty());
        assert_eq!(
            std::fs::read_dir(data.join("imports"))
                .unwrap()
                .filter(|entry| entry.as_ref().unwrap().file_name() != ".lock")
                .count(),
            0
        );
    }

    #[test]
    fn the_removal_waits_while_another_command_holds_the_batches() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        stage(data, 1, "title,author\nOne,Ana\nTwo,Bia\n");
        let held = Batches::open(data, 1, false).unwrap();
        let later = SystemTime::now() + 40 * DAY;
        assert!(remove_expired(data, ImportRetention::default(), later).is_err());
        drop(held);
        assert_eq!(
            remove_expired(data, ImportRetention::default(), later)
                .unwrap()
                .removed,
            1
        );
    }

    #[test]
    fn an_interrupted_confirmation_stays_until_an_operator_acknowledges_it() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path();
        let id = stage(data, 1, "title,author\nOne,Ana\nTwo,Bia\n");
        let batches = Batches::open(data, 1, false).unwrap();
        let mut batch = batches.load(&id).unwrap();
        batch.state = elzevir_app::import::batches::BatchState::Confirming;
        batches.save(&batch).unwrap();
        drop(batches);
        let later = SystemTime::now() + 40 * DAY;
        assert_eq!(
            remove_expired(data, ImportRetention::default(), later),
            Ok(Removal::default())
        );
        assert_eq!(ids(data, 1), [id]);
    }
}
