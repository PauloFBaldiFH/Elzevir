// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once (docs/specs/circulation/patron-batches.md; evolution
//! roadmap item W2-23), with fictitious patrons.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::circulation_settings::{
    Choice as Setting, ChoiceKey, ChoiceValue, CirculationSettingsCommand,
    CirculationSettingsStore, OptionSet,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput};
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, Choice, ChoiceRefusal, MAX_PATRONS, NewCategory, NewValue, Obstacle,
    PatronBatchCommand, PatronBatches, PatronChange, PatronFilter, Preview, SAMPLE, SLICE,
    change_all, undo_all,
};
use elzevir_app::patron_fields::{ExtraProblem, ExtraValue};
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronDeskError, PatronOutput, PatronRefusal,
    PatronUpdate, Retention,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{
    Enrolment, PatronCategoryId, PatronFieldId, PatronFieldOptionId, PatronId,
};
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

/// The patrons of the first category.
fn pupils() -> Choice {
    Choice::Filter(PatronFilter {
        category: Some(PatronCategoryId(1)),
        ..PatronFilter::default()
    })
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
        let day = date(2026, 6, 15);
        self.store
            .preview(CLERK, choice, change, day)
            .unwrap()
            .unwrap()
    }

    fn open(&self, asked: u32, change: &PatronChange) -> BatchId {
        let command = PatronBatchCommand::Open {
            asked,
            change: change.clone(),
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
    let seen = library.preview(&pupils(), &change);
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

    let batch = change_all(&library.store, CLERK, &seen.changing, change.clone(), at(0))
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
    let again = library.preview(&pupils(), &change);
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
    let ids = library.preview(&pupils(), &change).changing;
    assert_eq!(ids.len(), 1_040);
    let batch = change_all(&library.store, CLERK, &ids, change.clone(), at(0))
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

    let opened = library.open(1_040, &change);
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
    let first = change_all(&library.store, CLERK, &ids, change.clone(), at(0))
        .unwrap()
        .unwrap();
    let later = PatronChange::Expires(date(2030, 1, 1));
    let second = change_all(&library.store, CLERK, &[PatronId(2)], later.clone(), at(1))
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
    // Another page sends the numbers of the records.
    let sent = Choice::Patrons([9, 14, 7, 10, 7, 999].map(PatronId).to_vec());
    let seen = library.preview(&sent, &change);
    assert_eq!(seen.changing, [PatronId(7), PatronId(9)]);
    assert_eq!((seen.right, seen.gone), (1, 2));
    assert!(seen.not_found.is_empty());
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
        library
            .store
            .preview(CLERK, &pupils(), &change, NEXT_YEAR)
            .unwrap(),
        Err(ChoiceRefusal::TooMany(MAX_PATRONS + 1))
    );
    let batch = library.open(1, &change);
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
        change_all(&library.store, CLERK, &[], change.clone(), at(0)).unwrap(),
        None
    );
}

/// The change of category the tests make, with everything that comes from it.
fn teachers() -> PatronChange {
    PatronChange::Category(NewCategory {
        category: PatronCategoryId(2),
        expires: Some(NEXT_YEAR),
        notices: true,
        waiting: Some(PatronCategoryId(3)),
    })
}

impl Library {
    /// What the change does with a list of patrons, as the preview says it: how many change,
    /// were right already, and are left out for each reason.
    fn seen(&self, change: &PatronChange) -> (Vec<i64>, usize, Vec<(Obstacle, usize)>) {
        let everyone = Choice::Cards((1..=9).map(|i| format!("C{i}")).collect());
        let seen = self.preview(&everyone, change);
        (
            seen.changing.iter().map(|id| id.0).collect(),
            seen.right,
            seen.left_out.into_iter().collect(),
        )
    }

    fn change(&self, patrons: &[i64], change: &PatronChange) -> BatchId {
        let ids: Vec<PatronId> = patrons.iter().copied().map(PatronId).collect();
        change_all(&self.store, CLERK, &ids, change.clone(), at(0))
            .unwrap()
            .unwrap()
    }

    fn undo(&self, batch: BatchId) -> usize {
        undo_all(&self.store, CLERK, batch, at(60)).unwrap()
    }

