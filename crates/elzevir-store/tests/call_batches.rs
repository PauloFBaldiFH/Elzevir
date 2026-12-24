// SPDX-License-Identifier: GPL-3.0-or-later
//! Applying reviewed call numbers to many Items and undoing it
//! (docs/specs/catalog/call-number.md, section 43; CN-17), with fictitious records.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::call_batches::{
    CallBatchCommand, CallBatchRefusal, CallBatches, CallObstacle, CallSlice, ItemFate, MAX_ITEMS,
    NewNumber, PAGE, SLICE, apply_all, undo_all,
};
use elzevir_app::call_number::ShelfArea;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, NewInstance, NewRecord, RecordItems,
};
use elzevir_app::commands::{StaffCommand, WriteCommand};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::history::{Change, HistoryReader, entry};
use elzevir_app::items::ItemGridSource;
use elzevir_app::kept_numbers::{KeepNumbers, NumbersKept};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::{BatchId, InstanceId, ItemId};
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use rusqlite::Connection;

#[path = "call_batches/labels.rs"]
mod labels;

const CLERK: StaffId = StaffId(1);
const RULES: &str = "4f53cda18c2b";

struct Library {
    dir: tempfile::TempDir,
    store: Option<ElzevirStore>,
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_790_000_000 + second).unwrap()
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn record(number: usize) -> NewRecord {
    let title = format!("Título fictício {number:03}");
    NewRecord {
        work_title: title.clone(),
        work_description: Description::default(),
        hub: None,
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: RecordItems::default(),
        source: None,
        instance: NewInstance {
            title,
            ..NewInstance::default()
        },
    }
}

impl Library {
    /// `books` records with one Item each, numbered `old 1`, `old 2`; the first book has a
    /// second Item, the last, without a number.
    fn with(books: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = open(&dir);
        let create = WriteCommand::Staff(StaffCommand::Create {
            login: "bia".to_owned(),
            password_hash: "hash".to_owned(),
            permissions: Permission::ALL.into_iter().collect(),
        });
        store.submit(create).unwrap().wait().unwrap();
        for number in 1..=books {
            let add = CatalogCommand::AddRecord(Box::new(record(number)));
            store
                .submit(WriteCommand::Catalog(add))
                .unwrap()
                .wait()
                .unwrap();
        }
        let library = Self {
            dir,
            store: Some(store),
        };
        library.write(
            "INSERT INTO branches (id, name) VALUES (1, 'Centro'), (2, 'Bairro');
             INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
             INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode,
                                call_number)
                 SELECT id, 1, 1, 1, 'B' || id, 'old ' || id FROM instances ORDER BY id;
             INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode)
                 SELECT min(id), 1, 1, 1, 'SECOND' FROM instances;",
        );
        library
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn write(&self, sql: &str) {
        self.connection().execute_batch(sql).unwrap();
    }

    fn count(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn number(&self, item: i64) -> Option<String> {
        self.connection()
            .query_row("SELECT call_number FROM items WHERE id = ?1", [item], |r| {
                r.get(0)
            })
            .unwrap()
    }

    /// `number` for `item`, as a review that reads the Item now proposes it.
    fn reviewed(&self, item: i64, number: &str) -> NewNumber {
        self.connection()
            .query_row(
                "SELECT i.row_version, n.row_version FROM items i
                 JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
                [item],
                |row| {
                    Ok(NewNumber {
                        item: ItemId(item),
                        item_version: row.get(0)?,
                        record_version: row.get(1)?,
                        number: number.to_owned(),
                        shelf: ShelfArea::Library,
                    })
                },
            )
            .unwrap()
    }

    fn run(&self, command: CallBatchCommand) -> Result<CallSlice, CallBatchRefusal> {
        let store = self.store.as_ref().unwrap();
        match store.apply(CLERK, Edit::CallNumbers(Box::new(command))) {
            Ok(CatalogOutput::CallNumbers(slice)) => Ok(slice),
            Err(EditFailed::Refused(CatalogRefusal::CallNumbers(refusal))) => Err(refusal),
            other => panic!("a batch of call numbers answered {other:?}"),
        }
    }

    fn open(&self, asked: usize) -> BatchId {
        self.run(CallBatchCommand::Open {
            asked: u32::try_from(asked).unwrap(),
            rules: RULES.to_owned(),
            at: at(0),
        })
        .unwrap()
        .batch
    }

    fn apply(
        &self,
        batch: BatchId,
        numbers: Vec<NewNumber>,
        last: bool,
    ) -> Result<CallSlice, CallBatchRefusal> {
        self.run(CallBatchCommand::Apply {
            batch,
            rules: RULES.to_owned(),
            numbers,
            last,
            at: at(1),
        })
    }

    fn undo(&self, batch: BatchId) -> Result<CallSlice, CallBatchRefusal> {
        self.run(CallBatchCommand::Undo { batch, at: at(2) })
    }

    /// Keeps the numbers these Items have, or no longer.
    fn keep(&self, items: &[(i64, &str)], keep: bool) -> NumbersKept {
        let items = items
            .iter()
            .map(|(item, number)| (ItemId(*item), (*number).to_owned()));
        let command = KeepNumbers {
            items: items.collect(),
            keep,
            at: at(3),
        };
        let store = self.store.as_ref().unwrap();
        match store.apply(CLERK, Edit::KeepNumbers(command)) {
            Ok(CatalogOutput::NumbersKept(done)) => done,
            other => panic!("keeping numbers answered {other:?}"),
        }
    }

    fn kept(&self, record: i64) -> Vec<i64> {
        let store = self.store.as_ref().unwrap();
        let kept = store.kept_numbers(InstanceId(record)).unwrap();
        let mut kept: Vec<i64> = kept.into_iter().map(|item| item.0).collect();
        kept.sort_unstable();
        kept
    }

    /// The program is closed and opened again.
    fn restart(&mut self) {
        self.store.take().unwrap().shutdown().unwrap();
        self.store = Some(open(&self.dir));
    }
}

