// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing a batch of records by its number (docs/specs/catalog/record-batches.md, items 34
//! to 41), with fictitious records.

use elzevir_app::catalog::{CatalogOutput, InstanceChange, InstanceUpdate};
use elzevir_app::editing::{CatalogEditor, Edit};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_batches::{
    Action, BATCH_PAGE, BatchProperty, Obstacle, PropertyValue, RecordBatchCommand,
    RecordBatchReader, RecordBatchRefusal, RecordBatchUndone, RecordChange, SLICE, SeenRecord,
    undo_all,
};
use elzevir_domain::catalog::{BatchId, InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::{CLERK, Library, add_subject, at, publisher, refusal, topic};

impl Library {
    fn undo(&self, batch: BatchId) -> RecordBatchUndone {
        undo_all(&self.store, CLERK, batch, at(60)).unwrap()
    }

    fn undo_slice(
        &self,
        batch: BatchId,
    ) -> Result<CatalogOutput, elzevir_app::editing::EditFailed> {
        self.command(RecordBatchCommand::Undo { batch, at: at(60) })
    }

    /// The publisher of each Instance, by number.
    fn publishers(&self) -> Vec<String> {
        self.connection()
            .prepare("SELECT publisher FROM instances ORDER BY id")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    /// The headings of the subjects of the Works, one line a Work, in order.
    fn subjects(&self) -> Vec<String> {
        self.connection()
            .prepare(
                "SELECT coalesce((SELECT group_concat(s.heading, '; ' ORDER BY k.position)
                                  FROM work_subjects k JOIN subjects s ON s.id = k.subject_id
                                  WHERE k.work_id = w.id), '')
                 FROM works w ORDER BY w.id",
            )
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }
}

fn swap_subject(from: &str, to: &str) -> RecordChange {
    RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "subject").unwrap(),
        action: Box::new(Action::Swap {
            from: topic(from),
            to: topic(to),
        }),
    }
}

#[test]
fn five_hundred_records_go_back_by_the_number_of_the_batch() {
    let library = Library::with(500);
    let before = library.publishers();
    let done = library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    assert_ne!(library.publishers(), before);
    library
        .connection()
        .execute_batch(
            "CREATE TABLE seen_effects (kind TEXT, payload TEXT);
             CREATE TRIGGER copy_effects AFTER INSERT ON effect_outbox BEGIN
                 INSERT INTO seen_effects VALUES (new.kind, new.payload);
             END;",
        )
        .unwrap();
    let shown = library.store.undoing(done.batch).unwrap();
    assert_eq!((shown.back, shown.left.len()), (400, 0));

    let undone = library.undo(done.batch);
    assert_eq!((undone.back, undone.left), (400, 0));
    assert_eq!(library.publishers(), before);
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE row_version = 3"),
        400,
        "the version goes up again, so a form opened before is refused"
    );
    assert_eq!(
        library.count(
            "SELECT count(DISTINCT json_extract(payload, '$.instance')) FROM seen_effects
             WHERE kind = 'catalog.reindex_instance'"
        ),
        400
    );
    assert_eq!(
        library.count("SELECT count(*) FROM audit_log WHERE kind = 'catalog.undo_batch'"),
        i64::try_from(400_usize.div_ceil(SLICE)).unwrap()
    );
    let view = library.store.record_batch(done.batch).unwrap().unwrap();
    assert_eq!(view.undone, Some((at(60), "bia".to_owned())));
    assert_eq!((view.kept, view.back, view.changed), (0, 400, 400));

    // Once, and no more.
    assert_eq!(
        refusal(library.undo_slice(done.batch)),
        RecordBatchRefusal::Undone(done.batch)
    );
    assert_eq!(library.store.undoing(done.batch).unwrap().back, 0);
}

