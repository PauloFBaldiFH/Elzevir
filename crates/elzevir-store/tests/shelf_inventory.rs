// SPDX-License-Identifier: GPL-3.0-or-later
//! Live inventory at the shelf (docs/specs/catalog/inventory.md, section 6).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    reason = "integration test: helper functions fail the test on error, and the fixture's nine Items are known"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, OptionName,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::inventory::{InventoryArea, InventoryFilters};
use elzevir_app::item_status::StatusKind;
use elzevir_app::shelf_inventory::{
    ShelfCounts, ShelfInventories, ShelfInventoryCommand, ShelfInventoryError,
    ShelfInventoryOutput, ShelfInventoryRefusal, ShelfPlan, ShelfReading, ShelfScan,
    ShelfSessionId,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::inventory::InventoryProblem::{
    CheckedOut, OutOfOrder, SetAside, UnknownBarcode, WasLost, Withdrawn, WrongPlace,
};
use elzevir_domain::shelf_order::ShelfScheme;
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");
/// The two people of the tests.
const ANA: StaffId = StaffId(1);
const RUI: StaffId = StaffId(2);
/// The shelf: the call number of each Item, by its place in the fixture.
const SHELF: [&str; 9] = [
    "869.1 A", "869.2 B", "869.3 C", "869.4 D", "869.5 E", "900 X", "869.6 F", "869.7 G", "869.8 H",
];

fn library(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes.branches.into_iter().map(|c| (CodeTable::Branch, c));
    let types = codes
        .item_types
        .into_iter()
        .map(|c| (CodeTable::ItemType, c));
    let names = branches
        .chain(types)
        .map(|(table, code)| NamedCode {
            table,
            name: code.clone(),
            code,
        })
        .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(names)))
        .unwrap()
        .wait()
        .unwrap();
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    store
}

/// A shelf of one branch with the nine Items of [`SHELF`], with the barcodes `L0` to `L8`:
/// `L3` is lost, `L4` withdrawn, `L6` on loan and `L7` set aside for a hold.
fn shelf(dir: &tempfile::TempDir) -> BranchId {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT INTO branches (name) VALUES ('Branch East');
             INSERT INTO staff_accounts (id, login, password_hash)
             VALUES (1, 'ana', 'x'), (2, 'rui', 'x');
             INSERT INTO staff_permissions (staff_id, permission)
             VALUES (1, 'cataloguing'), (1, 'staff_interface'),
                    (2, 'cataloguing'), (2, 'staff_interface');",
        )
        .unwrap();
    let branch: i64 = connection
        .query_row(
            "SELECT id FROM branches WHERE name = 'Branch East'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let ids: Vec<i64> = connection
        .prepare("SELECT id FROM items ORDER BY id LIMIT 9")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for (n, call_number) in SHELF.iter().enumerate() {
        connection
            .execute(
                "UPDATE items SET home_branch = ?2, holding_branch = ?2, call_number = ?3,
                        barcode = ?4, lost = ?5, withdrawn = ?6, last_seen = NULL
                 WHERE id = ?1",
                rusqlite::params![
                    ids[n],
                    branch,
                    call_number,
                    format!("L{n}"),
                    i64::from(n == 3),
                    i64::from(n == 4)
                ],
            )
            .unwrap();
    }
    connection
        .execute_batch(
            "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Adults', 12);
             INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
                 SELECT 5, 'F1', 'Fictional', home_branch, 1,
                        '2026-01-01', '2027-01-01'
                 FROM items WHERE barcode = 'L6';
             INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
                 SELECT id, 5, home_branch, '2026-12-01', '2027-01-01', 0
                 FROM items WHERE barcode = 'L6';
             INSERT INTO holds (patron_id, instance_id, item_id, pickup_id, priority, placed_on,
                                created_at, found, waiting_since)
                 SELECT 5, instance_id, id, home_branch, 0, '2026-12-01', '2026-12-01', 'W',
                        '2026-12-02'
                 FROM items WHERE barcode = 'L7';",
        )
        .unwrap();
    BranchId(branch)
}

/// `869` to `869` on the branch, in Dewey order.
fn plan(branch: BranchId) -> ShelfPlan {
    ShelfPlan {
        area: InventoryArea {
            branch: Some(branch),
            call_number_from: Some("869".to_owned()),
            ..InventoryArea::default()
        },
        scheme: ShelfScheme::Dewey,
        filters: InventoryFilters::default(),
    }
}

