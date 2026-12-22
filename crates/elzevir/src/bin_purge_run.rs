// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily purge of what is past the period of the bin, for a library that turned it on
//! (docs/specs/catalog/record-bin.md, items 55 and 56). Koha: `cleanup_database.pl
//! --deleted-catalog`, from cron. The server tries ten minutes after it starts and then
//! every hour, and purges once per day; each deletion goes in a transaction of its own, so
//! the desk writes between them.

use std::sync::Arc;
use std::time::Duration;

use elzevir_app::bin_purge::{PastPurged, due, purge_all};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::catalog_settings::CatalogSettingsStore;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::record_bin::PurgeDeletion;
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::logging::{self, Event};

/// How long after the start the first try waits.
const FIRST: Duration = Duration::from_mins(10);
/// How long between tries.
const EVERY: Duration = Duration::from_hours(1);

/// What one try did.
#[derive(Debug, PartialEq, Eq)]
enum Tried {
    /// The library did not ask for it, or changed the choice less than a day ago.
    NotDue,
    /// The day's purge ran to the end.
    Purged(PastPurged),
    /// It could not read or write; what went before is gone.
    Failed,
}

/// Purges what is past the period `now`, when the library asked for it, until `stop` says
/// the server is closing.
fn purge(store: &ElzevirStore, now: Timestamp, stop: impl Fn() -> bool) -> Tried {
    let read = || {
        let settings = store.catalog_settings().ok()?;
        let changes = store.choice_changes().ok()?;
        Some(due(&settings, &changes, now))
    };
    let until = match read() {
        Some(Some(until)) => until,
        Some(None) => return Tried::NotDue,
        None => return Tried::Failed,
    };
    let Ok(deletions) = store.past_deletions(until) else {
        return Tried::Failed;
    };
    let (purged, end) = purge_all(&deletions, usize::MAX, |deletion| {
        if stop() {
            return Err(());
        }
        let command = CatalogCommand::PurgeDeletion(PurgeDeletion { deletion });
        let pending = store
            .submit(WriteCommand::Catalog(command))
            .map_err(|_| ())?;
        match pending.wait() {
            Ok(WriteOutput::Catalog(CatalogOutput::Purged(purged))) => Ok(Ok(purged)),
            Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Purge(refusal)))) => {
                Ok(Err(refusal))
            }
            Ok(_) | Err(_) => Err(()),
        }
    });
    match end {
        Ok(()) => Tried::Purged(purged),
        Err(()) => Tried::Failed,
    }
}

/// Tries the purge ten minutes after the start and then every hour until `shutdown` turns
/// true; once a day's purge ran, the day's later tries do nothing.
pub(crate) async fn run(
    store: Arc<ElzevirStore>,
    instance: String,
    mut shutdown: tokio::sync::watch::Receiver<bool>,
) {
    let mut wait = FIRST;
    let mut done = None;
    loop {
        tokio::select! {
            () = tokio::time::sleep(wait) => {}
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    return;
                }
            }
        }
        wait = EVERY;
        let now = Timestamp::now();
        // The day in UTC, as the bin counts its period.
        let today = now.to_zoned(TimeZone::UTC).date();
        if done == Some(today) {
            continue;
        }
        let (store, closing) = (Arc::clone(&store), shutdown.clone());
        let tried =
            tokio::task::spawn_blocking(move || purge(&store, now, || *closing.borrow())).await;
        match tried {
            Ok(Tried::NotDue) => {}
            Ok(Tried::Purged(purged)) => {
                done = Some(today);
                let counts = [purged.deletions, purged.needed]
                    .map(|value| u64::try_from(value).unwrap_or(u64::MAX));
                logging::emit(&instance, Event::BinPurged(Some(counts)));
            }
            Ok(Tried::Failed) | Err(_) => logging::emit(&instance, Event::BinPurged(None)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::block_deletion::{BlockDeletion, EmptiedAbove};
    use elzevir_app::catalog_settings::{CatalogChoice, CatalogSettingsCommand};
    use elzevir_domain::bin_period::BinPeriod;
    use elzevir_domain::statement::{EntityKind, EntityRef};
    use jiff::SignedDuration;

    fn submit(store: &ElzevirStore, command: WriteCommand) {
        store.submit(command).unwrap().wait().unwrap();
    }

    /// A store with two fictional records, each deleted on its own.
    fn two_deletions(dir: &tempfile::TempDir) -> ElzevirStore {
        let path = dir.path().join("library.db");
        let store = ElzevirStore::open(
            &path,
            &elzevir_store::StoreConfig::default(),
            elzevir_store::ElzevirHandler,
        )
        .unwrap();
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO works (id, title) VALUES (1, 'A fictional novel'), (2, 'Another');
                 INSERT INTO instances (id, work_id, title)
                     VALUES (1, 1, 'A fictional novel'), (2, 2, 'Another');",
            )
            .unwrap();
        for id in [1, 2] {
            let block = EntityRef {
                entity: EntityKind::Instance,
                id,
            };
            let read = store.deletion_preview(block).unwrap().unwrap().read;
            submit(
                &store,
                WriteCommand::Catalog(CatalogCommand::DeleteBlock(BlockDeletion {
                    block,
                    read,
                    with_items: false,
                    emptied: Some(EmptiedAbove::Work),
                })),
            );
        }
        store
    }

    fn choose(store: &ElzevirStore, choice: CatalogChoice) {
        let row_version = store.catalog_settings().unwrap().row_version;
        submit(
            store,
            WriteCommand::CatalogSettings(CatalogSettingsCommand::Choose {
                choice,
                row_version,
            }),
        );
    }

    #[test]
    fn it_runs_only_when_asked_and_a_day_after() {
        let dir = tempfile::tempdir().unwrap();
        let store = two_deletions(&dir);
        let later = Timestamp::now() + SignedDuration::from_hours(24 * 5);
        choose(&store, CatalogChoice::BinDays(BinPeriod::from_days(1)));
        assert_eq!(purge(&store, later, || false), Tried::NotDue);
        choose(&store, CatalogChoice::BinAutoPurge(true));
        assert_eq!(
            purge(&store, Timestamp::now(), || false),
            Tried::NotDue,
            "changed a moment ago"
        );
        // The server is closing: what is left waits for the next run.
        let asked = std::cell::Cell::new(0);
        let closing = || {
            asked.set(asked.get() + 1);
            asked.get() > 1
        };
        assert_eq!(purge(&store, later, closing), Tried::Failed);
        let Tried::Purged(purged) = purge(&store, later, || false) else {
            panic!("the second deletion was left");
        };
        assert_eq!((purged.deletions, purged.needed), (1, 0));
        assert_eq!(purged.blocks.of(EntityKind::Instance), 1);
        assert_eq!(
            purge(&store, later, || false),
            Tried::Purged(PastPurged::default())
        );
    }
}