fn items(slice: &CallSlice) -> Vec<i64> {
    slice.changed.iter().map(|(item, _)| item.0).collect()
}

#[test]
fn reviewed_numbers_are_written_with_the_version_and_the_history_of_each_record() {
    let library = Library::with(3);
    let batch = library.open(4);
    let numbers = vec![
        library.reviewed(1, "340 A"),
        library.reviewed(4, "340 A v. 2"),
        library.reviewed(2, "341 B"),
        library.reviewed(3, "old 3"),
    ];
    let versions = "SELECT group_concat(row_version, ' ') FROM instances";
    let before: String = library
        .connection()
        .query_row(versions, [], |row| row.get(0))
        .unwrap();
    let slice = library.apply(batch, numbers, true).unwrap();
    assert_eq!(items(&slice), [1, 4, 2]);
    assert_eq!((slice.right, slice.kept, slice.finished), (1, 0, true));
    assert_eq!(library.number(1).as_deref(), Some("340 A"));
    assert_eq!(library.number(4).as_deref(), Some("340 A v. 2"));

    // The record of two Items moves one version, and the one already right none.
    let after: String = library
        .connection()
        .query_row(versions, [], |row| row.get(0))
        .unwrap();
    assert_eq!((before.as_str(), after.as_str()), ("1 1 1", "2 2 1"));
    assert_eq!(
        library.count(
            "SELECT count(*) FROM audit_entities e JOIN audit_log a ON a.seq = e.audit_seq
             WHERE a.kind = 'catalog.apply_call_batch'"
        ),
        5,
        "three Items and two records"
    );
    assert_eq!(
        library.count(
            "SELECT count(*) FROM operation_batches
             WHERE domain = 'items' AND asked = 4 AND changed = 3 AND finished_at IS NOT NULL"
        ),
        1
    );
    assert_eq!(
        library.apply(batch, vec![library.reviewed(1, "342 C")], true),
        Err(CallBatchRefusal::Ended(batch))
    );
}

#[test]
fn what_changed_after_the_review_and_what_another_book_has_are_left() {
    let library = Library::with(5);
    let batch = library.open(5);
    let edited = library.reviewed(1, "340 A");
    let retitled = library.reviewed(2, "340 B");
    let gone = library.reviewed(3, "340 C");
    library.write(
        "UPDATE items SET call_number = 'by hand', row_version = row_version + 1 WHERE id = 1;
         UPDATE instances SET row_version = row_version + 1 WHERE id = 2;
         DELETE FROM items WHERE id = 3;",
    );
    // Two books of the batch with one number: the first gets it.
    let first = library.reviewed(4, "340 D");
    let second = library.reviewed(5, " 340 d ");
    let slice = library
        .apply(batch, vec![edited, retitled, gone, first, second], false)
        .unwrap();
    assert_eq!(items(&slice), [4]);
    assert_eq!(
        slice.left,
        [
            (ItemId(1), CallObstacle::ChangedMeanwhile),
            (ItemId(2), CallObstacle::ChangedMeanwhile),
            (ItemId(3), CallObstacle::Gone),
            (ItemId(5), CallObstacle::Taken),
        ]
    );
    assert_eq!(library.number(1).as_deref(), Some("by hand"));
    assert_eq!(library.number(5).as_deref(), Some("old 5"));

    // A profile that lets books share a number, or that compares one branch, does not mind.
    let another = library.open(2);
    let mut shared = library.reviewed(5, "340 D");
    shared.shelf = ShelfArea::Off;
    library.write("UPDATE items SET home_branch = 2 WHERE id = 2");
    let mut elsewhere = library.reviewed(2, "340 D");
    elsewhere.shelf = ShelfArea::Branch;
    let slice = library
        .apply(another, vec![shared, elsewhere], true)
        .unwrap();
    assert_eq!(items(&slice), [5, 2]);
}