    fn run(&self, sql: &str) {
        self.connection().execute_batch(sql).unwrap();
    }

    fn text(&self, sql: &str) -> String {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap()
    }

    /// The category, the end of the enrolment and the notices of a patron.
    fn standing(&self, patron: i64) -> String {
        self.text(&format!(
            "SELECT category_id || ' ' || expires || ' ' || (
                 SELECT coalesce(group_concat(kind || '/' || coalesce(days, '-') || '/' || digest
                                              || '/' || email || '/' || sms, ' '), 'none')
                 FROM (SELECT * FROM due_notice_preferences WHERE patron_id = {patron}
                       ORDER BY kind))
             FROM patrons WHERE id = {patron}"
        ))
    }

    /// Nine patrons of the first category with notices of their own, a second category with
    /// other notices, and a third where registrations wait.
    fn with_categories() -> Self {
        let library = Self::with(9);
        library.run(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (3, 'Em análise', 12);
             DELETE FROM due_notice_preferences;
             INSERT INTO due_notice_preferences (patron_id, kind, days, digest, email, sms)
                 SELECT id, 'ADVANCE', 3, 1, 0, 1 FROM patrons;
             INSERT INTO due_notice_preferences (category_id, kind, days, digest, email, sms)
                 VALUES (2, 'ADVANCE', 7, 0, 1, 0), (2, 'DUE', NULL, 0, 1, 1);",
        );
        library
    }
}

/// Item 22: the category goes with the end of the enrolment and the notices, and undoing
/// gives the three back.
#[test]
fn a_category_changes_with_what_comes_from_it_and_goes_back() {
    let library = Library::with_categories();
    let before = library.standing(1);
    assert_eq!(before, "1 2026-12-31 ADVANCE/3/1/0/1");
    let change = teachers();
    library.run("UPDATE patrons SET category_id = 2 WHERE id = 9");
    let (changing, right, left) = library.seen(&change);
    assert_eq!((changing, right, left), ((1..=8).collect(), 1, Vec::new()));
    let version = "SELECT CAST(row_version AS TEXT) FROM patrons WHERE id = 1";
    let first = library.text(version);

    let batch = library.change(&[1, 2, 9], &change);
    assert_eq!(
        library.standing(1),
        "2 2027-12-31 ADVANCE/7/0/1/0 DUE/-/0/1/1"
    );
    assert_ne!(library.text(version), first);
    assert_eq!(library.standing(3), before);
    assert_eq!(
        library.standing(9),
        "2 2026-12-31 ADVANCE/3/1/0/1",
        "a patron who was in the category keeps the end of theirs"
    );
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.total, page.to_undo, page.changed_since), (2, 2, 0));

    // The notices are part of what the batch wrote: another choice since stays.
    library.run("UPDATE due_notice_preferences SET sms = 1 WHERE patron_id = 2");
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.changed_since), (1, 1));
    assert_eq!(library.undo(batch), 1);
    assert_eq!(library.standing(1), before);
    assert_eq!(
        library.standing(2),
        "2 2027-12-31 ADVANCE/7/0/1/1 DUE/-/0/1/1"
    );
}

/// Item 22: what the library does not take from the new category stays, and it neither
/// counts as changed since nor goes back.
#[test]
fn a_category_alone_leaves_the_enrolment_and_the_notices() {
    let library = Library::with_categories();
    let change = PatronChange::Category(NewCategory {
        category: PatronCategoryId(2),
        expires: None,
        notices: false,
        waiting: None,
    });
    let batch = library.change(&[1], &change);
    assert_eq!(library.standing(1), "2 2026-12-31 ADVANCE/3/1/0/1");
    library.run(
        "UPDATE patrons SET expires = '2030-01-01' WHERE id = 1;
         DELETE FROM due_notice_preferences WHERE patron_id = 1;",
    );
    assert_eq!(library.undo(batch), 1);
    assert_eq!(library.standing(1), "1 2030-01-01 none");
}

