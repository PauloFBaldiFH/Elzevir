// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once (docs/specs/circulation/patron-batches.md; evolution
//! roadmap item W2-23), with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, Choice, ChoiceRefusal, MAX_PATRONS, PatronBatchCommand, PatronBatches,
    PatronChange, PatronFilter, Preview, SAMPLE, SLICE, change_all, undo_all,
};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronOutput, PatronRefusal,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronId};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::Timestamp;
use jiff::civil::{Date, date};
use rusqlite::Connection;

const NEXT_YEAR: Date = date(2027, 12, 31);
const CLERK: StaffId = StaffId(1);

struct Library {
    dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn at(second: i64) -> Timestamp {
    Timestamp::from_second(1_780_000_000 + second).unwrap()
}

impl Library {
    /// A branch, two categories and `count` patrons, numbered from 1, whose enrolment ends
    /// on the last day of 2026; every fifth one already goes to the end of 2027.
    fn with(count: usize) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        let submit = |command| store.submit(command).unwrap().wait().unwrap();
        submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
            NamedCode {
                table: CodeTable::Branch,
                code: "B1".to_owned(),
                name: "Central".to_owned(),
            },
        ])));
        assert_eq!(store.codes().unwrap().branches.len(), 1);
        submit(WriteCommand::Staff(StaffCommand::Create {
            login: "bia".to_owned(),
            password_hash: "hash".to_owned(),
            permissions: Permission::ALL.into_iter().collect(),
        }));
        for name in ["Aluno", "Professor"] {
            let WriteOutput::Patrons(PatronOutput::CategoryChanged(Some(_))) = submit(
                WriteCommand::Patrons(PatronCommand::ChangeCategory(CategoryChange::Create {
                    name: name.to_owned(),
                    enrolment: Enrolment::Months(12),
                })),
            ) else {
                panic!("no category");
            };
        }
        let library = Self { dir, store };
        library
            .connection()
            .execute(
                "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)
                 INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                                      enrolled, expires, reading_history)
                 SELECT i, 'C' || i, printf('Fictício %05d', i), 'Ana', 1, 1, '2026-01-01',
                        iif(i % 5 = 0, '2027-12-31', '2026-12-31'), 0 FROM n",
                [i64::try_from(count).unwrap()],
            )
            .unwrap();
        library
    }

    fn connection(&self) -> Connection {
        Connection::open(self.dir.path().join("elzevir.db")).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    fn preview(&self, choice: &Choice, change: &PatronChange) -> Preview {
        self.store.preview(choice, change).unwrap().unwrap()
    }

    fn pupils(&self) -> Choice {
        Choice::Filter(PatronFilter {
            category: Some(PatronCategoryId(1)),
            ..PatronFilter::default()
        })
    }

    fn open(&self, asked: u32, change: PatronChange) -> BatchId {
        let command = PatronBatchCommand::Open {
            asked,
            change,
            at: at(0),
        };
        match self.store.apply(CLERK, PatronCommand::Batch(command)) {
            Ok(PatronOutput::Batch(slice)) => slice.batch,
            other => panic!("unexpected {other:?}"),
        }
    }

    fn refusal(&self, command: PatronBatchCommand) -> PatronRefusal {
        match self.store.apply(CLERK, PatronCommand::Batch(command)) {
            Err(PatronDeskError::Refused(refusal)) => refusal,
            other => panic!("unexpected {other:?}"),
        }
    }
}