#[test]
fn a_batch_interrupted_goes_on_without_writing_twice_and_only_by_the_rules_reviewed() {
    let mut library = Library::with(3);
    let batch = library.open(3);
    let first = vec![library.reviewed(1, "340 A")];
    library.apply(batch, first.clone(), false).unwrap();
    library.restart();

    // The answer of the first slice was lost, so it is sent again.
    let again = library.apply(batch, first, false).unwrap();
    assert_eq!((again.changed.len(), again.kept), (0, 1));
    let slice = CallBatchCommand::Apply {
        batch,
        rules: "another mark".to_owned(),
        numbers: vec![library.reviewed(2, "340 B")],
        last: true,
        at: at(1),
    };
    assert_eq!(library.run(slice), Err(CallBatchRefusal::Rules(batch)));
    assert_eq!(library.number(2).as_deref(), Some("old 2"));
    let rest = library.apply(batch, vec![library.reviewed(2, "340 B")], true);
    assert_eq!(items(&rest.unwrap()), [2]);
    assert_eq!(
        library.count("SELECT changed FROM operation_batches"),
        2,
        "each Item once"
    );
}

#[test]
fn undoing_gives_back_what_is_still_of_the_batch_and_can_be_interrupted() {
    let books = SLICE + 10;
    let mut library = Library::with(books);
    let second = i64::try_from(books).unwrap() + 1;
    let batch = library.open(books + 1);
    let all: Vec<i64> = (1..=second).collect();
    for slice in all.chunks(SLICE) {
        let numbers = slice
            .iter()
            .map(|item| library.reviewed(*item, &format!("340 N{item}")))
            .collect();
        library.apply(batch, numbers, false).unwrap();
    }
    // Somebody corrects one by hand and deletes another; the batch had not even ended.
    library.write(
        "UPDATE items SET call_number = 'by hand' WHERE id = 7; DELETE FROM items WHERE id = 8;",
    );
    let part = library.undo(batch).unwrap();
    assert_eq!(
        (part.changed.len(), part.kept, part.finished),
        (48, 2, false)
    );
    library.restart();
    assert_eq!(
        library.apply(batch, vec![library.reviewed(1, "340 Z")], true),
        Err(CallBatchRefusal::Ended(batch)),
        "a batch that began to be undone takes nothing more"
    );
    let rest = library.undo(batch).unwrap();
    assert_eq!(
        (rest.changed.len(), rest.kept, rest.finished),
        (11, 0, true)
    );
    assert_eq!(library.number(1).as_deref(), Some("old 1"));
    assert_eq!(library.number(7).as_deref(), Some("by hand"));
    assert_eq!(library.number(second), None, "it had no number before");
    assert_eq!(library.undo(batch), Err(CallBatchRefusal::Undone(batch)));
    assert_eq!(
        library.count(
            "SELECT count(*) FROM operation_batches WHERE undone_by = 1 AND undone_at IS NOT NULL"
        ),
        1
    );
}

#[test]
fn a_batch_is_refused_by_its_size_and_by_its_number() {
    let library = Library::with(1);
    for asked in [0, MAX_ITEMS + 1] {
        let opening = CallBatchCommand::Open {
            asked: u32::try_from(asked).unwrap(),
            rules: RULES.to_owned(),
            at: at(0),
        };
        let max = MAX_ITEMS;
        assert_eq!(
            library.run(opening),
            Err(CallBatchRefusal::Size { asked, max })
        );
    }
    let batch = library.open(1);
    assert_eq!(
        library.apply(batch, Vec::new(), true),
        Err(CallBatchRefusal::Size {
            asked: 0,
            max: SLICE
        })
    );
    // A batch of another kind of the same register is not one of call numbers.
    library.write(
        "INSERT INTO operation_batches (id, domain, change, started_at, asked)
         VALUES (90, 'items', '{}', 0, 1);",
    );
    for number in [90, 91].map(BatchId) {
        let refused = Err(CallBatchRefusal::Unknown(number));
        let slice = vec![library.reviewed(1, "340")];
        assert_eq!(library.apply(number, slice, true), refused);
        assert_eq!(library.undo(number), refused);
    }
}

