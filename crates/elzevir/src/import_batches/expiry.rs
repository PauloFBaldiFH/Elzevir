// SPDX-License-Identifier: GPL-3.0-or-later
//! Every operator's staged batches that waited past their retention without activity
//! (docs/specs/catalog/import-recipe.md, Keeping preserved cells and lineage, point 10).
//!
//! The daily removal opens the batches under the same institution lock as cancellation,
//! so no command and no new review of a source set runs while it decides.

use std::path::Path;
use std::time::{Duration, SystemTime};

use cap_std::fs::Dir;

use super::{
    Batch, Batches, LOCK, MANIFEST, READER_LOCK, RECIPE, ROOT, State, VERSION, io_error, load_json,
    read_file, valid_id,
};
use crate::import_config::ImportRetention;

/// Seconds in one day of retention.
const DAY: u64 = 24 * 60 * 60;

/// What the removal found past its retention.
pub(crate) struct Expired {
    /// The batches to remove, by identity order.
    pub(crate) batches: Vec<Batch>,
    /// Source sets past their retention that a review is reading now.
    pub(crate) busy: usize,
}

impl Batches {
    /// Every operator's batches, for the daily removal; `None` when nothing was ever
    /// staged.
    pub(crate) fn open_all(data: &Path) -> Result<Option<Self>, String> {
        if !data.join(ROOT).exists() {
            return Ok(None);
        }
        Self::open_as(data, 0, false).map(Some)
    }

    /// The batches whose last activity is at least their retention before `now`. A
    /// batch whose confirmation was interrupted stays until an operator acknowledges it,
    /// and a manifest that cannot be read stays as it is.
    pub(crate) fn expired(
        &self,
        retention: ImportRetention,
        now: SystemTime,
    ) -> Result<Expired, String> {
        let mut found = Expired {
            batches: Vec::new(),
            busy: 0,
        };
        for entry in self.root.entries().map_err(io_error)? {
            let name = entry.map_err(io_error)?.file_name();
            let Some(id) = name.to_str().filter(|id| *id != LOCK && valid_id(id)) else {
                continue;
            };
            let dir = self.batch_dir(id)?;
            let Ok(batch) = self.load_any(&dir, id) else {
                continue;
            };
            let days = if batch.is_source_set() {
                retention.source_sets
            } else {
                retention.batches
            };
            if batch.state == State::Confirming || !past(last_activity(&dir)?, days, now) {
                continue;
            }
            if batch.is_source_set() && being_read(&dir)? {
                found.busy += 1;
                continue;
            }
            found.batches.push(batch);
        }
        found
            .batches
            .sort_unstable_by(|left, right| left.id.cmp(&right.id));
        Ok(found)
    }

    /// Any operator's batch of this institution.
    fn load_any(&self, dir: &Dir, id: &str) -> Result<Batch, String> {
        let batch: Batch = load_json(read_file(dir, MANIFEST)?)?;
        if batch.version != VERSION
            || batch.id != id
            || batch.institution != self.institution
            || batch.revision == 0
        {
            return Err("incompatible batch".into());
        }
        Ok(batch)
    }
}

/// When the batch's manifest or stored recipe was last written. Staging, a preview, an
/// edit and a confirmed page rewrite the manifest, and a rehearsal the stored recipe.
pub(super) fn last_activity(dir: &Dir) -> Result<SystemTime, String> {
    let written = |name: &str| -> Result<SystemTime, String> {
        Ok(dir
            .metadata(name)
            .and_then(|meta| meta.modified())
            .map_err(io_error)?
            .into_std())
    };
    let manifest = written(MANIFEST)?;
    if dir.try_exists(RECIPE).map_err(io_error)? {
        return Ok(manifest.max(written(RECIPE)?));
    }
    Ok(manifest)
}

/// The day the batch goes, from its last activity and retention.
pub(super) fn removal(activity: SystemTime, days: u16) -> SystemTime {
    activity + Duration::from_secs(DAY * u64::from(days))
}

fn past(activity: SystemTime, days: u16, now: SystemTime) -> bool {
    removal(activity, days) <= now
}

/// Whether a review holds the source set's reader lock now.
fn being_read(dir: &Dir) -> Result<bool, String> {
    if !dir.try_exists(READER_LOCK).map_err(io_error)? {
        return Ok(false);
    }
    // The lock is released at once: the institution lock keeps a new review out.
    Ok(read_file(dir, READER_LOCK)?.try_lock().is_err())
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use super::{DAY, past, removal};

    #[test]
    fn a_batch_goes_once_its_whole_retention_has_passed() {
        let activity = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 * DAY);
        assert_eq!(
            removal(activity, 30),
            activity + Duration::from_secs(30 * DAY)
        );
        assert!(!past(
            activity,
            30,
            activity + Duration::from_secs(30 * DAY - 1)
        ));
        assert!(past(activity, 30, activity + Duration::from_secs(30 * DAY)));
        assert!(past(activity, 1, activity + Duration::from_secs(2 * DAY)));
    }
}
