// SPDX-License-Identifier: GPL-3.0-or-later
//! The daily purge of what is past the period of the bin, for a library that turned it on
//! (docs/specs/catalog/record-bin.md, items 55 and 56). Koha: `cleanup_database.pl
//! --deleted-catalog`, from cron. The server tries ten minutes after it starts and then
//! every hour, and purges once per day; each deletion goes in a transaction of its own, so
//! the desk writes between them.

use std::sync::Arc;

use elzevir_app::bin_purge::{Kept, PastPurged, due, empty_all, empty_kept, purge_all};
use elzevir_app::catalog::{CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::catalog_settings::CatalogSettingsStore;
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::editing::Edit;
use elzevir_app::import::past::PastImportReader;
use elzevir_app::record_batches::RecordBatchReader;
use elzevir_app::record_bin::PurgeDeletion;
use elzevir_app::tasks::TaskEnd;
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Timestamp;
use jiff::civil::Date;

use crate::logging::{self, Event};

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

/// What the library asked of the purge.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Not to run, or it changed the choice less than a day ago.
    No,
    /// To purge what went to the bin up to this day.
    Until(Date),
    /// The choice could not be read.
    Unread,
}

/// What the library asks of the purge `now`.
pub(crate) fn asked(store: &ElzevirStore, now: Timestamp) -> Asked {
    let (Ok(settings), Ok(changes)) = (store.catalog_settings(), store.choice_changes()) else {
        return Asked::Unread;
    };
    due(&settings, &changes, now).map_or(Asked::No, Asked::Until)
}

