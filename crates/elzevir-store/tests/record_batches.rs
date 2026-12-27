// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing one property in many records at once (docs/specs/catalog/record-batches.md;
//! evolution roadmap item W3-05), with fictitious records.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

mod batch_emptying;
mod batch_undoing;
mod change_templates;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, InstanceChange, InstanceUpdate, NewInstance,
    NewRecord, NewSubject, RecordItems,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::entity_image::EntityImage;
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::record_batches::{
    Action, BatchProperty, ChangeRefusal, MAX_RECORDS, Obstacle, PREVIEW_ROWS, PreviewFailed,
    PropertyValue, RecordBatchCommand, RecordBatchDone, RecordBatchReader, RecordBatchRefusal,
    RecordChange, SLICE, SeenRecord, change_all, preview,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BatchId, InstanceId, SubjectKind, WorkId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use rusqlite::Connection;

const CLERK: StaffId = StaffId(1);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_790_000_000 + second).unwrap()
}

/// The publisher `from` becomes `to`, where it is written.
fn publisher(from: &str, to: &str) -> RecordChange {
    RecordChange::Property {
        property: BatchProperty::new(EntityKind::Instance, "provisionActivity.agent").unwrap(),
        action: Box::new(Action::ReplaceText {
            find: from.to_owned(),
            with: to.to_owned(),
            whole: false,
        }),
    }
}

fn topic(heading: &str) -> PropertyValue {
    PropertyValue::Subject(NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    })
}

fn add_subject(heading: &str) -> RecordChange {
    RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "subject").unwrap(),
        action: Box::new(Action::Add(topic(heading))),
    }
}

impl Library {
    /// `count` records, each a Work with one Instance published by "Ed. Atica"; every fifth
    /// one is already by "Ed. Ática".
    fn with(count: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let create = |login: &str| {
            WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: "hash".to_owned(),
                // Who may change the catalog's rules is above one of them (quality-rules.md,
                // item 37).
                permissions: Permission::ALL
                    .into_iter()
                    .filter(|permission| *permission != Permission::CatalogPolicy)
                    .collect(),
            })
        };
        store.submit(create("bia")).unwrap().wait().unwrap();
        let pending: Vec<_> = (1..=count)
            .map(|number| {
                store
                    .submit_waiting(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
                        record(number),
                    ))))
                    .unwrap()
            })
            .collect();
        for pending in pending {
            pending.wait().unwrap();
        }
        Self { dir, store }
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    /// Every record of `table`, as a screen reads it.
    fn seen(&self, table: &str) -> Vec<SeenRecord> {
        self.connection()
            .prepare(&format!("SELECT id, row_version FROM {table} ORDER BY id"))
            .unwrap()
            .query_map([], |row| {
                Ok(SeenRecord {
                    id: row.get(0)?,
                    row_version: row.get(1)?,
                })
            })
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    }

    fn change(&self, records: &[SeenRecord], change: RecordChange) -> RecordBatchDone {
        change_all(&self.store, CLERK, records, change, at(0)).unwrap()
    }

    fn command(&self, command: RecordBatchCommand) -> Result<CatalogOutput, EditFailed> {
        self.store.apply(CLERK, Edit::Batch(Box::new(command)))
    }

    /// Someone corrects the publisher of one Instance in the record form.
    fn edit(&self, record: SeenRecord, publisher: &str) {
        self.store
            .apply(
                CLERK,
                Edit::Instance(InstanceUpdate {
                    instance: InstanceId(record.id),
                    row_version: record.row_version,
                    changes: vec![InstanceChange::Publisher(Some(publisher.to_owned()))],
                }),
            )
            .unwrap();
    }
}

fn record(number: usize) -> NewRecord {
    let title = format!("Título fictício {number:05}");
    NewRecord {
        work_title: title.clone(),
        work_description: Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: vec!["por".to_owned()],
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title,
            publisher: Some(
                if number.is_multiple_of(5) {
                    "Ed. Ática"
                } else {
                    "Ed. Atica"
                }
                .to_owned(),
            ),
            ..NewInstance::default()
        },
    }
}

fn refusal(answer: Result<CatalogOutput, EditFailed>) -> RecordBatchRefusal {
    match answer.unwrap_err() {
        EditFailed::Refused(CatalogRefusal::Batch(refusal)) => refusal,
        other => panic!("expected a refusal of the batch, got {other:?}"),
    }
}