/// The acceptance proof of the card: 400 patrons change, those already right are told
/// apart, each has a line in their History under one batch number, and the batch is undone
/// as a whole.
#[test]
fn four_hundred_patrons_change_and_go_back_under_one_number() {
    let library = Library::with(500);
    let change = PatronChange::Expires(NEXT_YEAR);
    let seen = library.preview(&library.pupils(), &change);
    assert_eq!((seen.changing.len(), seen.right), (400, 100));
    assert_eq!(seen.sample.len(), SAMPLE);
    let first = seen.sample.first().unwrap();
    assert_eq!(
        (
            first.cardnumber.as_str(),
            first.before.as_str(),
            first.after.as_str()
        ),
        ("C1", "2026-12-31", "2027-12-31")
    );
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);

    let batch = change_all(&library.store, CLERK, &seen.changing, change, at(0))
        .unwrap()
        .unwrap();
    assert_eq!(batch, BatchId(1));
    assert_eq!(
        library.count("SELECT count(*) FROM patrons WHERE expires = '2027-12-31'"),
        500
    );
    assert_eq!(
        library.count(
            "SELECT count(DISTINCT e.entity_id) FROM audit_entities e
             JOIN audit_log a ON a.seq = e.audit_seq
             WHERE e.entity_kind = 5 AND a.kind = 'patrons.change_batch'"
        ),
        400
    );
    let again = library.preview(&library.pupils(), &change);
    assert_eq!((again.changing.len(), again.right), (0, 500));
    let page = library.store.batch(batch, 8).unwrap().unwrap();
    assert_eq!(
        (page.total, page.to_undo, page.changed_since),
        (400, 400, 0)
    );
    assert_eq!(page.patrons.len(), BATCH_PAGE);
    assert_eq!((page.batch.asked, page.batch.changed), (400, 400));
    assert!(page.batch.finished && page.batch.undone.is_none());

    assert_eq!(undo_all(&library.store, CLERK, batch, at(60)).unwrap(), 400);
    assert_eq!(
        library.count("SELECT count(*) FROM patrons WHERE expires = '2026-12-31'"),
        400
    );
    assert_eq!(
        library.store.changes_of(PatronId(1)).unwrap(),
        [(
            batch,
            change,
            "2026-12-31".to_owned(),
            "2027-12-31".to_owned()
        )]
    );
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!(page.batch.undone.unwrap().0, at(60));
    assert_eq!((page.total, page.to_undo, page.changed_since), (400, 0, 0));
    assert_eq!(
        library.refusal(PatronBatchCommand::Undo { batch, at: at(90) }),
        PatronRefusal::BatchUndone
    );
}

/// Items 3 and 4: the batch goes in slices under one number; one that stopped after the
/// first says so, and can be undone; after that it takes no more patrons.
#[test]
fn a_batch_goes_in_slices_and_one_that_stopped_can_be_undone() {
    let library = Library::with(1_300);
    let change = PatronChange::Expires(NEXT_YEAR);
    let ids = library.preview(&library.pupils(), &change).changing;
    assert_eq!(ids.len(), 1_040);
    let batch = change_all(&library.store, CLERK, &ids, change, at(0))
        .unwrap()
        .unwrap();
    assert_eq!(
        library.count("SELECT count(*) FROM audit_log WHERE kind = 'patrons.change_batch'"),
        3
    );
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 1);
    assert_eq!(
        library.refusal(PatronBatchCommand::Change {
            batch,
            patrons: vec![PatronId(1)],
            last: true,
            at: at(1),
        }),
        PatronRefusal::BatchEnded
    );
    assert_eq!(
        undo_all(&library.store, CLERK, batch, at(2)).unwrap(),
        1_040
    );

    let opened = library.open(1_040, change);
    let slice = |last| PatronBatchCommand::Change {
        batch: opened,
        patrons: ids.iter().copied().take(SLICE).collect(),
        last,
        at: at(3),
    };
    let Ok(PatronOutput::Batch(stopped)) = library
        .store
        .apply(CLERK, PatronCommand::Batch(slice(false)))
    else {
        panic!("no slice");
    };
    let page = library.store.batch(stopped.batch, 1).unwrap().unwrap();
    assert!(!page.batch.finished);
    assert_eq!((page.batch.asked, page.batch.changed), (1_040, 500));
    assert_eq!(
        undo_all(&library.store, CLERK, stopped.batch, at(4)).unwrap(),
        500
    );
    assert_eq!(library.refusal(slice(true)), PatronRefusal::BatchEnded);
    let (rows, total) = library.store.batches(1).unwrap();
    assert_eq!(total, 2);
    assert_eq!(rows.first().unwrap().id, stopped.batch, "the latest first");
}

