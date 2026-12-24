// SPDX-License-Identifier: GPL-3.0-or-later
//! The saved reports of the acceptance corpus that phases R1 and R2 answer, run whole over a small
//! fictional library (docs/specs/operations/report-acceptance-corpus.md).

use elzevir_app::description::concept;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::ready::Ready;
use elzevir_app::reports::run::{Asked, DEADLINE};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::StaffId;
use elzevir_domain::item_note::ItemNotes;
use elzevir_domain::statement::{Description, EntityKind, EntityRef};
use serde_json::Value;

use super::{corpus, run};

/// Five Items of three Instances: a book whose Items differ in every way the reports look
/// at, a recording, and a Work with almost nothing recorded.
fn library() -> (tempfile::TempDir, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("corpus.db");
    let db = crate::schema::open_writer(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'author', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'staff_interface'), (7, 'report_studio'), (7, 'cataloguing'),
            (7, 'operate_desk');
         INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1);
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adult', 12);
         INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
            VALUES (1, 'P1', 'Fictional', 1, 1, '2024-01-01', '2030-01-01');
         INSERT INTO sublocations (id, branch_id, name) VALUES (1, 1, 'Tower');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         DELETE FROM item_status_names;
         INSERT INTO item_status_names (kind, number, label) VALUES ('withdrawn', 1, 'Worn out');
         INSERT INTO agents (id, kind, heading) VALUES (1, 1, 'Lima, Ada'), (2, 1, 'Souza, Rui');
         INSERT INTO works (id, title, classification) VALUES
            (100, 'Rios', '869.3'), (101, 'Cantos', '780'), (102, 'Sem dados', NULL);
         INSERT INTO contributions (work_id, position, agent_id, is_primary) VALUES
            (100, 0, 2, 0), (100, 1, 1, 1), (101, 0, 2, 1);
         INSERT INTO instances (id, work_id, title, place, publisher, date, extent) VALUES
            (200, 100, 'Rios', 'Recife', 'Casa Azul', 'c1998', '120 p.'),
            (201, 101, 'Cantos', NULL, 'Som', '[2005?]', NULL),
            (202, 102, 'Sem dados', NULL, NULL, 's.d.', NULL);
         INSERT INTO instance_identifiers (instance_id, position, kind, value) VALUES
            (200, 0, 1, '9780306406157');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            sublocation_id, call_number, withdrawn, acquired_on, last_seen,
                            price_cents) VALUES
            (1, 200, 'A1', 1, 1, 1, NULL, '869.3 L732r', 0, '2024-02-10', '2026-03-01', 4590),
            (2, 200, 'A2', 1, 2, 1, 1, '869.12 L732r', 1, '2023-01-05', '2025-12-31', NULL),
            (3, 200, NULL, 2, 2, 1, NULL, NULL, 0, NULL, NULL, NULL),
            (4, 201, 'B1', 2, 2, 1, NULL, '780 S725c', 0, '2025-07-01', '2026-01-01', 0),
            (5, 202, '', 1, 1, 1, NULL, '1000', 0, '2020-01-01', NULL, NULL);
         INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site, renewals) VALUES
            (4, 1, 1, '2026-03-10T10:00:00-03:00', '2026-03-24T23:59:00-03:00', 0, 0);
         INSERT INTO returned_loans (item_id, branch_id, issued_at, due, on_site, returned_at,
                                     return_branch_id, renewals) VALUES
            (2, 1, '2025-12-01T10:00:00-03:00', '2025-12-15T23:59:00-03:00', 0,
             '2025-12-20T09:00:00-03:00', 1, 2),
            (2, 1, '2025-12-29T10:00:00-03:00', '2026-01-15T23:59:00-03:00', 0,
             '2025-12-31T09:00:00-03:00', 1, 1);",
    )
    .unwrap();
    let describe = |entity, id, classes: &[&str], statements| {
        let described = Description {
            classes: classes.iter().map(|class| (*class).to_owned()).collect(),
            statements,
        };
        crate::statements::store_description(&db, EntityRef { entity, id }, &described).unwrap();
    };
    let text = concept("content", "contentTypes", "txt");
    describe(EntityKind::Work, 100, &["Text"], vec![text]);
    describe(EntityKind::Work, 101, &["Audio"], Vec::new());
    let volume = concept("carrier", "carriers", "nc");
    describe(EntityKind::Instance, 200, &["Print"], vec![volume]);
    let notes = ItemNotes {
        public: Some("Signed".to_owned()),
        staff: Some("Water damage".to_owned()),
    };
    describe(EntityKind::Item, 2, &[], notes.set_on(&[]));
    (dir, db)
}

