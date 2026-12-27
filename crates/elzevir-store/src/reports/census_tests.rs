// SPDX-License-Identifier: GPL-3.0-or-later
//! The ready reports of the Brazilian census of higher education, over a small fictional
//! library with one case for each rule of the manual
//! (docs/specs/operations/official-reports.md).

use elzevir_app::description::concept;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, DEADLINE};
use elzevir_app::reports::studio::Cell;
use elzevir_app::staff::StaffId;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};
use jiff::civil::date;

use super::corpus::ready;
use super::run;

/// Each Work is named by what it is in the count.
fn library() -> (tempfile::TempDir, rusqlite::Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("census.db");
    let db = crate::schema::open_writer(&path).unwrap();
    db.execute_batch(
        "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'author', 'x');
         INSERT INTO staff_permissions (staff_id, permission) VALUES
            (7, 'staff_interface'), (7, 'report_studio'), (7, 'operate_desk');
         INSERT INTO branches (id, name) VALUES (1, 'Central'), (2, 'Law'), (3, 'Closed');
         INSERT INTO report_branch_grants (staff_id, branch_id) VALUES (7, 1), (7, 2);
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO works (id, title) VALUES
            (100, 'Book'), (101, 'Serial'), (102, 'Described thesis'), (103, 'Thesis by genre'),
            (104, 'Record'), (105, 'Map'), (106, 'Nothing said'), (107, 'E-book'),
            (108, 'Text on nothing'), (109, 'Audiobook online'), (110, 'Text on a disc');
         INSERT INTO instances (id, work_id, title) VALUES
            (200, 100, 'Book'), (201, 100, 'Book, second edition'), (202, 101, 'Serial'),
            (203, 102, 'Described thesis'), (204, 103, 'Thesis by genre'), (205, 104, 'Record'),
            (206, 105, 'Map'), (207, 106, 'Nothing said'), (208, 107, 'E-book'),
            (209, 108, 'Text on nothing'), (210, 109, 'Audiobook online'),
            (211, 110, 'Text on a disc'), (212, 100, 'Book, bought later'),
            (213, 100, 'Book, gone before'), (214, 100, 'Book, gone after'),
            (215, 100, 'Book, lost'), (216, 107, 'E-book, another');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            withdrawn, withdrawn_on, lost, lost_on, acquired_on) VALUES
            -- Three copies in two libraries: one title in each.
            (1, 200, 'A1', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (2, 200, 'A2', 1, 2, 1, 0, NULL, 0, NULL, NULL),
            (3, 200, 'A3', 2, 2, 1, 0, NULL, 0, NULL, '2025-12-31'),
            (4, 201, 'A4', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            -- Two issues of one serial.
            (5, 202, 'B1', 1, 1, 1, 0, NULL, 0, NULL, '2024-01-01'),
            (6, 202, 'B2', 1, 1, 1, 0, NULL, 0, NULL, '2024-02-01'),
            (7, 203, 'C1', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (8, 204, 'C2', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (9, 205, 'D1', 2, 2, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (10, 206, 'D2', 2, 2, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (11, 207, 'E1', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (12, 209, 'E2', 2, 2, 1, 0, NULL, 0, NULL, '2020-01-01'),
            (13, 211, 'F1', 1, 1, 1, 0, NULL, 0, NULL, '2020-01-01'),
            -- On December 31, 2025 only the third of these was in the library.
            (14, 212, 'G1', 2, 2, 1, 0, NULL, 0, NULL, '2026-01-02'),
            (15, 213, 'G2', 2, 2, 1, 1, '2025-06-01', 0, NULL, '2020-01-01'),
            (16, 214, 'G3', 2, 2, 1, 1, '2026-02-01', 0, NULL, '2020-01-01'),
            (17, 215, 'G4', 2, 2, 1, 0, NULL, 1, NULL, '2020-01-01');
         INSERT INTO returned_loans (item_id, branch_id, issued_at, due, on_site, returned_at,
                                     return_branch_id, renewals) VALUES
            (1, 1, '2024-12-31T20:00:00-03:00', '2025-01-15T23:59:00-03:00', 0,
             '2025-01-02T09:00:00-03:00', 1, 0),
            (1, 1, '2025-01-01T08:00:00-03:00', '2025-01-15T23:59:00-03:00', 0,
             '2025-02-02T09:00:00-03:00', 1, 4),
            (2, 1, '2025-05-05T08:00:00-03:00', '2025-05-05T23:59:00-03:00', 1,
             '2025-05-05T09:00:00-03:00', 1, 0),
            (3, 2, '2025-12-31T21:30:00-03:00', '2026-01-15T23:59:00-03:00', 0,
             '2026-01-02T09:00:00-03:00', 2, 0),
            (3, 3, '2025-06-06T08:00:00-03:00', '2025-06-15T23:59:00-03:00', 0,
             '2025-06-07T09:00:00-03:00', 1, 0);",
    )
    .unwrap();
    describe_all(&db);
    a_book_of_a_partner(&db);
    (dir, db)
}

/// A printed text that is in the library for a while, and is of another library. No report
/// of what the library has counts it (docs/specs/circulation/interlibrary-loan.md, item 33).
fn a_book_of_a_partner(db: &rusqlite::Connection) {
    db.execute_batch(
        "INSERT INTO partner_libraries (id, name, lends_books, sends_copies)
             VALUES (1, 'Another library', 1, 0);
         INSERT INTO works (id, title) VALUES (120, 'Book of another library');
         INSERT INTO instances (id, work_id, title) VALUES (220, 120, 'Book of another library');
         INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id,
                            acquired_on)
             VALUES (20, 220, 'ILL-1', 1, 1, 1, '2020-01-01');
         INSERT INTO interlibrary_requests (id, direction, kind, state, partner_id, branch_id,
                                            title, searched, asked_on)
             VALUES (1, 'ours', 'loan', 'received', 1, 1, 'Book of another library', '',
                     '2025-01-01');
         INSERT INTO interlibrary_arrivals (request_id, item_id, instance_id, barcode,
                                            received_on)
             VALUES (1, 20, 220, 'ILL-1', '2025-01-02');",
    )
    .unwrap();
    for (entity, id, class) in [
        (EntityKind::Work, 120, "Text"),
        (EntityKind::Instance, 220, "Print"),
    ] {
        let described = Description {
            classes: vec![class.to_owned()],
            statements: Vec::new(),
        };
        crate::statements::store_description(db, EntityRef { entity, id }, &described).unwrap();
    }
}

/// What each Work and each Instance of the library is.
fn describe_all(db: &rusqlite::Connection) {
    let describe = |entity, id, class: &str, statements| {
        let described = Description {
            classes: (!class.is_empty())
                .then(|| class.to_owned())
                .into_iter()
                .collect(),
            statements,
        };
        crate::statements::store_description(db, EntityRef { entity, id }, &described).unwrap();
    };
    let genre = Statement {
        property: "genreForm".to_owned(),
        value: Value::Iri("http://id.loc.gov/authorities/genreForms/gf2014026039".to_owned()),
    };
    let dissertation = Statement {
        property: "dissertation".to_owned(),
        value: Value::Resource(elzevir_domain::statement::Resource {
            class: "Dissertation".to_owned(),
            label: Some("Fictional course".to_owned()),
            statements: Vec::new(),
        }),
    };
    for (work, class, statements) in [
        (100, "Text", vec![]),
        (101, "Serial", vec![]),
        (102, "Text", vec![dissertation]),
        (103, "Text", vec![genre]),
        (104, "Audio", vec![]),
        (105, "Cartography", vec![]),
        (107, "Text", vec![]),
        (108, "Text", vec![]),
        (109, "Audio", vec![]),
        (110, "Text", vec![]),
    ] {
        describe(EntityKind::Work, work, class, statements);
    }
    for printed in [200, 201, 202, 203, 204, 206, 212, 213, 214, 215] {
        describe(EntityKind::Instance, printed, "Print", vec![]);
    }
    for online in [208, 210, 216] {
        describe(EntityKind::Instance, online, "Electronic", vec![]);
    }
    let disc = |id, code| {
        let carrier = concept("carrier", "carriers", code);
        describe(EntityKind::Instance, id, "", vec![carrier]);
    };
    disc(205, "sd");
    disc(211, "vd");
}

/// The lines of a ready report, one text a line.
fn lines(name: &str, answers: &[Given]) -> Vec<String> {
    let (dir, _db) = library();
    let report = open(&ready(name).to_string()).unwrap();
    let answers: Vec<_> = answers.iter().map(|given| vec![given.clone()]).collect();
    let asked = Asked {
        filled: Filled {
            report: &report,
            answers: &answers,
            today: date(2026, 3, 15),
            funds: elzevir_domain::acquisitions::totals::FundValues::default(),
        },
        skip: 0,
        most: 200,
    };
    let mut reader = crate::schema::open_reader(&dir.path().join("census.db")).unwrap();
    let page = run::page(&mut reader, StaffId(7), asked, DEADLINE).unwrap();
    let cell = |cell: &Option<Cell>| match cell {
        None => "-".to_owned(),
        Some(Cell::Integer(number)) => number.to_string(),
        Some(Cell::Text(text)) => text.clone(),
        Some(other) => format!("{other:?}"),
    };
    (page.lines.iter())
        .chain(&page.totals)
        .map(|line| line.iter().map(cell).collect::<Vec<_>>().join(" | "))
        .collect()
}

fn on_the_day() -> [Given; 1] {
    [Given::Day(date(2025, 12, 31))]
}

#[test]
fn a_printed_book_counts_once_in_each_library_whatever_its_copies() {
    // Central: two editions. Law: a copy of the first, and the one withdrawn after the day.
    assert_eq!(
        lines("census-printed-books", &on_the_day()),
        ["Central | 2", "Law | 2"]
    );
}

#[test]
fn a_serial_counts_once_whatever_its_issues() {
    assert_eq!(
        lines("census-printed-serials", &on_the_day()),
        ["Central | 1"]
    );
}

#[test]
fn the_other_materials_are_neither_text_nor_serial_nor_thesis() {
    assert_eq!(lines("census-other-titles", &on_the_day()), ["Law | 2"]);
}

#[test]
fn the_electronic_titles_are_told_apart_by_content() {
    // Text 1: two e-books. Audio 3: the one online.
    assert_eq!(
        lines("census-online-titles", &[]),
        ["1 | 2", "3 | 1", "- | 3"]
    );
}

#[test]
fn what_no_count_has_is_in_the_list_to_check() {
    assert_eq!(
        lines("census-titles-to-check", &on_the_day()),
        [
            "207 | Nothing said | E1 | Central | - | -",
            "211 | Text on a disc | F1 | Central | 1 | 3",
            "209 | Text on nothing | E2 | Law | 1 | -"
        ]
    );
}

#[test]
fn a_loan_to_take_home_counts_by_the_day_it_was_made() {
    // Neither the renewals, nor the use inside the library, nor the last night of the year
    // before; the branch not granted to the account is out.
    let year = [date(2025, 1, 1), date(2025, 12, 31)].map(Given::Day);
    assert_eq!(
        lines("census-home-loans", &year),
        ["Central | 1", "Law | 1", "- | 2"]
    );
}

/// The three counts and the list to check divide the titles each library had on the day: none is in two, and
/// what is in none is a thesis, was not in the library, or is of another library.
#[test]
fn every_title_of_the_day_is_in_one_place() {
    let (_dir, db) = library();
    let held: i64 = db
        .query_row(
            "SELECT count(*) FROM (SELECT DISTINCT home_branch, instance_id FROM items
              WHERE id NOT IN (14, 15, 17, 20))",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let total = |name: &str, answers: &[Given]| -> i64 {
        (lines(name, answers).iter())
            .map(|line| line.rsplit(" | ").next().unwrap().parse::<i64>().unwrap())
            .sum()
    };
    let counted: i64 = [
        "census-printed-books",
        "census-printed-serials",
        "census-other-titles",
    ]
    .iter()
    .map(|name| total(name, &on_the_day()))
    .sum();
    let to_check = lines("census-titles-to-check", &on_the_day()).len();
    let theses = 2;
    assert_eq!(counted + i64::try_from(to_check).unwrap() + theses, held);
}