fn opened(store: &ElzevirStore, plan: ShelfPlan) -> ShelfSessionId {
    let command = ShelfInventoryCommand::Open(Box::new(plan));
    let ShelfInventoryOutput::Opened(id) = store.change_shelf_inventory(ANA, command).unwrap()
    else {
        panic!("not opened");
    };
    id
}

fn scan(
    store: &ElzevirStore,
    who: StaffId,
    session: ShelfSessionId,
    (key, barcode): (&str, &str),
) -> Result<(ShelfReading, ShelfCounts), ShelfInventoryError> {
    let command = ShelfInventoryCommand::Read(ShelfScan {
        desk: None,
        session,
        key: key.to_owned(),
        barcode: barcode.to_owned(),
        at: "2026-12-22T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
    });
    match store.change_shelf_inventory(who, command)? {
        ShelfInventoryOutput::Read(reading, counts) => Ok((*reading, counts)),
        other => panic!("not a reading: {other:?}"),
    }
}

/// `last_seen` of the Item with `barcode`, without its time, and whether it is lost.
fn seen(store: &ElzevirStore, barcode: &str) -> (Option<String>, bool) {
    store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT substr(last_seen, 1, 10), lost <> 0 FROM items WHERE barcode = ?1",
                [barcode],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
        })
        .unwrap()
}

/// Items 17, 18 and 22: each book is answered at once, and marked as seen.
#[test]
fn each_reading_says_what_is_wrong_with_the_book() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    let read = |barcode: &str| scan(&store, ANA, session, (barcode, barcode)).unwrap();
    for (barcode, problems) in [
        ("L0", vec![]),
        ("L2", vec![]),
        ("L1", vec![OutOfOrder]),
        ("l3", vec![WasLost]),
        ("L4", vec![Withdrawn]),
        ("L5", vec![WrongPlace]),
        ("L6", vec![CheckedOut]),
        ("L7", vec![SetAside]),
        ("L8", vec![]),
        ("NOPE", vec![UnknownBarcode]),
    ] {
        let (reading, _) = read(barcode);
        assert_eq!(reading.problems, problems, "{barcode}");
        assert_eq!(reading.found.is_some(), barcode != "NOPE");
        // Only a book out of order is told where it goes.
        let between = reading
            .neighbors
            .map(|n| [n.last, n.before, n.after].map(|book| book.unwrap().call_number));
        let expected = (barcode == "L1").then(|| [SHELF[2], SHELF[0], SHELF[2]].map(String::from));
        assert_eq!(between, expected, "{barcode}");
        let marked = !["L4", "NOPE"].contains(&barcode);
        if barcode != "NOPE" {
            let barcode = barcode.to_uppercase();
            let day = marked.then(|| "2026-12-22".to_owned());
            assert_eq!(seen(&store, &barcode), (day, false), "{barcode}");
        }
    }
    let page = store.shelf_session(session).unwrap().unwrap();
    assert_eq!(
        page.session.counts,
        ShelfCounts {
            read: 10,
            attention: 7
        }
    );
    assert_eq!(page.session.places, ["Branch East"]);
    assert_eq!(page.session.opened_by.as_deref(), Some("ana"));
    let latest: Vec<&str> = page.latest.iter().map(|r| r.barcode.as_str()).collect();
    assert_eq!(latest[..3], ["NOPE", "L8", "L7"]);
    // The book on loan stays on loan.
    let loans: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM loans", [], |row| row.get(0)))
        .unwrap();
    assert_eq!(loans, 1);
}

/// Items 19 and 20: the same reading sent again is stored once and answered the same; the
/// same book read again says when it was read first.
#[test]
fn a_reading_sent_twice_is_stored_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    let first = scan(&store, ANA, session, ("one", "L3")).unwrap();
    assert_eq!(scan(&store, ANA, session, ("one", "L3")).unwrap(), first);
    let (again, counts) = scan(&store, RUI, session, ("two", "L3")).unwrap();
    assert_eq!(again.number, first.0.number);
    assert_eq!(again.before.unwrap().by.as_deref(), Some("ana"));
    assert_eq!(
        counts,
        ShelfCounts {
            read: 1,
            attention: 1
        }
    );
    // An unknown barcode is one reading too, whatever its case.
    scan(&store, ANA, session, ("three", "ZZZ")).unwrap();
    let (again, counts) = scan(&store, ANA, session, ("four", "zzz")).unwrap();
    assert!(again.before.is_some());
    assert_eq!(counts.read, 2);
}