/// Item 22: a registration that waits is not accepted, and a patron with a guarantor does
/// not go where nobody has one, neither when the batch goes nor when it comes back.
#[test]
fn a_category_leaves_out_who_waits_and_who_has_a_guarantor() {
    let library = Library::with_categories();
    library.run(
        "UPDATE patrons SET category_id = 3 WHERE id = 7;
         INSERT INTO patron_guarantors (guarantee_id, name, relationship)
             VALUES (8, 'Responsável Fictício', 'mãe');",
    );
    let change = teachers();
    let (changing, right, left) = library.seen(&change);
    assert_eq!(changing, [1, 2, 3, 4, 5, 6, 9]);
    assert_eq!(right, 0);
    assert_eq!(left, [(Obstacle::Waiting, 1), (Obstacle::Guarantor, 1)]);
    let batch = library.change(&(1..=9).collect::<Vec<_>>(), &change);
    assert!(library.standing(7).starts_with("3 "));
    assert!(library.standing(8).starts_with("1 "));

    // Once the category has guarantors, the patron goes; but the first one does not.
    library.run("UPDATE patron_categories SET guarantee = 1 WHERE id = 2");
    let (changing, _, left) = library.seen(&change);
    assert_eq!((changing, left), (vec![8], vec![(Obstacle::Waiting, 1)]));
    library.run(
        "INSERT INTO patron_guarantors (guarantee_id, name, relationship)
             VALUES (1, 'Responsável Fictício', 'pai');",
    );
    assert_eq!(library.undo(batch), 6);
    assert!(library.standing(1).starts_with("2 "));
    assert!(library.standing(2).starts_with("1 "));
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.changed_since), (0, 1));
}

/// Items 23 and 26: the branch goes and comes back, but not to a branch deleted since.
#[test]
fn a_branch_changes_and_goes_back_while_it_exists() {
    let library = Library::with(9);
    library.run(
        "INSERT INTO branches (id, name) VALUES (2, 'Leste'), (3, 'Oeste');
         UPDATE patrons SET branch_id = 3 WHERE id = 2;
         UPDATE patrons SET branch_id = 2 WHERE id = 3;",
    );
    let change = PatronChange::Branch(BranchId(2));
    let (changing, right, _) = library.seen(&change);
    assert_eq!((changing, right), (vec![1, 2, 4, 5, 6, 7, 8, 9], 1));
    let batch = library.change(&[1, 2, 3], &change);
    let branches = "SELECT group_concat(branch_id) FROM (SELECT * FROM patrons ORDER BY id)
                    WHERE id < 4";
    assert_eq!(library.text(branches), "2,2,2");
    library.run("DELETE FROM branches WHERE id = 3");
    assert_eq!(library.undo(batch), 1);
    assert_eq!(library.text(branches), "1,2,2");
}

impl Library {
    /// Nine patrons and four fields: a list, a text for the second category, a repeatable
    /// text and one with a value of each patron.
    fn with_fields() -> Self {
        let library = Self::with(9);
        library.run(
            "INSERT INTO patron_fields
                 (id, name, kind, repeatable, is_unique, required, opac_shown, searchable)
             VALUES (1, 'Turma', 3, 0, 0, 1, 0, 0), (2, 'Setor', 1, 0, 0, 0, 0, 0),
                    (3, 'Observação', 1, 1, 0, 0, 0, 0), (4, 'Matrícula', 1, 0, 1, 0, 0, 0);
             INSERT INTO patron_field_categories (field_id, category_id) VALUES (2, 2);
             INSERT INTO patron_field_options (id, field_id, label, position)
                 VALUES (1, 1, '7A', 1), (2, 1, '8A', 2);
             INSERT INTO patron_field_values (patron_id, field_id, option_id)
                 VALUES (1, 1, 1), (2, 1, 2), (3, 1, 1);
             INSERT INTO patron_field_values (patron_id, field_id, text)
                 VALUES (1, 3, 'um'), (1, 3, 'dois');",
        );
        library
    }

    fn held(&self, patron: i64, field: i64) -> String {
        self.text(&format!(
            "SELECT coalesce(group_concat(coalesce(option_id, text)), 'none')
             FROM (SELECT * FROM patron_field_values
                   WHERE patron_id = {patron} AND field_id = {field} ORDER BY id)"
        ))
    }
}

