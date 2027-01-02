// SPDX-License-Identifier: GPL-3.0-or-later
//! A loan that cannot be read does not stop the fines nor the long overdue Items of the others
//! (docs/specs/operations/tasks.md, item 6a).

use elzevir_app::tasks::Unread;

use super::*;

mod given;

/// What a run of the fines says when it read every loan.
pub(super) fn charges(overdue: usize, charged: usize) -> OverduesCharged {
    OverduesCharged {
        overdue,
        charged,
        unread: Vec::new(),
    }
}

/// What a run of the long overdue Items says when it read every loan.
pub(super) fn lost(lost: usize, charged: usize) -> LongOverdueMarked {
    LongOverdueMarked {
        lost,
        charged,
        unread: Vec::new(),
    }
}

/// Three loans of three patrons, due on the 26th of November, and the number of the second.
fn three_loans(library: &Library) -> i64 {
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
        ("lost_item_processing_fee", "3.00"),
    ]);
    let bia = library.another_patron("000124", library.central);
    let caio = library.another_patron("000125", library.central);
    for (barcode, patron) in [("0001", library.patron), ("0002", bia), ("0003", caio)] {
        library.item(barcode, ItemStatus::default());
        library
            .lend_to(patron, barcode, "2026-11-19T10:00:00-03:00", false)
            .unwrap();
    }
    library
        .read("SELECT l.id FROM loans l JOIN items i ON i.id = l.item_id WHERE i.barcode = '0002'")
}

/// After 30 days the Item is lost, its patron is charged and the loan ends.
fn ended_and_charged() -> LongOverdueSettings {
    LongOverdueSettings {
        days: 30,
        max_days: DEFAULT_MAX_DAYS,
        lost_status: 1,
        charge: true,
        mark_returned: true,
        skip_lost_statuses: Vec::new(),
    }
}

/// Writes straight to the database, as a damaged restore or another program would.
fn change(dir: &tempfile::TempDir, sql: &str) {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
}

/// The barcode, whether it is lost, and the fine of each Item.
fn state(library: &Library) -> String {
    library.read(
        "SELECT group_concat(barcode || ' ' || lost || ' ' || fines, ', ')
         FROM (SELECT i.barcode, i.lost,
                      (SELECT coalesce(sum(a.amount), 0) FROM account_lines a
                       WHERE a.item_id = i.id AND a.debit_type = 'OVERDUE') AS fines
               FROM items i ORDER BY i.barcode)",
    )
}

#[test]
fn a_loan_that_cannot_be_read_is_left_and_the_others_are_charged() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let bad = three_loans(&library);
    change(
        &dir,
        &format!("UPDATE loans SET due = 'soon' WHERE id = {bad}"),
    );
    let run = charge_overdues(&library, "2026-11-28T10:00:00-03:00");
    assert_eq!(run.unread, [Unread::Loan(bad)]);
    assert_eq!((run.overdue, run.charged), (2, 2));
    assert_eq!(state(&library), "0001 0 100, 0002 0 0, 0003 0 100");
    // Read again, it is charged like the others, for all its days.
    change(
        &dir,
        "UPDATE loans SET due = (SELECT max(due) FROM loans WHERE due <> 'soon')",
    );
    let run = charge_overdues(&library, "2026-11-28T11:00:00-03:00");
    assert_eq!(run, charges(3, 3));
    assert_eq!(state(&library), "0001 0 100, 0002 0 100, 0003 0 100");
}

#[test]
fn a_loan_that_cannot_be_read_is_not_declared_lost_and_the_others_are() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let bad = three_loans(&library);
    change(
        &dir,
        &format!("UPDATE loans SET due = '2026-11-26' WHERE id = {bad}"),
    );
    let run = mark_long_overdue(&library, "2026-12-28T10:00:00-03:00", ended_and_charged());
    assert_eq!(run.unread, [Unread::Loan(bad)]);
    assert_eq!((run.lost, run.charged), (2, 2));
    assert_eq!(state(&library), "0001 1 0, 0002 0 0, 0003 1 0");
    assert_eq!(library.read::<i64>("SELECT count(*) FROM loans"), 1);
}

/// What was written of a loan before something of it turned out unreadable is undone: here the
/// end of the loan asks about the patron's other loans, and one of them has no day.
#[test]
fn an_item_is_never_left_half_lost() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let first = three_loans(&library);
    library.item("0004", ItemStatus::default());
    let bia = PatronId(library.read(&format!("SELECT patron_id FROM loans WHERE id = {first}")));
    library
        .lend_to(bia, "0004", "2026-11-19T12:00:00-03:00", false)
        .unwrap();
    let second: i64 = library.read("SELECT max(id) FROM loans");
    change(
        &dir,
        &format!(
            "UPDATE circulation_settings SET overdue_restriction_end = 'when_no_overdue';
             INSERT INTO patron_restrictions (patron_id, kind, created_at)
                 VALUES ({0}, 'OVERDUES', '2026-11-28T10:00:00-03:00[America/Sao_Paulo]');
             UPDATE loans SET due = 'soon' WHERE id = {second}",
            bia.0
        ),
    );
    let run = mark_long_overdue(&library, "2026-12-28T10:00:00-03:00", ended_and_charged());
    assert_eq!(run.unread, [Unread::Loan(first), Unread::Loan(second)]);
    assert_eq!((run.lost, run.charged), (2, 2));
    assert_eq!(state(&library), "0001 1 0, 0002 0 0, 0003 1 0, 0004 0 0");
    assert_eq!(
        library.read::<i64>(&format!(
            "SELECT count(*) FROM account_lines WHERE patron_id = {}",
            bia.0
        )),
        0
    );
}