#[test]
fn a_property_changes_in_500_instances_with_the_version_and_the_index_of_each() {
    let library = Library::with(500);
    let seen = library.seen("instances");
    let before = library.count("SELECT max(seq) FROM audit_log");
    let done = library.change(&seen, publisher("Atica", "Ática"));
    assert_eq!((done.changed, done.right, done.left.len()), (400, 100, 0));
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE publisher = 'Ed. Ática'"),
        500
    );
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE row_version = 2"),
        400,
        "the ones already right keep their version"
    );
    assert_eq!(
        library.count(&format!(
            "SELECT count(DISTINCT json_extract(l.value, '$.id'))
             FROM audit_log a, json_each(a.command, '$.Catalog.Batch.Change.records') l
             WHERE a.seq > {before}"
        )),
        500,
        "the log names every record it was given"
    );
    let slices = i64::try_from(500_usize.div_ceil(SLICE)).unwrap();
    assert_eq!(
        library.count(&format!(
            "SELECT count(*) FROM audit_log WHERE seq > {before} AND kind = 'catalog.change_batch'"
        )),
        slices
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM operation_batches
             WHERE domain = 'records' AND asked = 500 AND changed = 400
               AND finished_at IS NOT NULL AND author_id = 1 AND undone_at IS NULL"
        ),
        1
    );
}

#[test]
fn every_instance_changed_is_reindexed() {
    let library = Library::with(12);
    let connection = library.connection();
    // The indexer takes the effects away as it works: keep a copy of each.
    connection
        .execute_batch(
            "CREATE TABLE seen_effects (kind TEXT, payload TEXT);
             CREATE TRIGGER copy_effects AFTER INSERT ON effect_outbox BEGIN
                 INSERT INTO seen_effects VALUES (new.kind, new.payload);
             END;",
        )
        .unwrap();
    library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    let reindexed = "SELECT count(DISTINCT json_extract(payload, '$.instance'))
                     FROM seen_effects WHERE kind = 'catalog.reindex_instance'";
    assert_eq!(library.count(reindexed), 10);
    // A change of the Works reaches the Instances, which show them.
    library.change(&library.seen("works"), add_subject("Contos"));
    assert_eq!(library.count(reindexed), 12);
    assert_eq!(
        library.count("SELECT count(*) FROM works WHERE row_version = 2"),
        12
    );
    assert_eq!(
        library.count("SELECT sum(row_version) FROM instances"),
        10 * 3 + 2 * 2
    );
    assert_eq!(
        library.count("SELECT count(DISTINCT subject_id) FROM work_subjects"),
        1,
        "one subject for all"
    );
}

#[test]
fn a_record_changed_meanwhile_is_left_and_the_others_change() {
    let library = Library::with(10);
    let seen = library.seen("instances");
    let edited = *seen.first().unwrap();
    library.edit(edited, "Ed. Outra");
    let done = library.change(&seen, publisher("Atica", "Ática"));
    let block = EntityRef {
        entity: EntityKind::Instance,
        id: edited.id,
    };
    assert_eq!(done.left, [(block, Obstacle::ChangedMeanwhile)]);
    assert_eq!((done.changed, done.right), (7, 2));
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE publisher = 'Ed. Outra'"),
        1,
        "what the other person wrote stays"
    );
    assert_eq!(
        library.count(&format!(
            "SELECT count(*) FROM record_batch_rows WHERE batch_id = {} AND entity_id = {}
             AND state = 3 AND obstacle = 'changed_meanwhile' AND before IS NULL",
            done.batch.0, edited.id
        )),
        1
    );
}

#[test]
fn two_batches_on_the_same_records_end_in_a_conflict_that_is_listed_and_not_in_a_loss() {
    let library = Library::with(300);
    let seen = library.seen("instances");
    let (first, second) = std::thread::scope(|scope| {
        let one = scope.spawn(|| library.change(&seen, publisher("Ed. ", "Editora ")));
        let other = scope.spawn(|| library.change(&seen, publisher("Ed. ", "Edições ")));
        (one.join().unwrap(), other.join().unwrap())
    });
    assert_ne!(first.batch, second.batch);
    assert_eq!(
        first.changed + second.changed,
        300,
        "each record has the change of one of them"
    );
    for (done, text) in [(&first, "Editora %"), (&second, "Edições %")] {
        assert_eq!(done.changed + done.left.len(), 300);
        assert!(
            done.left
                .iter()
                .all(|(_, why)| *why == Obstacle::ChangedMeanwhile)
        );
        assert_eq!(
            library.count(&format!(
                "SELECT count(*) FROM instances WHERE publisher LIKE '{text}'"
            )),
            i64::try_from(done.changed).unwrap()
        );
    }
    assert_eq!(
        library.count("SELECT count(*) FROM instances WHERE row_version = 2"),
        300
    );
}

