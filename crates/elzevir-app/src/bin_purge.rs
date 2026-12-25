// SPDX-License-Identifier: GPL-3.0-or-later
//! Deleting for good what is past the period of the bin, by hand or by itself
//! (docs/specs/catalog/record-bin.md, items 52 to 56). Each deletion goes in a transaction
//! of its own, `catalog.purge_deletion`, so the writer's queue is never held for all of them
//! and one that cannot go keeps only itself.

use elzevir_domain::catalog::BatchId;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use crate::bin_listing::BinCounts;
use crate::catalog::CatalogOutput;
use crate::catalog_settings::{CatalogSettings, LoggedCatalogChoice};
use crate::editing::Edit;
use crate::import::register::{ImportCommand, ImportStep};
use crate::record_batches::RecordBatchCommand;
use crate::record_bin::{PurgeRefusal, Purged};

/// How many deletions one request of the screen takes; the rest waits for the next one.
pub const DELETIONS_PER_REQUEST: usize = 100;

/// How long after a change of the choices the automatic purge waits, to leave time to undo it
/// (item 55).
const GRACE: SignedDuration = SignedDuration::from_hours(24);

/// Until which day the automatic purge takes deletions `now`; `None` when it has nothing to
/// do: the library did not turn it on, keeps for ever, or changed a choice of the bin less
/// than a day ago, or nobody knows when. `changes` comes oldest first.
#[must_use]
pub fn due(
    settings: &CatalogSettings,
    changes: &[LoggedCatalogChoice],
    now: Timestamp,
) -> Option<Date> {
    if !settings.bin_auto_purge {
        return None;
    }
    if let Some(last) = changes.last() {
        let at: Timestamp = last.at.as_deref()?.parse().ok()?;
        if now.duration_since(at) < GRACE {
            return None;
        }
    }
    settings
        .bin_period_in_force()
        .past_until(now.to_zoned(TimeZone::UTC).date())
}

/// What a purge of several deletions did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PastPurged {
    /// How many deletions went.
    pub deletions: usize,
    /// How many blocks of each kind went.
    pub blocks: BinCounts,
    /// How many deletions stayed because another one needs them (item 43).
    pub needed: usize,
    /// How many batches of changes and imports were emptied (docs/specs/catalog/
    /// record-batches.md, item 49; undoing-an-import.md, item 38).
    pub batches: usize,
}

/// Purges up to `most` of `deletions`, the oldest first, with `purge`. One that is gone
/// meanwhile was restored or purged by someone else, and one that is needed stays; neither
/// counts for `most`. The first failure of `purge` that is not a refusal stops it, and comes
/// with what went before it, which is gone.
pub fn purge_all<E>(
    deletions: &[i64],
    most: usize,
    mut purge: impl FnMut(i64) -> Result<Result<Purged, PurgeRefusal>, E>,
) -> (PastPurged, Result<(), E>) {
    let mut done = PastPurged::default();
    for deletion in deletions {
        if done.deletions >= most {
            break;
        }
        match purge(*deletion) {
            Ok(Ok(purged)) => {
                done.deletions += 1;
                for block in &purged.blocks {
                    done.blocks.add(block.entity);
                }
            }
            Ok(Err(PurgeRefusal::Needed(_))) => done.needed += 1,
            Ok(Err(PurgeRefusal::DeletionGone(_))) => {}
            Err(error) => return (done, Err(error)),
        }
    }
    (done, Ok(()))
}

/// What keeps, past the deletion of a record, how it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// A change of many records.
    Batch(BatchId),
    /// An import.
    Import(BatchId),
}

impl Kept {
    /// The next slice of its emptying.
    #[must_use]
    pub fn slice(self, at: Timestamp) -> Edit {
        match self {
            Self::Batch(batch) => Edit::Batch(Box::new(RecordBatchCommand::Empty { batch, at })),
            Self::Import(batch) => Edit::Import(ImportCommand::Empty { batch, at }),
        }
    }
}