/// The scan is read as the library chose before the book is looked for, and twice the same
/// book is one reading however it was scanned (checkout.md, item 12a).
#[test]
fn a_scan_is_read_through_the_filter() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    let (unread, _) = scan(&store, ANA, session, ("one", "L 0")).unwrap();
    assert_eq!(unread.problems, [UnknownBarcode]);
    store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::MigrateKoha {
                values: vec![(
                    Choice(ChoiceKey::BarcodeFilter),
                    ChoiceValue::Option(OptionName("whitespace")),
                )],
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    let (read, _) = scan(&store, ANA, session, ("two", "L 0")).unwrap();
    assert!(read.found.is_some() && read.problems.is_empty(), "{read:?}");
    let (again, _) = scan(&store, ANA, session, ("three", "L0")).unwrap();
    assert_eq!(again.number, read.number);
}

/// Item 21: two people read the same range from opposite ends, each in the order of their
/// own shelf, and a book both read counts once.
#[test]
fn two_people_share_a_session_without_putting_each_other_out_of_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    for (who, barcode) in [(ANA, "L0"), (RUI, "L2"), (ANA, "L1"), (RUI, "L8")] {
        let (reading, _) = scan(&store, who, session, (barcode, barcode)).unwrap();
        assert_eq!(reading.problems, [], "{barcode}");
    }
    let (again, counts) = scan(&store, ANA, session, ("ana-L2", "L2")).unwrap();
    assert_eq!(again.before.unwrap().by.as_deref(), Some("rui"));
    assert_eq!(
        counts,
        ShelfCounts {
            read: 4,
            attention: 0
        }
    );
}

/// Items 15, 16 and 24: a range that ends before it starts, a session that ended, one that
/// does not exist and a reading that is no barcode are refused, and change nothing.
#[test]
fn a_session_refuses_what_it_cannot_count() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = shelf(&dir);
    let mut backwards = plan(branch);
    backwards.area.call_number_from = Some("900".to_owned());
    backwards.area.call_number_to = Some("860".to_owned());
    let refused =
        store.change_shelf_inventory(ANA, ShelfInventoryCommand::Open(Box::new(backwards)));
    let refusal = |result: Result<ShelfInventoryOutput, ShelfInventoryError>| match result {
        Err(ShelfInventoryError::Refused(refusal)) => refusal,
        other => panic!("not refused: {other:?}"),
    };
    assert_eq!(refusal(refused), ShelfInventoryRefusal::RangeBackwards);
    let session = opened(&store, plan(branch));
    let read = |session, barcode| {
        scan(&store, ANA, session, ("k", barcode))
            .map(|(reading, counts)| ShelfInventoryOutput::Read(Box::new(reading), counts))
    };
    assert_eq!(
        refusal(read(session, "  ")),
        ShelfInventoryRefusal::NotABarcode
    );
    let nobody = ShelfSessionId(99);
    assert_eq!(
        refusal(read(nobody, "L0")),
        ShelfInventoryRefusal::UnknownSession(nobody)
    );
    let end = ShelfInventoryCommand::Close(session);
    store.change_shelf_inventory(RUI, end.clone()).unwrap();
    for result in [read(session, "L0"), store.change_shelf_inventory(ANA, end)] {
        assert!(matches!(
            refusal(result),
            ShelfInventoryRefusal::Closed { .. }
        ));
    }
    assert_eq!(seen(&store, "L0"), (None, false));
    let sessions = store.shelf_sessions().unwrap();
    assert_eq!(sessions.len(), 1);
    assert!(sessions[0].closed_at.is_some());
    assert_eq!(store.shelf_session(nobody).unwrap(), None);
}

/// Item 25: a deleted Item leaves its reading, by the barcode, and is read again once it is
/// back from the bin under its number.
#[test]
fn a_reading_outlives_its_item() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    scan(&store, ANA, session, ("one", "L8")).unwrap();
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             CREATE TEMP TABLE kept AS SELECT * FROM items WHERE barcode = 'L8';
             DELETE FROM items WHERE barcode = 'L8';",
        )
        .unwrap();
    let page = store.shelf_session(session).unwrap().unwrap();
    assert_eq!(
        (page.latest[0].barcode.as_str(), &page.latest[0].found),
        ("L8", &None)
    );
    connection
        .execute_batch("INSERT INTO items SELECT * FROM kept;")
        .unwrap();
    let page = store.shelf_session(session).unwrap().unwrap();
    assert!(page.latest[0].found.is_some());
}