#[test]
fn a_record_deleted_meanwhile_and_one_with_another_value_are_listed() {
    let library = Library::with(3);
    let mut seen = library.seen("instances");
    seen.push(SeenRecord {
        id: 999,
        row_version: 1,
    });
    let place = BatchProperty::new(EntityKind::Instance, "provisionActivity.place").unwrap();
    let fill = |place_name: &str| RecordChange::Property {
        property: place,
        action: Box::new(Action::Add(PropertyValue::Text(place_name.to_owned()))),
    };
    let done = library.change(&seen, fill("São Paulo"));
    assert_eq!(done.changed, 3);
    let left: Vec<_> = done
        .left
        .iter()
        .map(|(block, why)| (block.id, *why))
        .collect();
    assert_eq!(left, [(999, Obstacle::Gone)]);
    let done = library.change(&library.seen("instances"), fill("Recife"));
    assert_eq!(done.changed, 0);
    assert!(
        done.left
            .iter()
            .all(|(_, why)| *why == Obstacle::HasAnother)
    );
    assert_eq!(done.left.len(), 3);
}

#[test]
fn what_is_kept_of_a_record_is_the_property_before_and_after() {
    let library = Library::with(1);
    let done = library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    let (before, after): (String, String) = library
        .connection()
        .query_row(
            "SELECT before, after FROM record_batch_rows WHERE batch_id = ?1 AND state = 0",
            [done.batch.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    let publisher = |text: &str| match EntityImage::decode(text).unwrap() {
        EntityImage::Instance(image) => (image.publisher, image.row_version),
        other => panic!("another kind: {other:?}"),
    };
    assert_eq!(publisher(&before), (Some("Ed. Atica".to_owned()), 1));
    assert_eq!(publisher(&after), (Some("Ed. Ática".to_owned()), 2));
}

#[test]
fn the_history_of_each_record_names_the_batch() {
    let library = Library::with(5);
    let done = library.change(&library.seen("instances"), publisher("Atica", "Ática"));
    let changes = |instance: i64| -> Vec<Change> {
        library
            .store
            .history(
                EntityRef {
                    entity: EntityKind::Instance,
                    id: instance,
                },
                10,
            )
            .unwrap()
            .into_iter()
            .map(|logged| entry(logged).change)
            .collect()
    };
    assert_eq!(changes(1), [Change::InBatch(done.batch), Change::Created]);
    assert_eq!(
        changes(5),
        [Change::Created],
        "one that was already right was not touched"
    );
}

#[test]
fn an_empty_batch_too_large_a_batch_and_a_change_of_nothing_are_refused_before_writing() {
    let library = Library::with(1);
    let open = |asked, change| {
        refusal(library.command(RecordBatchCommand::Open {
            asked,
            change,
            at: at(0),
        }))
    };
    let size = |asked| RecordBatchRefusal::Size {
        asked,
        max: MAX_RECORDS,
    };
    assert_eq!(open(0, publisher("a", "b")), size(0));
    assert_eq!(
        open(u32::try_from(MAX_RECORDS).unwrap() + 1, publisher("a", "b")),
        size(MAX_RECORDS + 1)
    );
    assert_eq!(
        open(1, publisher(" ", "b")),
        RecordBatchRefusal::Change(ChangeRefusal::Empty)
    );
    let empty = change_all(&library.store, CLERK, &[], publisher("a", "b"), at(0));
    assert!(matches!(
        empty,
        Err(EditFailed::Refused(CatalogRefusal::Batch(
            RecordBatchRefusal::Size { asked: 0, .. }
        )))
    ));
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);
}

#[test]
fn a_slice_needs_a_batch_of_records_that_has_not_ended() {
    let library = Library::with(2);
    let seen = library.seen("instances");
    let slice = |batch, records: &[SeenRecord]| {
        refusal(library.command(RecordBatchCommand::Change {
            batch,
            records: records.to_vec(),
            last: true,
            at: at(1),
        }))
    };
    assert_eq!(
        slice(BatchId(77), &seen),
        RecordBatchRefusal::Unknown(BatchId(77))
    );
    let done = library.change(&seen, publisher("Atica", "Ática"));
    assert_eq!(
        slice(done.batch, &seen),
        RecordBatchRefusal::Ended(done.batch)
    );
    // A merge of records is in the same domain, and is not a batch of this kind.
    library
        .connection()
        .execute(
            "INSERT INTO operation_batches (id, domain, change, started_at, asked)
             VALUES (50, 'records', '{}', 0, 1)",
            [],
        )
        .unwrap();
    assert_eq!(
        slice(BatchId(50), &seen),
        RecordBatchRefusal::Unknown(BatchId(50))
    );
    let twice: Vec<SeenRecord> = seen.iter().chain(&seen).copied().collect();
    assert_eq!(slice(done.batch, &twice), RecordBatchRefusal::Repeated(1));
    assert_eq!(
        slice(done.batch, &[]),
        RecordBatchRefusal::Size {
            asked: 0,
            max: SLICE
        }
    );
}

#[test]
fn a_record_given_twice_counts_once() {
    let library = Library::with(2);
    let seen = library.seen("instances");
    let twice: Vec<SeenRecord> = seen.iter().chain(&seen).copied().collect();
    let done = library.change(&twice, publisher("Atica", "Ática"));
    assert_eq!((done.changed, done.left.len()), (2, 0));
    assert_eq!(library.count("SELECT asked FROM operation_batches"), 2);
}

#[test]
fn a_batch_stopped_midway_keeps_the_slices_that_ended() {
    let library = Library::with(4);
    let seen = library.seen("works");
    let part_of = |work| RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "partOf").unwrap(),
        action: Box::new(Action::Add(PropertyValue::Work(WorkId(work)))),
    };
    let Ok(CatalogOutput::Batch(opened)) = library.command(RecordBatchCommand::Open {
        asked: 4,
        change: part_of(4),
        at: at(0),
    }) else {
        panic!("no batch");
    };
    let slice = |records: &[SeenRecord], last| {
        library.command(RecordBatchCommand::Change {
            batch: opened.batch,
            records: records.to_vec(),
            last,
            at: at(1),
        })
    };
    let (first, rest) = seen.split_at(1);
    slice(first, false).unwrap();
    // The Work the others would be part of goes: the next slice writes nothing at all.
    library
        .connection()
        .execute_batch(
            "PRAGMA foreign_keys = OFF; DELETE FROM work_relations; DELETE FROM works WHERE id = 4;",
        )
        .unwrap();
    let (two, _) = rest.split_at(2);
    assert_eq!(
        slice(two, true).unwrap_err(),
        EditFailed::Refused(CatalogRefusal::UnknownWork(WorkId(4)))
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM operation_batches WHERE changed = 1 AND finished_at IS NULL"
        ),
        1
    );
    assert_eq!(library.count("SELECT count(*) FROM record_batch_rows"), 1);
    assert_eq!(
        library.count("SELECT count(*) FROM works WHERE row_version = 1"),
        2
    );
}

