// SPDX-License-Identifier: GPL-3.0-or-later
//! What a batch keeps for its undoing goes once the period of the bin is over
//! (docs/specs/catalog/record-batches.md, items 47 to 50), with fictitious records.

use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::record_batches::{
    EMPTIED_AT_ONCE, RecordBatchCommand, RecordBatchReader, RecordBatchRefusal, empty_batch,
    undo_all,
};
use elzevir_domain::catalog::BatchId;
use jiff::civil::date;

use super::{CLERK, Library, at, publisher, refusal};

/// The images the batches keep.
const KEPT: &str = "SELECT count(*) FROM record_batch_rows WHERE before IS NOT NULL";

impl Library {
    /// Empties `batch`, and says in how many transactions.
    fn empty(&self, batch: BatchId) -> usize {
        let mut slices = 0;
        empty_batch(batch, at(90), |command| {
            slices += 1;
            match self.command(command)? {
                elzevir_app::catalog::CatalogOutput::Batch(slice) => Ok(slice),
                other => panic!("{other:?}"),
            }
        })
        .map_err(|error: elzevir_app::editing::EditFailed| error)
        .unwrap();
        slices
    }
}

#[test]
fn a_batch_past_the_period_is_emptied_and_keeps_what_it_says() {
    // Four in five change: more than one transaction of the emptying.
    let library = Library::with(EMPTIED_AT_ONCE * 5 / 4 + 5);
    let done = library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    let batch = done.batch;
    // It began on 21 September 2026, in UTC.
    let day = at(0).to_zoned(jiff::tz::TimeZone::UTC).date();
    assert_eq!(day, date(2026, 9, 21));
    let past = |until| library.store.past_batches(until).unwrap();
    assert_eq!(past(day.yesterday().unwrap()), []);
    assert_eq!(past(day), [batch]);

    assert_eq!(library.empty(batch), 2);
    assert_eq!(library.count(KEPT), 0);
    assert_eq!(past(day), []);
    let view = library.store.record_batch(batch).unwrap().unwrap();
    assert_eq!(view.changed, done.changed);
    assert_eq!((view.kept, view.emptied), (0, Some(at(90))));
    assert_eq!(library.store.undoing(batch).unwrap().back, 0);
    assert_eq!(
        refusal(library.command(RecordBatchCommand::Undo { batch, at: at(100) })),
        RecordBatchRefusal::NothingKept(batch)
    );
}

#[test]
fn a_batch_half_emptied_is_not_undone_in_part() {
    let library = Library::with(EMPTIED_AT_ONCE * 5 / 4 + 5);
    let batch = library
        .change(&library.seen("instances"), publisher("Atica", "Ática"))
        .batch;
    library
        .command(RecordBatchCommand::Empty { batch, at: at(90) })
        .unwrap();
    assert!(library.count(KEPT) > 0);
    // It is still listed, so that the rest goes too.
    let day = at(0).to_zoned(jiff::tz::TimeZone::UTC).date();
    assert_eq!(library.store.past_batches(day).unwrap(), [batch]);
    assert_eq!(library.store.record_batch(batch).unwrap().unwrap().kept, 0);
    assert_eq!(
        refusal(library.command(RecordBatchCommand::Undo { batch, at: at(100) })),
        RecordBatchRefusal::NothingKept(batch)
    );
    assert_eq!(library.empty(batch), 1);
    assert_eq!(library.count(KEPT), 0);
}

#[test]
fn an_undone_batch_says_the_same_once_emptied() {
    let library = Library::with(5);
    let batch = library
        .change(&library.seen("instances"), publisher("Atica", "Ática"))
        .batch;
    undo_all(&library.store, CLERK, batch, at(60)).unwrap();
    let before = library.store.record_batch(batch).unwrap().unwrap();
    library.empty(batch);
    let after = library.store.record_batch(batch).unwrap().unwrap();
    assert_eq!((after.back, &after.undone), (4, &before.undone));
    let unknown = BatchId(99);
    let command = RecordBatchCommand::Empty {
        batch: unknown,
        at: at(90),
    };
    assert_eq!(
        refusal(library.store.apply(CLERK, Edit::Batch(Box::new(command)))),
        RecordBatchRefusal::Unknown(unknown)
    );
}