const fn field(field: i64, value: Option<ExtraValue>) -> PatronChange {
    PatronChange::Field(NewValue {
        field: PatronFieldId(field),
        value,
    })
}

/// Item 24: the value takes the place of every other, a patron of another category is left
/// out, and undoing brings back all there was.
#[test]
fn an_additional_field_is_filled_or_emptied_and_goes_back() {
    let library = Library::with_fields();
    let eighth = field(1, Some(ExtraValue::Option(PatronFieldOptionId(2))));
    let (changing, right, _) = library.seen(&eighth);
    assert_eq!((changing, right), (vec![1, 3, 4, 5, 6, 7, 8, 9], 1));
    let batch = library.change(&[1, 2, 3, 4], &eighth);
    assert_eq!(library.held(1, 1), "2");
    assert_eq!(library.held(4, 1), "2");
    library.run("DELETE FROM patron_field_values WHERE patron_id = 3");
    assert_eq!(library.undo(batch), 2);
    assert_eq!(
        (library.held(1, 1), library.held(4, 1)),
        ("1".into(), "none".into())
    );
    assert_eq!(library.held(3, 1), "none");

    let empty = field(3, None);
    let (changing, right, _) = library.seen(&empty);
    assert_eq!((changing, right), (vec![1], 8));
    let batch = library.change(&[1], &empty);
    assert_eq!(library.held(1, 3), "none");
    assert_eq!(library.undo(batch), 1);
    assert_eq!(library.held(1, 3), "um,dois");

    library.run("UPDATE patrons SET category_id = 2 WHERE id < 3");
    let sector = field(2, Some(ExtraValue::Text("Secretaria".to_owned())));
    let (changing, _, left) = library.seen(&sector);
    assert_eq!(
        (changing, left),
        (vec![1, 2], vec![(Obstacle::OtherCategory, 7)])
    );
}

/// Item 22: a batch that changes the category leaves the values of the fields of the former
/// one, an edit of the record keeps them, and undoing finds them.
#[test]
fn a_change_of_category_keeps_the_fields_of_the_former_one() {
    let library = Library::with_fields();
    library.run(
        "UPDATE patrons SET category_id = 2 WHERE id = 1;
         INSERT INTO patron_field_values (patron_id, field_id, text) VALUES (1, 2, 'Secretaria');",
    );
    let pupils = PatronChange::Category(NewCategory {
        category: PatronCategoryId(1),
        expires: None,
        notices: false,
        waiting: None,
    });
    let batch = library.change(&[1], &pupils);
    assert_eq!(library.held(1, 2), "Secretaria");
    let stored = library.store.patron(PatronId(1)).unwrap().unwrap();
    let mut fields = stored.fields;
    fields.phone = Some("4433221100".to_owned());
    fields.extra.retain(|extra| extra.field != PatronFieldId(2));
    let edit = PatronUpdate {
        sensitive: elzevir_app::patron_fields::SensitiveFields::default(),
        patron: PatronId(1),
        row_version: stored.row_version,
        category_notices: false,
        checked_on: None,
        erase: Vec::new(),
        fields,
    };
    let edit = PatronCommand::Update(Box::new(edit));
    library.store.apply(CLERK, edit).unwrap();
    assert_eq!(library.held(1, 2), "Secretaria");
    assert_eq!(library.undo(batch), 1);
    assert_eq!(library.held(1, 2), "Secretaria");
}

/// Item 26: a value that no longer fits its field is not given back.
#[test]
fn a_value_that_no_longer_fits_is_not_given_back() {
    let library = Library::with_fields();
    let eighth = field(1, Some(ExtraValue::Option(PatronFieldOptionId(2))));
    let batch = library.change(&[1, 4], &eighth);
    library.run(
        "DELETE FROM patron_field_values WHERE option_id = 1;
         DELETE FROM patron_field_options WHERE id = 1;",
    );
    assert_eq!(library.undo(batch), 1, "only who had none");
    assert_eq!(
        (library.held(1, 1), library.held(4, 1)),
        ("2".into(), "none".into())
    );

    let batch = library.change(&[1], &field(3, None));
    library.run("UPDATE patron_fields SET repeatable = 0 WHERE id = 3");
    assert_eq!(library.undo(batch), 0);
    library.run("UPDATE patron_fields SET repeatable = 1, is_unique = 1 WHERE id = 3");
    let page = library.store.batch(batch, 1).unwrap().unwrap();
    assert_eq!((page.to_undo, page.changed_since), (0, 1));
}