#[test]
fn what_someone_changed_since_stays_and_is_listed() {
    let library = Library::with(4);
    let done = library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    let after = library.seen("instances");
    let [first, second, third, _] = after.as_slice() else {
        panic!("four records");
    };
    // The property of the batch, by hand; another property; and a record that went.
    library.edit(*first, "Ed. Outra");
    library
        .store
        .apply(
            CLERK,
            Edit::Instance(InstanceUpdate {
                instance: InstanceId(second.id),
                row_version: second.row_version,
                changes: vec![InstanceChange::Extent(Some("256 p.".to_owned()))],
            }),
        )
        .unwrap();
    library
        .connection()
        .execute_batch(&format!(
            "PRAGMA foreign_keys = OFF; DELETE FROM instances WHERE id = {};",
            third.id
        ))
        .unwrap();

    let shown = library.store.undoing(done.batch).unwrap();
    let why = |left: &[elzevir_app::record_batches::LeftRecord]| -> Vec<(i64, Obstacle, bool)> {
        left.iter()
            .map(|left| (left.block.id, left.obstacle, left.title.is_some()))
            .collect()
    };
    let expected = [
        (first.id, Obstacle::ChangedMeanwhile, true),
        (third.id, Obstacle::Gone, false),
    ];
    assert_eq!(why(&shown.left), expected);
    let undone = library.undo(done.batch);
    assert_eq!((undone.back, undone.left), (shown.back, 2));
    assert_eq!(
        library.publishers(),
        ["Ed. Outra", "Ed. Atica", "Ed. Atica"]
    );
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE extent = '256 p.'"),
        1,
        "what the batch did not change is not touched"
    );
    let view = library.store.record_batch(done.batch).unwrap().unwrap();
    assert_eq!(why(&view.stayed), expected);
    assert!(view.left.is_empty() && view.partly.is_empty());
}

#[test]
fn of_two_batches_on_one_property_the_last_is_undone_first() {
    let library = Library::with(1);
    let one = library.change(&library.seen("works"), add_subject("Contos"));
    let two = library.change(&library.seen("works"), swap_subject("Contos", "Novelas"));
    let undone = library.undo(one.batch);
    assert_eq!((undone.back, undone.left), (0, 1), "the second one's stays");
    assert_eq!(library.subjects(), ["Novelas"]);
    library.undo(two.batch);
    assert_eq!(library.subjects(), ["Contos"]);
    let changes: Vec<Change> = library
        .store
        .history(
            EntityRef {
                entity: EntityKind::Work,
                id: 1,
            },
            10,
        )
        .unwrap()
        .into_iter()
        .map(|logged| entry(logged).change)
        .collect();
    assert_eq!(
        changes,
        [
            Change::BatchUndone(two.batch),
            Change::InBatch(two.batch),
            Change::InBatch(one.batch),
            Change::Created
        ],
        "an undoing that left the record is not in its History"
    );
    assert_eq!(
        library.count("SELECT row_version FROM instances"),
        4,
        "the Instance shows the subjects of its Work"
    );
}

#[test]
fn a_subject_that_went_since_comes_back_and_a_work_that_went_is_told() {
    let library = Library::with(3);
    library.change(&library.seen("works"), add_subject("Contos"));
    let done = library.change(&library.seen("works"), swap_subject("Contos", "Novelas"));
    library
        .connection()
        .execute("DELETE FROM subjects WHERE heading = 'Contos'", [])
        .unwrap();
    library.undo(done.batch);
    assert_eq!(library.subjects(), ["Contos"; 3]);
    let view = library.store.record_batch(done.batch).unwrap().unwrap();
    assert_eq!((view.back, view.partly.len()), (3, 0), "nothing is missing");

    let part_of = |action: fn(PropertyValue) -> Action| RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "partOf").unwrap(),
        action: Box::new(action(PropertyValue::Work(WorkId(3)))),
    };
    let first = [library.seen("works")[0]];
    library.change(&first, part_of(Action::Add));
    let first = [library.seen("works")[0]];
    let done = library.change(&first, part_of(Action::Remove));
    assert_eq!(done.changed, 1);
    library
        .connection()
        .execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM works WHERE id = 3;")
        .unwrap();
    library.undo(done.batch);
    let view = library.store.record_batch(done.batch).unwrap().unwrap();
    let partly: Vec<_> = view
        .partly
        .iter()
        .map(|left| (left.block.id, left.obstacle))
        .collect();
    assert_eq!((view.back, partly), (1, vec![(1, Obstacle::Partly)]));
}