/// Item 15: another order is not checked, and the prefix range still counts.
#[test]
fn a_shelf_in_another_order_has_no_book_out_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let mut other = plan(shelf(&dir));
    other.scheme = ShelfScheme::Other;
    let session = opened(&store, other);
    for (barcode, problems) in [("L2", vec![]), ("L0", vec![]), ("L5", vec![WrongPlace])] {
        let (reading, _) = scan(&store, ANA, session, (barcode, barcode)).unwrap();
        assert_eq!(reading.problems, problems, "{barcode}");
    }
}

/// Items 27 and 28: what is missing, in shelf order and with what the record already says,
/// and what needs attention, in reading order.
#[test]
fn a_session_lists_what_is_missing_and_what_needs_attention() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let session = opened(&store, plan(shelf(&dir)));
    for barcode in ["L8", "L0", "L5", "L1"] {
        scan(&store, ANA, session, (barcode, barcode)).unwrap();
    }
    let missing = |offset, limit| {
        store
            .shelf_missing((session, jiff::civil::date(2026, 12, 22)), offset, limit)
            .unwrap()
            .unwrap()
    };
    let all = missing(0, 100);
    let found: Vec<_> = all
        .lines
        .iter()
        .map(|book| {
            let barcode = book.barcode.as_deref().unwrap();
            (barcode, book.on_loan, book.waiting, book.statuses.clone())
        })
        .collect();
    assert_eq!(
        found,
        [
            ("L2", false, false, vec![]),
            ("L3", false, false, vec![(StatusKind::Lost, 1)]),
            ("L4", false, false, vec![(StatusKind::Withdrawn, 1)]),
            ("L6", true, false, vec![]),
            ("L7", false, true, vec![]),
        ]
    );
    let page = missing(1, 2);
    assert_eq!((page.total, page.lines), (5, all.lines[1..3].to_vec()));
    let attention = |offset| store.shelf_attention(session, offset, 1).unwrap().unwrap();
    let (first, second) = (attention(0), attention(1));
    assert_eq!((first.total, second.total), (2, 2));
    assert_eq!(first.lines[0].reading.barcode, "L0");
    assert_eq!(first.lines[0].by.as_deref(), Some("ana"));
    assert_eq!(second.lines[0].reading.problems, [WrongPlace]);
    let nobody = ShelfSessionId(99);
    assert!(
        store
            .shelf_missing((nobody, jiff::civil::date(2026, 12, 22)), 0, 1)
            .unwrap()
            .is_none()
    );
    assert!(store.shelf_attention(nobody, 0, 1).unwrap().is_none());
}

/// Item 4: what the shelf expects follows the marks of the form.
#[test]
fn the_marks_say_which_books_are_expected() {
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir);
    let branch = shelf(&dir);
    let policy: i64 = store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT policy_id FROM items WHERE barcode = 'L0'",
                [],
                |r| r.get(0),
            )
        })
        .unwrap();
    let expected = |filters| {
        let mut wanted = plan(branch);
        wanted.filters = filters;
        let session = opened(&store, wanted);
        let list = store
            .shelf_missing((session, jiff::civil::date(2026, 12, 22)), 0, 100)
            .unwrap()
            .unwrap();
        let barcodes = list.lines.into_iter().map(|book| book.barcode.unwrap());
        barcodes.collect::<Vec<_>>()
    };
    let none = |kind| (kind, 0);
    assert_eq!(
        expected(InventoryFilters {
            skip_on_loan: true,
            skip_waiting_holds: true,
            ..InventoryFilters::default()
        }),
        ["L0", "L1", "L2", "L3", "L4", "L8"]
    );
    assert_eq!(
        expected(InventoryFilters {
            statuses: vec![none(StatusKind::Lost), none(StatusKind::Withdrawn)],
            ..InventoryFilters::default()
        }),
        ["L0", "L1", "L2", "L6", "L7", "L8"]
    );
    assert_eq!(
        expected(InventoryFilters {
            statuses: vec![(StatusKind::Lost, 1), (StatusKind::Lost, 2)],
            ..InventoryFilters::default()
        }),
        ["L3"]
    );
    let of = |policy| InventoryFilters {
        policies: vec![PolicyId(policy)],
        ..InventoryFilters::default()
    };
    assert!(expected(of(policy)).contains(&"L0".to_owned()));
    assert!(expected(of(policy + 1000)).is_empty());
}