fn sheet(body: &Value, answers: &[Given]) -> Vec<String> {
    let (dir, _db) = library();
    sheet_of(&dir, body, answers)
}

/// The report as a sheet, one text a line, with its total checked.
fn sheet_of(dir: &tempfile::TempDir, body: &Value, answers: &[Given]) -> Vec<String> {
    let report = open(&body.to_string()).unwrap();
    let answers: Vec<_> = answers.iter().map(|given| vec![given.clone()]).collect();
    let asked = Asked {
        filled: Filled {
            report: &report,
            answers: &answers,
            today: jiff::civil::date(2026, 3, 15),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        },
        skip: 0,
        most: 200,
    };
    let mut reader = crate::schema::open_reader(&dir.path().join("corpus.db")).unwrap();
    let page = run::page(&mut reader, StaffId(7), asked, DEADLINE).unwrap();
    assert_eq!(page.total, page.lines.len() as u64);
    let cell = |cell: &Option<Cell>| match cell {
        None => "-".to_owned(),
        Some(Cell::Integer(number)) => number.to_string(),
        Some(Cell::Text(text)) => text.clone(),
        Some(other) => format!("{other:?}"),
    };
    (page.lines.iter())
        .map(|line| line.iter().map(cell).collect::<Vec<_>>().join(" | "))
        .collect()
}

fn texts(from: &str, to: &str) -> [Given; 2] {
    [from, to].map(|text| Given::Text(text.to_owned()))
}

#[test]
fn c_01_lists_every_item_newest_accession_first() {
    // The Item without a call number shows the classification of its Work. What it is comes
    // as the number of its kind, which the screen names: text 1 on paper 1, audio 3.
    assert_eq!(
        sheet(&corpus::c_01(), &[]),
        [
            "Cantos | Souza, Rui | - | 3 | - | 780 S725c | - | Som | B1 | West | 2025-07-01 | 1",
            "Rios | Lima, Ada | 9780306406157 | 1 | 1 | 869.3 L732r | Recife | Casa Azul | A1 | East | 2024-02-10 | 0",
            "Rios | Lima, Ada | 9780306406157 | 1 | 1 | 869.12 L732r | Recife | Casa Azul | A2 | East | 2023-01-05 | 0",
            "Sem dados | - | - | - | - | 1000 | - | - | - | East | 2020-01-01 | 0",
            "Rios | Lima, Ada | 9780306406157 | 1 | 1 | 869.3 | Recife | Casa Azul | - | West | - | 0",
        ]
    );
}

#[test]
fn c_02_lists_the_works_in_a_range_of_record_numbers() {
    let between = |from, to| sheet(&corpus::c_02(), &[from, to].map(Given::Number));
    assert_eq!(
        between(100, 101),
        ["100 | Rios | 869.3", "101 | Cantos | 780"]
    );
    assert_eq!(between(102, 900), ["102 | Sem dados | -"]);
    assert!(between(101, 100).is_empty());
}

#[test]
fn c_07_lists_the_withdrawn_items_with_both_branches_and_both_notes() {
    assert_eq!(
        sheet(&corpus::c_07(), &[]),
        [
            "Rios | Lima, Ada | A2 | 869.12 L732r | 1 | East | West | Tower | 0 | Signed | Water damage | 2023-01-05"
        ]
    );
}