#[test]
fn a_title_corrected_in_a_batch_is_put_in_order_again() {
    let library = Library::with(3);
    let title = RecordChange::Property {
        property: BatchProperty::new(EntityKind::Work, "title").unwrap(),
        action: Box::new(Action::ReplaceText {
            find: "Título fictício".to_owned(),
            with: "Zebra".to_owned(),
            whole: false,
        }),
    };
    let before = library.count("SELECT count(*) FROM works WHERE sort_key LIKE 'zebra%'");
    library.change(&library.seen("works"), title);
    assert_eq!(before, 0);
    assert_eq!(
        library.count("SELECT count(*) FROM works WHERE sort_key LIKE 'zebra%'"),
        3
    );
}

#[test]
fn only_who_catalogs_changes_records_in_a_batch() {
    let command =
        WriteCommand::Catalog(CatalogCommand::Batch(Box::new(RecordBatchCommand::Open {
            asked: 1,
            change: publisher("a", "b"),
            at: at(0),
        })));
    assert_eq!(command.kind(), "catalog.open_batch");
    let library = Library::with(1);
    let WriteOutput::StaffCreated(reader) = library
        .store
        .submit(WriteCommand::Staff(StaffCommand::Create {
            login: "leo".to_owned(),
            password_hash: "hash".to_owned(),
            permissions: [Permission::StaffInterface].into_iter().collect(),
        }))
        .unwrap()
        .wait()
        .unwrap()
    else {
        panic!("no account");
    };
    let refused = library
        .store
        .submit_as(reader.0, command)
        .unwrap()
        .wait()
        .unwrap_err();
    assert!(
        format!("{refused:?}").contains("Cataloguing"),
        "{refused:?}"
    );
}