#[test]
fn the_history_names_the_batch_and_its_undoing_and_only_who_catalogs_runs_one() {
    let library = Library::with(1);
    let batch = library.open(1);
    let numbers = vec![library.reviewed(1, "340 A")];
    library.apply(batch, numbers, true).unwrap();
    library.undo(batch).unwrap();
    let record = EntityRef {
        entity: EntityKind::Instance,
        id: 1,
    };
    let changes: Vec<Change> = library
        .store
        .as_ref()
        .unwrap()
        .history(record, 10)
        .unwrap()
        .into_iter()
        .map(|logged| entry(logged).change)
        .take(2)
        .collect();
    assert_eq!(
        changes,
        [Change::BatchUndone(batch), Change::InBatch(batch)]
    );
    let undo = CallBatchCommand::Undo { batch, at: at(0) };
    let undo = WriteCommand::Catalog(CatalogCommand::CallNumbers(Box::new(undo)));
    assert_eq!(undo.permission(), Permission::Cataloguing);
}

#[test]
fn a_number_is_kept_while_the_item_has_it() {
    let library = Library::with(3);
    let marked = library.keep(
        &[(1, "old 1"), (2, "another"), (3, "old 3"), (9, "x")],
        true,
    );
    assert_eq!(
        marked.changed,
        [(ItemId(1), InstanceId(1)), (ItemId(3), InstanceId(3))]
    );
    assert_eq!(marked.other, [ItemId(2), ItemId(9)], "not what was seen");
    assert_eq!(library.keep(&[(1, "old 1")], true).right, 1);
    assert_eq!((library.kept(1), library.kept(2)), (vec![1], vec![]));
    assert_eq!(
        library.count("SELECT sum(row_version) FROM instances"),
        3,
        "the mark changes no record"
    );

    // Another number has no mark, and the old one written again has.
    library.write("UPDATE items SET call_number = 'by hand' WHERE id = 1");
    assert_eq!(library.kept(1), Vec::<i64>::new());
    library.write("UPDATE items SET call_number = 'old 1' WHERE id = 1");
    assert_eq!(library.kept(1), [1]);
    library.write("UPDATE items SET call_number = 'by hand' WHERE id = 1");
    assert_eq!(library.keep(&[(1, "by hand")], true).changed.len(), 1);
    assert_eq!(library.keep(&[(1, "by hand")], false).changed.len(), 1);
    assert_eq!(library.keep(&[(1, "by hand")], false).right, 1);
    assert_eq!(library.kept(1), Vec::<i64>::new());
}

#[test]
fn a_batch_and_its_undoing_leave_a_kept_number() {
    let library = Library::with(3);
    let batch = library.open(3);
    let numbers = [(1, "340 A"), (2, "340 B"), (3, "340 C")]
        .map(|(item, number)| library.reviewed(item, number));
    // Marked after the review: the mark does not change the Item, and still counts.
    library.keep(&[(2, "old 2")], true);
    let slice = library.apply(batch, numbers.to_vec(), true).unwrap();
    assert_eq!(items(&slice), [1, 3]);
    assert_eq!(slice.left, [(ItemId(2), CallObstacle::Kept)]);

    // A number of the batch the library then chose to keep stays when the batch is undone.
    library.keep(&[(3, "340 C")], true);
    let undone = library.undo(batch).unwrap();
    assert_eq!((items(&undone), undone.kept), (vec![1], 1));
    assert_eq!(library.number(1).as_deref(), Some("old 1"));
    assert_eq!(library.number(3).as_deref(), Some("340 C"));
}