/// Item 24 and edge case 8: a change to what does not exist, or a value the field does not
/// take, opens no batch; one deleted while the batch runs stops it.
#[test]
fn a_change_that_cannot_be_is_refused() {
    let library = Library::with_fields();
    let refused = |change| {
        library.refusal(PatronBatchCommand::Open {
            asked: 1,
            change,
            at: at(0),
        })
    };
    let text = || Some(ExtraValue::Text("x".to_owned()));
    let mut elsewhere = NewCategory {
        category: PatronCategoryId(8),
        expires: None,
        notices: false,
        waiting: None,
    };
    let unknown = PatronChange::Category(elsewhere.clone());
    assert_eq!(refused(unknown), PatronRefusal::UnknownCategory);
    assert_eq!(
        refused(PatronChange::Branch(BranchId(8))),
        PatronRefusal::UnknownBranch
    );
    assert_eq!(refused(field(8, None)), PatronRefusal::UnknownField);
    for (number, value, problem) in [
        (1, None, ExtraProblem::Missing),
        (1, text(), ExtraProblem::Invalid),
        (4, text(), ExtraProblem::Taken),
    ] {
        assert_eq!(
            refused(field(number, value)),
            PatronRefusal::BadExtra(PatronFieldId(number), problem)
        );
    }
    assert_eq!(library.count("SELECT count(*) FROM operation_batches"), 0);

    library.run(
        "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (5, 'De passagem', 1)",
    );
    elsewhere.category = PatronCategoryId(5);
    let batch = library.open(1, &PatronChange::Category(elsewhere));
    library.run("DELETE FROM patron_categories WHERE id = 5");
    assert_eq!(
        library.refusal(PatronBatchCommand::Change {
            batch,
            patrons: vec![PatronId(1)],
            last: true,
            at: at(1),
        }),
        PatronRefusal::UnknownCategory
    );
}

/// What the preview says is what the daily run does the next day (item 8a).
#[test]
fn the_run_anonymizes_as_many_as_the_preview_counted() {
    let library = Library::with(5);
    let day = date(2026, 12, 28);
    let ends = date(2016, 12, 31);
    let change = PatronChange::Expires(ends);
    // One owes, and one was here after the day the run looks at, in a library that keeps it.
    let row_version = library.store.circulation_row().unwrap().row_version;
    let counts = CirculationSettingsCommand::Save {
        choice: Setting(ChoiceKey::PatronActivity),
        value: ChoiceValue::OptionSet(OptionSet::from_text("check_out").unwrap()),
        row_version,
        reason: None,
    };
    let saved = library
        .store
        .submit(WriteCommand::CirculationSettings(counts));
    saved.unwrap().wait().unwrap();
    library
        .connection()
        .execute_batch(
            "INSERT INTO account_lines (patron_id, debit_type, status, amount, outstanding,
                 created_at, updated_at)
             VALUES (1, 'MANUAL', 'RETURNED', 500, 500, '2026-12-01T10:00:00Z',
                 '2026-12-01T10:00:00Z');
             UPDATE patrons SET last_active_on = '2026-12-20' WHERE id = 2;",
        )
        .unwrap();
    let preview = library.preview(&pupils(), &change);
    assert_eq!(preview.changing.len(), 5);
    let cutoff = date(2025, 12, 29);
    let counted = library
        .store
        .would_be_anonymized(&preview.changing, cutoff)
        .unwrap();
    assert_eq!(counted, 3);
    change_all(&library.store, CLERK, &preview.changing, change, at(0)).unwrap();
    let run = PatronCommand::ApplyRetention {
        today: day.tomorrow().unwrap(),
        retention: Retention {
            anonymize_expired_days: Some(365),
            ..Retention::default()
        },
    };
    let Ok(PatronOutput::RetentionApplied(applied)) = library.store.apply(CLERK, run) else {
        panic!("not applied");
    };
    assert_eq!(applied.anonymized, counted);
}