/// Takes away everything `kept` keeps, slice by slice, each written by `write`.
///
/// # Errors
/// The first error of `write`, or `other()` when the writer answers another thing; what went
/// before it stays gone.
pub fn empty_kept<E>(
    kept: Kept,
    at: Timestamp,
    mut write: impl FnMut(Edit) -> Result<CatalogOutput, E>,
    other: impl Fn() -> E,
) -> Result<(), E> {
    loop {
        let finished = match write(kept.slice(at))? {
            CatalogOutput::Batch(slice) => slice.finished,
            CatalogOutput::Import(ImportStep::Emptied { finished }) => finished,
            _ => return Err(other()),
        };
        if finished {
            return Ok(());
        }
    }
}

/// How many batches one request of the screen empties; the rest waits for the next one.
pub const BATCHES_PER_REQUEST: usize = 20;

/// Empties up to `most` of `batches`, in their order, with `empty`
/// (docs/specs/catalog/record-batches.md, items 47 to 49; undoing-an-import.md, items 36 to
/// 38): how many went, and the first failure, which stops it.
pub fn empty_all<E>(
    batches: &[Kept],
    most: usize,
    mut empty: impl FnMut(Kept) -> Result<(), E>,
) -> (usize, Result<(), E>) {
    for (done, batch) in batches.iter().take(most).enumerate() {
        if let Err(error) = empty(*batch) {
            return (done, Err(error));
        }
    }
    (batches.len().min(most), Ok(()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog_settings::CatalogChoice;
    use elzevir_domain::bin_period::BinPeriod;
    use elzevir_domain::catalog::InstanceId;
    use elzevir_domain::statement::{EntityKind, EntityRef};
    use jiff::civil::date;

    fn on(days: u32) -> CatalogSettings {
        CatalogSettings {
            bin_period: BinPeriod::from_days(days),
            bin_auto_purge: true,
            ..CatalogSettings::default()
        }
    }

    fn changed(at: Option<&str>) -> LoggedCatalogChoice {
        LoggedCatalogChoice {
            at: at.map(str::to_owned),
            actor: None,
            choice: CatalogChoice::BinAutoPurge(true),
        }
    }

    #[test]
    fn it_purges_only_what_the_library_asked_for_and_a_day_after_it_asked() {
        let now: Timestamp = "2026-12-22T10:00:00Z".parse().unwrap();
        let before = [changed(Some("2026-12-21T10:00:00Z"))];
        assert_eq!(due(&on(30), &before, now), Some(date(2026, 11, 21)));
        assert_eq!(due(&on(0), &before, now), None);
        let off = CatalogSettings {
            bin_auto_purge: false,
            ..on(30)
        };
        assert_eq!(due(&off, &before, now), None);
        for at in [Some("2026-12-21T10:00:01Z"), Some("yesterday"), None] {
            assert_eq!(due(&on(30), &[changed(at)], now), None, "{at:?}");
        }
        // What counts is the last change.
        let again = [before[0].clone(), changed(Some("2026-12-22T09:00:00Z"))];
        assert_eq!(due(&on(30), &again, now), None);
    }

    #[test]
    fn one_that_is_needed_stays_and_the_others_go() {
        let hub = EntityRef {
            entity: EntityKind::Hub,
            id: 1,
        };
        let purge = |deletion| match deletion {
            1 => Ok(Err(PurgeRefusal::Needed(Vec::new()))),
            2 => Ok(Err(PurgeRefusal::DeletionGone(2))),
            9 => Err("disk"),
            _ => Ok(Ok(Purged {
                blocks: vec![hub],
                records: vec![InstanceId(7)],
            })),
        };
        let (done, end) = purge_all(&[1, 2, 3, 4], 10, purge);
        assert_eq!((done.deletions, done.needed, end), (2, 1, Ok(())));
        assert_eq!(done.blocks.of(EntityKind::Hub), 2);
        // It stops at the limit, which what stays does not use up.
        let (done, end) = purge_all(&[1, 2, 3, 4, 9], 2, purge);
        assert_eq!((done.deletions, end), (2, Ok(())));
        // What went before a failure is told with it.
        let (done, end) = purge_all(&[3, 9, 4], 10, purge);
        assert_eq!((done.deletions, end), (1, Err("disk")));
    }
}