/// Item 19 and edge cases 5 and 6: who has another value since keeps it, and who left has
/// no row any more.
#[test]
fn undoing_leaves_what_changed_since() {
    let library = Library::with(4);
    let ids: Vec<PatronId> = (1..=4).map(PatronId).collect();
    let change = PatronChange::Expires(NEXT_YEAR);
    let first = change_all(&library.store, CLERK, &ids, change, at(0))
        .unwrap()
        .unwrap();
    let later = PatronChange::Expires(date(2030, 1, 1));
    let second = change_all(&library.store, CLERK, &[PatronId(2)], later, at(1))
        .unwrap()
        .unwrap();
    library
        .store
        .apply(CLERK, PatronCommand::Anonymize(PatronId(3)))
        .unwrap();
    assert_eq!(
        library
            .store
            .apply(CLERK, PatronCommand::Delete(PatronId(4))),
        Ok(PatronOutput::Deleted(PatronId(4)))
    );
    let page = library.store.batch(first, 1).unwrap().unwrap();
    assert_eq!((page.total, page.to_undo, page.changed_since), (2, 1, 1));
    let since: Vec<_> = page.patrons.iter().map(|p| p.since.as_deref()).collect();
    assert_eq!(since, [None, Some("2030-01-01")]);
    assert_eq!(undo_all(&library.store, CLERK, first, at(2)).unwrap(), 1);
    let value = |id: i64| -> String {
        library
            .connection()
            .query_row("SELECT expires FROM patrons WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .unwrap()
    };
    assert_eq!(
        (value(1), value(2), value(3)),
        (
            "2026-12-31".to_owned(),
            "2030-01-01".to_owned(),
            "2027-12-31".to_owned()
        )
    );
    let page = library.store.batch(first, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.changed_since), (0, 1));
    assert_eq!(undo_all(&library.store, CLERK, second, at(3)).unwrap(), 1);
    assert_eq!(value(2), "2027-12-31");
}

/// Items 5 to 8: a list finds by the card and by a replaced one, once each, and names the
/// numbers that are nobody's; a filter adds up what is filled.
#[test]
fn patrons_are_chosen_by_a_list_or_a_filter() {
    let library = Library::with(20);
    library
        .connection()
        .execute_batch(
            "INSERT INTO patron_former_cards VALUES ('OLD', 7, '2026-05-01');
             UPDATE patrons SET category_id = 2, expires = '2026-06-30' WHERE id IN (11, 12);
             UPDATE patrons SET expires = '2025-06-30' WHERE id = 13;
             UPDATE patrons SET anonymized_at = '2026-05-01T00:00:00Z' WHERE id = 14;",
        )
        .unwrap();
    let change = PatronChange::Expires(NEXT_YEAR);
    let list = |cards: &[&str]| Choice::Cards(cards.iter().map(|c| (*c).to_owned()).collect());
    let seen = library.preview(&list(&["C9", "OLD", "C7", "X1", "C10", "C14"]), &change);
    assert_eq!(seen.changing, [PatronId(7), PatronId(9)]);
    assert_eq!(
        (seen.right, seen.not_found),
        (1, vec!["X1".to_owned(), "C14".to_owned()])
    );
    let filter = |filter: PatronFilter| library.preview(&Choice::Filter(filter), &change).changing;
    assert_eq!(
        filter(PatronFilter {
            category: Some(PatronCategoryId(2)),
            branch: Some(BranchId(1)),
            ..PatronFilter::default()
        }),
        [PatronId(11), PatronId(12)]
    );
    assert_eq!(
        filter(PatronFilter {
            expires_from: Some(date(2025, 6, 30)),
            expires_to: Some(date(2026, 6, 30)),
            ..PatronFilter::default()
        }),
        [PatronId(11), PatronId(12), PatronId(13)]
    );
    // Who waits for acceptance comes only when their category is named (item 6).
    let waiting = |category| {
        filter(PatronFilter {
            category,
            expires_to: Some(date(2026, 6, 30)),
            waiting: Some(PatronCategoryId(2)),
            ..PatronFilter::default()
        })
    };
    assert_eq!(waiting(None), [PatronId(13)]);
    assert_eq!(
        waiting(Some(PatronCategoryId(2))),
        [PatronId(11), PatronId(12)]
    );
}

/// Items 3 and 7, and the numbers nobody has.
#[test]
fn what_is_out_of_measure_is_refused() {
    let library = Library::with(MAX_PATRONS + 1);
    let change = PatronChange::Expires(NEXT_YEAR);
    assert_eq!(
        library.store.preview(&library.pupils(), &change).unwrap(),
        Err(ChoiceRefusal::TooMany(MAX_PATRONS + 1))
    );
    let batch = library.open(1, change);
    let slice = |patrons| PatronBatchCommand::Change {
        batch,
        patrons,
        last: true,
        at: at(0),
    };
    assert_eq!(library.refusal(slice(Vec::new())), PatronRefusal::BatchSize);
    assert_eq!(
        library.refusal(slice(vec![PatronId(1); SLICE + 1])),
        PatronRefusal::BatchSize
    );
    assert_eq!(
        library.refusal(PatronBatchCommand::Undo {
            batch: BatchId(9),
            at: at(0)
        }),
        PatronRefusal::UnknownBatch
    );
    assert_eq!(library.store.batch(BatchId(9), 1).unwrap(), None);
    assert_eq!(
        change_all(&library.store, CLERK, &[], change, at(0)).unwrap(),
        None
    );
}