#[test]
fn the_preview_counts_what_the_batch_then_does_and_writes_nothing() {
    let library = Library::with(320);
    let seen = library.seen("instances");
    let mut ids: Vec<i64> = seen.iter().map(|record| record.id).collect();
    ids.push(9_999);
    let change = publisher("Atica", "Ática");
    let before = library.count("SELECT count(*) FROM audit_log");
    let shown = preview(&library.store, &change, &ids).unwrap();
    assert_eq!(library.count("SELECT count(*) FROM audit_log"), before);
    assert_eq!(library.seen("instances"), seen);

    assert_eq!(shown.seen, seen, "each with the version read");
    assert_eq!((shown.changing, shown.right), (256, 64));
    assert_eq!(shown.left, [(Obstacle::Gone, 1)]);
    assert_eq!(shown.rows.len(), PREVIEW_ROWS);
    assert_eq!(
        shown.rows[0].before,
        [PropertyValue::Text("Ed. Atica".to_owned())]
    );
    assert_eq!(
        shown.rows[0].after,
        [PropertyValue::Text("Ed. Ática".to_owned())]
    );

    let done = library.change(&shown.seen, change.clone());
    assert_eq!((done.changed, done.right), (shown.changing, shown.right));
    let again = preview(&library.store, &change, &ids).unwrap();
    assert_eq!((again.changing, again.right), (0, 320));
}

#[test]
fn a_preview_says_what_would_be_left_out_and_refuses_more_than_a_batch_takes() {
    let library = Library::with(10);
    let ids: Vec<i64> = library.seen("instances").iter().map(|r| r.id).collect();
    let fill = RecordChange::Property {
        property: BatchProperty::new(EntityKind::Instance, "provisionActivity.agent").unwrap(),
        action: Box::new(Action::Add(PropertyValue::Text("Ed. Ática".to_owned()))),
    };
    let shown = preview(&library.store, &fill, &ids).unwrap();
    assert_eq!((shown.changing, shown.right), (0, 2));
    assert_eq!(shown.left, [(Obstacle::HasAnother, 8)]);

    let many: Vec<i64> = (0..=i64::try_from(MAX_RECORDS).unwrap()).collect();
    let refused = preview(&library.store, &fill, &many);
    assert!(matches!(refused, Err(PreviewFailed::TooMany(many)) if many.0 == MAX_RECORDS + 1));
}

#[test]
fn a_batch_opens_again_with_who_asked_what_and_the_records_it_left() {
    let library = Library::with(3);
    let seen = library.seen("instances");
    library.edit(seen[1], "Ed. Atica e outros");
    let change = publisher("Atica", "Ática");
    let done = library.change(&seen, change.clone());
    let view = library.store.record_batch(done.batch).unwrap().unwrap();
    assert_eq!(view.change, change);
    assert_eq!((view.author.as_str(), view.started), ("bia", at(0)));
    assert_eq!(view.finished, Some(at(0)));
    assert_eq!((view.asked, view.changed), (3, 2));
    assert_eq!(view.left.len(), 1);
    assert_eq!(view.left[0].block.id, seen[1].id);
    assert_eq!(view.left[0].obstacle, Obstacle::ChangedMeanwhile);
    assert!(view.left[0].title.is_some());
    assert_eq!(library.store.record_batch(BatchId(77)).unwrap(), None);

    let works = library
        .store
        .works_of(&[
            InstanceId(seen[2].id),
            InstanceId(seen[0].id),
            InstanceId(seen[2].id),
        ])
        .unwrap();
    assert_eq!(works.len(), 2, "each Work once");
}

/// quality-rules.md, item 37: a batch leaves out what would create an authority the library
/// has catalogers choose, and changes the records that need none.
#[test]
fn a_new_authority_is_left_out_where_the_library_only_chooses_the_ones_it_has() {
    let library = Library::with(4);
    library.change(&library.seen("works"), add_subject("Contos"));
    library
        .connection()
        .execute_batch(
            "INSERT INTO technical_settings (id, existing_headings_only) VALUES (1, 1)
             ON CONFLICT (id) DO UPDATE SET existing_headings_only = 1;",
        )
        .unwrap();
    let refused = library.change(&library.seen("works"), add_subject("Crônicas"));
    assert_eq!((refused.changed, refused.left.len()), (0, 4));
    assert!(
        refused
            .left
            .iter()
            .all(|(_, why)| *why == Obstacle::HeadingNotInCatalog)
    );
    assert_eq!(
        library.count("SELECT count(*) FROM subjects"),
        1,
        "nothing of a record left out is written"
    );
}