/// Purges what is past the period `now`, when the library asked for it, until `stop` says
/// the server is closing.
fn purge(store: &ElzevirStore, now: Timestamp, stop: impl Fn() -> bool) -> Tried {
    let until = match asked(store, now) {
        Asked::Until(until) => until,
        Asked::No => return Tried::NotDue,
        Asked::Unread => return Tried::Failed,
    };
    let Ok(deletions) = store.past_deletions(until) else {
        return Tried::Failed;
    };
    let (Ok(batches), Ok(imports)) = (store.past_batches(until), store.kept_imports(until)) else {
        return Tried::Failed;
    };
    let kept: Vec<Kept> = (batches.into_iter().map(Kept::Batch))
        .chain(imports.into_iter().map(Kept::Import))
        .collect();
    let (mut purged, end) = purge_all(&deletions, usize::MAX, |deletion| {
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
    if end.is_err() {
        return Tried::Failed;
    }
    let write = |edit: Edit| {
        if stop() {
            return Err(());
        }
        let command = WriteCommand::Catalog(CatalogCommand::from(edit));
        match store.submit(command).map_err(|_| ())?.wait() {
            Ok(WriteOutput::Catalog(output)) => Ok(output),
            Ok(_) | Err(_) => Err(()),
        }
    };
    let (emptied, end) = empty_all(&kept, usize::MAX, |kept| {
        empty_kept(kept, now, write, || ())
    });
    purged.batches = emptied;
    match end {
        Ok(()) => Tried::Purged(purged),
        Err(()) => Tried::Failed,
    }
}

/// The day's purge, for the history of the tasks.
pub(crate) async fn purge_day(
    store: &Arc<ElzevirStore>,
    now: Timestamp,
    closing: tokio::sync::watch::Receiver<bool>,
    instance: &str,
) -> TaskEnd {
    let store = Arc::clone(store);
    let tried = tokio::task::spawn_blocking(move || purge(&store, now, || *closing.borrow())).await;
    match tried {
        // The choice changed since the server looked at it.
        Ok(Tried::NotDue) => TaskEnd::done(0),
        Ok(Tried::Purged(purged)) => {
            let counts = [purged.deletions, purged.needed, purged.batches]
                .map(|value| u64::try_from(value).unwrap_or(u64::MAX));
            logging::emit(instance, Event::BinPurged(Some(counts)));
            let [gone, needed, batches] = counts;
            TaskEnd::done(gone.saturating_add(batches)).leaving(needed)
        }
        Ok(Tried::Failed) | Err(_) => {
            logging::emit(instance, Event::BinPurged(None));
            TaskEnd::FAILED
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
    use jiff::tz::TimeZone;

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
    fn it_empties_the_batches_past_the_period_too() {
        use elzevir_app::record_batches::{RecordBatchCommand, RecordChange, SeenRecord};
        let dir = tempfile::tempdir().unwrap();
        let store = two_deletions(&dir);
        let path = dir.path().join("library.db");
        rusqlite::Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO works (id, title) VALUES (3, 'A third');
                 INSERT INTO instances (id, work_id, title) VALUES (3, 3, 'A third');",
            )
            .unwrap();
        let at = Timestamp::now();
        let batch = |command| {
            let command = CatalogCommand::Batch(Box::new(command));
            let done = store.submit(WriteCommand::Catalog(command)).unwrap().wait();
            match done {
                Ok(WriteOutput::Catalog(CatalogOutput::Batch(slice))) => slice,
                other => panic!("{other:?}"),
            }
        };
        let opened = batch(RecordBatchCommand::Open {
            asked: 1,
            change: RecordChange::ShownToPublic(false),
            at,
        });
        let changed = batch(RecordBatchCommand::Change {
            batch: opened.batch,
            records: vec![SeenRecord {
                id: 3,
                row_version: 1,
            }],
            last: true,
            at,
        });
        assert_eq!(changed.changed.len(), 1);
        choose(&store, CatalogChoice::BinDays(BinPeriod::from_days(1)));
        choose(&store, CatalogChoice::BinAutoPurge(true));
        let later = at + SignedDuration::from_hours(24 * 5);
        let Tried::Purged(purged) = purge(&store, later, || false) else {
            panic!("the purge did not run");
        };
        assert_eq!((purged.deletions, purged.batches), (2, 1));
        let view = store.record_batch(opened.batch).unwrap().unwrap();
        assert_eq!((view.changed, view.kept), (1, 0));
        assert!(view.emptied.is_some());
    }

    #[test]
    fn it_takes_what_an_import_kept_and_then_it_cannot_be_undone() {
        use elzevir_app::import::register::{ImportSource, ImportUndoRefusal, ImportWay};
        use elzevir_app::import::undoing::undo_import;
        use elzevir_app::import::{ImportOptions, import_marc21};
        use elzevir_app::staff::StaffId;
        use elzevir_marc::{Field, Limits, MarcReader, Record};
        let export: &[u8] =
            include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
        let dir = tempfile::tempdir().unwrap();
        let store = two_deletions(&dir);
        rusqlite::Connection::open(dir.path().join("library.db"))
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash) VALUES (1, 'ana', 'x');
                 INSERT INTO staff_permissions
                     VALUES (1, 'staff_interface'), (1, 'delete_records');",
            )
            .unwrap();
        let at = Timestamp::now();
        // One record without its Items, whose branch this library does not have.
        let mut reader = MarcReader::new(export, Limits::default());
        let mut record = Record::from_ref(&reader.next_record().unwrap().unwrap());
        record
            .fields
            .retain(|field| !matches!(field, Field::Data { tag, .. } if tag.as_bytes() == b"952"));
        let mut file = Vec::new();
        record.write_iso2709(&mut file).unwrap();
        let source = ImportSource::new(ImportWay::File, None, None);
        let numbered = store.open_import(None, source, at).unwrap();
        import_marc21(file.as_slice(), &numbered, &ImportOptions::default()).unwrap();
        let batch = numbered.close(1, at).unwrap().unwrap();
        choose(&store, CatalogChoice::BinDays(BinPeriod::from_days(1)));
        choose(&store, CatalogChoice::BinAutoPurge(true));
        let today = at.to_zoned(TimeZone::UTC).date();
        assert_eq!(store.kept_imports(today).unwrap(), [batch]);
        assert_eq!(store.kept_imports(today.yesterday().unwrap()).unwrap(), []);
        let later = at + SignedDuration::from_hours(24 * 5);
        let Tried::Purged(purged) = purge(&store, later, || false) else {
            panic!("the purge did not run");
        };
        assert_eq!(purged.batches, 1);
        assert_eq!(store.kept_imports(today).unwrap(), []);
        let view = store.past_import(batch, 1).unwrap().unwrap();
        assert!(!view.undoable() && view.line.emptied.is_some());
        assert_eq!(view.created, 1, "what it did is still told");
        let refused = undo_import(&store, StaffId(1), batch, later).unwrap_err();
        let kept_nothing = CatalogRefusal::ImportUndo(ImportUndoRefusal::NothingKept(batch));
        assert!(
            matches!(&refused, elzevir_app::editing::EditFailed::Refused(why) if *why == kept_nothing),
            "{refused:?}"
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