#[test]
fn c_13_lists_the_items_with_no_barcode_or_an_empty_one() {
    assert_eq!(
        sheet(&corpus::c_13(), &[]),
        ["3 | Rios | -", "5 | Sem dados | 1000"]
    );
}

#[test]
fn c_14_lists_the_items_not_seen_since_a_day_or_never() {
    let since = Given::Day(jiff::civil::date(2026, 1, 1));
    assert_eq!(
        sheet(&corpus::c_14(), &[since]),
        [
            "- | Rios | -",
            "- | Sem dados | -",
            "A2 | Rios | 2025-12-31"
        ]
    );
}

#[test]
fn c_17_shows_every_item_in_full() {
    let lines = sheet(&corpus::c_17(), &[]);
    let columns: Vec<_> = lines.iter().map(|line| line.split(" | ").count()).collect();
    assert_eq!(columns, [46; 5]);
    assert_eq!(
        lines[1],
        "2 | A2 | - | 869.12 L732r | - | Regular | East | West | Tower | - | 2023-01-05 | \
         2025-12-31 | - | - | - | - | - | - | Worn out | - | - | 0 | Signed | Water damage | 0 | 2 | 200 | \
         Rios | - | Recife | Casa Azul | c1998 | 1998 | 120 p. | - | 9780306406157 | - | 1 | 1 | \
         100 | Rios | Lima, Ada | 869.3 | - | - | 3"
    );
}

#[test]
fn c_21_lists_a_stretch_of_the_shelf() {
    // As text, "1000" would come before "780", and "869.12" before "869.3" by its digits.
    assert_eq!(
        sheet(&corpus::c_21(), &texts("780", "869.2")),
        [
            "780 S725c | Cantos | Souza, Rui | B1",
            "869.12 L732r | Rios | Lima, Ada | A2"
        ]
    );
}

#[test]
fn c_23_lists_what_was_published_between_two_years() {
    let between = |from, to| sheet(&corpus::c_23(), &[from, to].map(Given::Number));
    assert_eq!(
        between(1990, 2005),
        [
            "1998 | Rios | Lima, Ada | Casa Azul",
            "2005 | Cantos | Souza, Rui | Som"
        ]
    );
    assert!(between(1999, 2004).is_empty());
}

fn ready(ready: Ready) -> Value {
    serde_json::from_str(ready.definition()).unwrap()
}

#[test]
fn c_16_counts_the_works_of_each_author_once() {
    let (dir, db) = library();
    // The second is named twice in one Work, as author and as translator, and the third
    // files under its letter without the accent.
    db.execute_batch(
        "INSERT INTO agents (id, kind, heading) VALUES
            (3, 1, 'Ávila, Bia'), (4, 1, 'Sem obras');
         INSERT INTO contributions (work_id, position, agent_id, is_primary) VALUES
            (100, 2, 2, 0), (102, 0, 3, 1);",
    )
    .unwrap();
    assert_eq!(
        sheet_of(&dir, &ready(Ready::Authors), &[]),
        ["Ávila, Bia | 1", "Lima, Ada | 1", "Souza, Rui | 2"]
    );
}

#[test]
fn c_24_ranks_the_50_publishers_with_the_most_titles() {
    let (dir, db) = library();
    // Publisher n has n Instances, besides the two of the library and one with none.
    db.execute_batch(
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 60),
              m(i) AS (SELECT i FROM n)
         INSERT INTO instances (work_id, title, publisher)
         SELECT 102, 'T', printf('House %02d', n.i) FROM n JOIN m ON m.i <= n.i;
         INSERT INTO instances (work_id, title, publisher) VALUES (102, 'T', '');",
    )
    .unwrap();
    let lines = sheet_of(&dir, &ready(Ready::Publishers), &[]);
    let expected: Vec<_> = (11..=60)
        .rev()
        .map(|n| format!("House {n:02} | {n}"))
        .collect();
    assert_eq!(lines, expected);
}