/// A review of section 45 goes through whole: the copies of one record fall in two slices, and
/// what the batch itself did to the record is not taken for somebody's edit.
#[test]
fn a_review_larger_than_a_slice_is_written_read_by_pages_and_undone() {
    let library = Library::with(2);
    let copies = i64::try_from(SLICE).unwrap() + 10;
    library.write(&format!(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < {copies})
         INSERT INTO items (instance_id, home_branch, holding_branch, policy_id, barcode)
         SELECT 1, 1, 1, 1, 'C' || i FROM n;"
    ));
    let store = library.store.as_ref().unwrap();
    let mut ids: Vec<ItemId> = (4..4 + copies).map(ItemId).collect();
    ids.push(ItemId(2));
    let versions = store
        .versions(&[ids.clone(), vec![ItemId(999)]].concat())
        .unwrap();
    assert_eq!(versions.len(), ids.len());
    let numbers: Vec<(InstanceId, NewNumber)> = ids
        .iter()
        .map(|item| {
            let (record, number) = if item.0 == 2 {
                (2, "341 B")
            } else {
                (1, "340 A")
            };
            let read = versions[item];
            let new = NewNumber {
                item: *item,
                item_version: read.item,
                record_version: read.record,
                number: number.to_owned(),
                shelf: ShelfArea::Library,
            };
            (InstanceId(record), new)
        })
        .collect();
    assert_eq!(versions[&ItemId(4)].item, 1);
    let batch = apply_all(store, CLERK, RULES, &numbers, at(0)).unwrap();

    let page = store.call_batch(batch, 1).unwrap().unwrap();
    let all = numbers.len();
    assert_eq!((page.batch.asked, page.batch.changed), (all, all));
    assert_eq!(
        (page.total, page.left, page.to_undo, page.stay),
        (all, 0, all, 0)
    );
    assert!(page.batch.finished && page.batch.undone.is_none());
    assert_eq!(page.batch.author.as_deref(), Some("bia"));
    assert_eq!((page.batch.rules.as_str(), page.items.len()), (RULES, PAGE));
    let rest = store.call_batch(batch, 2).unwrap().unwrap().items;
    assert_eq!(rest.len(), all - PAGE);
    assert!(store.call_batch(BatchId(99), 1).unwrap().is_none());

    library.write(
        "UPDATE items SET call_number = 'by hand' WHERE id = 4;
         UPDATE items SET call_number = NULL WHERE id = 5;",
    );
    library.keep(&[(6, "340 A")], true);
    let fates = |page| {
        let read = store.call_batch(batch, page).unwrap().unwrap().items;
        read.into_iter().map(|item| (item.item.0, item.fate))
    };
    let now: std::collections::HashMap<i64, ItemFate> = fates(1).chain(fates(2)).collect();
    assert_eq!(now[&4], ItemFate::ChangedSince(Some("by hand".to_owned())));
    assert_eq!(now[&5], ItemFate::ChangedSince(None));
    assert_eq!(now[&6], ItemFate::KeptSince);
    assert_eq!(now[&7], ItemFate::Changed);
    let page = store.call_batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.stay), (all - 3, 3));

    // What the page said is what the undoing does.
    undo_all(store, CLERK, batch, at(9)).unwrap();
    let page = store.call_batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.stay), (0, 3));
    assert_eq!(page.batch.undone, Some((at(9), Some("bia".to_owned()))));
    let now: std::collections::HashMap<i64, ItemFate> = fates(1).chain(fates(2)).collect();
    assert_eq!(now[&6], ItemFate::LeftAtUndoing);
    assert_eq!(now[&7], ItemFate::GivenBack);
    assert_eq!(library.number(2).as_deref(), Some("old 2"));
}

/// The Items the batch left come first, with the reason, and the latest batch leads the list.
#[test]
fn the_batches_are_listed_with_what_they_left() {
    let library = Library::with(3);
    let store = library.store.as_ref().unwrap();
    let review = |item: i64, number: &str| (InstanceId(item), library.reviewed(item, number));
    let stale = review(1, "340 A");
    library.write("UPDATE items SET row_version = row_version + 1 WHERE id = 1");
    let first = apply_all(store, CLERK, RULES, &[stale, review(3, "341 C")], at(0)).unwrap();
    let second = apply_all(store, CLERK, RULES, &[review(2, "341 C")], at(1)).unwrap();

    let read = store.call_batch(first, 1).unwrap().unwrap();
    assert_eq!((read.left, read.to_undo, read.batch.changed), (1, 1, 1));
    assert_eq!(
        read.items[0].fate,
        ItemFate::Left(CallObstacle::ChangedMeanwhile)
    );
    let (barcode, title) = read.items[0].book.clone().unwrap();
    assert_eq!(barcode.as_deref(), Some("B1"));
    assert!(title.starts_with("Título fictício"), "{title}");
    assert_eq!(read.items[0].before.as_deref(), Some("old 1"));

    let (rows, total) = store.call_batches(1).unwrap();
    assert_eq!(total, 2);
    assert_eq!(
        rows.iter().map(|row| row.id).collect::<Vec<_>>(),
        [second, first]
    );
    assert_eq!(rows[0].changed, 0);
    assert!(store.call_batches(2).unwrap().0.is_empty());
}