#[test]
fn a_title_goes_back_with_the_word_it_starts_at() {
    let library = Library::with(1);
    library
        .connection()
        .execute_batch(
            "UPDATE works SET title = 'A casa', nonsort = 2, sort_key = 'casa';
             UPDATE instances SET title = 'A casa', nonsort = 2;",
        )
        .unwrap();
    let change = RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "title").unwrap(),
        action: Box::new(Action::ReplaceText {
            find: "A casa".to_owned(),
            with: "Uma rua".to_owned(),
            whole: true,
        }),
    };
    let done = library.change(&library.seen("works"), change);
    assert_eq!(
        library.count("SELECT count(*) FROM works WHERE title = 'Uma rua'"),
        1
    );
    library.undo(done.batch);
    assert_eq!(
        library.count("SELECT count(*) FROM works WHERE title = 'A casa' AND nonsort = 2"),
        1
    );
}

#[test]
fn an_undoing_stopped_midway_goes_on_and_a_batch_being_undone_takes_no_slice() {
    let library = Library::with(SLICE + 20);
    let seen = library.seen("instances");
    // The batch itself stops after its first slices: nothing ends it.
    let Ok(CatalogOutput::Batch(opened)) = library.command(RecordBatchCommand::Open {
        asked: 70,
        change: publisher("Ed. ", "Editora "),
        at: at(0),
    }) else {
        panic!("no batch");
    };
    let slice = |records: &[SeenRecord]| {
        library.command(RecordBatchCommand::Change {
            batch: opened.batch,
            records: records.to_vec(),
            last: false,
            at: at(1),
        })
    };
    let (first, second) = seen.split_at(SLICE);
    slice(first).unwrap();
    let (some, rest) = second.split_at(10);
    slice(some).unwrap();

    let Ok(CatalogOutput::Batch(undone)) = library.undo_slice(opened.batch) else {
        panic!("no undoing");
    };
    assert_eq!((undone.changed.len(), undone.finished), (SLICE, false));
    assert_eq!(
        refusal(slice(rest)),
        RecordBatchRefusal::Ended(opened.batch),
        "nothing is changed under a number that is being undone"
    );
    let rest = library.undo(opened.batch);
    assert_eq!((rest.back, rest.left), (10, 0), "only what was missing");
    assert!(
        library
            .publishers()
            .iter()
            .all(|publisher| publisher.starts_with("Ed. "))
    );
}

#[test]
fn a_batch_that_changed_nothing_and_a_number_of_another_kind_have_nothing_to_undo() {
    let library = Library::with(1);
    let done = library.change(&library.seen("instances"), publisher("Nada", "Tudo"));
    assert_eq!(
        refusal(library.undo_slice(done.batch)),
        RecordBatchRefusal::NothingKept(done.batch)
    );
    assert_eq!(
        refusal(library.undo_slice(BatchId(77))),
        RecordBatchRefusal::Unknown(BatchId(77))
    );
}

#[test]
fn the_list_has_every_batch_the_newest_first() {
    let library = Library::with(1);
    let hide = |shown| RecordChange::ShownToPublic(shown);
    let first = library.change(&library.seen("instances"), hide(false));
    for number in 0..BATCH_PAGE {
        library.change(&library.seen("instances"), hide(number % 2 == 0));
    }
    library.undo(BatchId(first.batch.0 + i64::try_from(BATCH_PAGE).unwrap()));
    let (page, total) = library.store.record_batches(1).unwrap();
    assert_eq!((page.len(), total), (BATCH_PAGE, BATCH_PAGE + 1));
    assert!(page[0].undone && page[0].finished && !page[1].undone);
    assert_eq!((page[0].author.as_str(), page[0].changed), ("bia", 1));
    let (rest, _) = library.store.record_batches(2).unwrap();
    assert_eq!(rest.len(), 1);
    assert_eq!(rest[0].batch, first.batch);
    assert_eq!(rest[0].change, hide(false));
    // What a property never had is given back too.
    let place = RecordChange::Property {
        property: BatchProperty::new(EntityKind::Instance, "provisionActivity.place").unwrap(),
        action: Box::new(Action::Add(PropertyValue::Text("Recife".to_owned()))),
    };
    let done = library.change(&library.seen("instances"), place);
    library.undo(done.batch);
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE place IS NULL"),
        1
    );
}
