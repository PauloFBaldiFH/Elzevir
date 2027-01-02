// SPDX-License-Identifier: GPL-3.0-or-later
//! A loan whose due date cannot be read gets another, and the desk works with it again
//! (docs/specs/operations/tasks.md, item 19a).

use elzevir_app::circulation_rules::CirculationDeskError;
use elzevir_app::staff::StaffId;
use elzevir_app::unread_loans::{GiveDueDate, GiveDueDateRefusal, UnreadLoanDesk as _};
use elzevir_domain::catalog::ItemId;
use jiff::civil::{Date, date};

use super::*;

/// Asks at 10:00 of 28 November 2026 for the Item `barcode` to be due on `day`.
fn give(
    library: &Library,
    barcode: &str,
    day: Date,
    sure: bool,
) -> Result<Zoned, GiveDueDateRefusal> {
    let item = library.read(&format!("SELECT id FROM items WHERE barcode = '{barcode}'"));
    let asked = GiveDueDate {
        item: ItemId(item),
        day,
        sure,
        at: "2026-11-28T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
    };
    match library.store.give_due_date(StaffId(0), asked) {
        Ok(due) => Ok(due),
        Err(CirculationDeskError::Refused(CirculationRefusal::GiveDueDate(refusal))) => {
            Err(refusal)
        }
        Err(other) => panic!("{other:?}"),
    }
}

/// Every loan as it is stored, but for the due date.
fn rest(library: &Library) -> String {
    library.read(
        "SELECT group_concat(id || item_id || patron_id || issued_at || on_site || renewals
                             || coalesce(renewed_at, '-'), ', ') FROM loans",
    )
}

#[test]
fn a_loan_gets_a_due_date_and_is_returned_and_renewed_again() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    three_loans(&library);
    library.rules(&[("renewalperiod", "7"), ("renewalsallowed", "2")]);
    assert_eq!(library.store.unread_loans().unwrap().total, 0);
    // A text that is no moment, and bytes that are no text.
    for (barcode, due) in [("0002", "'soon'"), ("0003", "x'ff00'")] {
        change(
            &dir,
            &format!(
                "UPDATE loans SET due = {due}
                 WHERE item_id = (SELECT id FROM items WHERE barcode = '{barcode}')"
            ),
        );
    }
    let before = rest(&library);
    let found = library.store.unread_loans().unwrap();
    assert_eq!(found.total, 2);
    let barcodes: Vec<_> = found.first.iter().map(|loan| &loan.barcode).collect();
    assert_eq!(
        barcodes,
        [&Some("0002".to_owned()), &Some("0003".to_owned())]
    );
    for loan in &found.first {
        assert_eq!(loan.title, "Dom Casmurro");
        assert_eq!(loan.lent, Some(date(2026, 11, 19)));
    }
    let due = give(&library, "0002", date(2026, 12, 4), false).unwrap();
    assert_eq!(
        due.to_string(),
        "2026-12-04T23:59:00-03:00[America/Sao_Paulo]"
    );
    give(&library, "0003", date(2026, 11, 28), false).unwrap();
    assert_eq!(library.store.unread_loans().unwrap().total, 0);
    assert_eq!(rest(&library), before);
    assert_eq!(
        charge_overdues(&library, "2026-11-28T10:00:00-03:00"),
        charges(1, 1)
    );
    library
        .renew("0002", "2026-11-28T11:00:00-03:00", true)
        .unwrap();
    library
        .give_back("0003", library.central, "2026-11-28T11:00:00-03:00")
        .unwrap();
}

#[test]
fn only_such_a_loan_gets_one_and_a_day_in_doubt_is_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let bad = three_loans(&library);
    library.item("0004", ItemStatus::default());
    change(
        &dir,
        &format!("UPDATE loans SET due = 'soon' WHERE id = {bad}"),
    );
    let dues = "SELECT group_concat(due, ', ') FROM loans";
    let before: String = library.read(dues);
    // A loan with its due date, and an Item that nobody has.
    for barcode in ["0001", "0004"] {
        assert_eq!(
            give(&library, barcode, date(2026, 12, 4), true),
            Err(GiveDueDateRefusal::NothingToMend)
        );
    }
    let (past, far) = (date(2026, 11, 27), date(2027, 11, 29));
    assert_eq!(
        give(&library, "0002", past, false),
        Err(GiveDueDateRefusal::Past(past))
    );
    assert_eq!(
        give(&library, "0002", far, false),
        Err(GiveDueDateRefusal::Far(far))
    );
    assert_eq!(library.read::<String>(dues), before);
    // Confirmed, the loan is late at once and is charged for its days.
    give(&library, "0002", past, true).unwrap();
    assert_eq!(
        charge_overdues(&library, "2026-11-28T10:00:00-03:00"),
        charges(3, 3)
    );
    assert_eq!(
        state(&library),
        "0001 0 100, 0002 0 50, 0003 0 100, 0004 0 0"
    );
    assert_eq!(
        give(&library, "0002", past, true),
        Err(GiveDueDateRefusal::NothingToMend)
    );
}
