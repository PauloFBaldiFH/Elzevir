// SPDX-License-Identifier: GPL-3.0-or-later
//! The check-in rows of the block matrix (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, items 25 and 26): a withdrawn Item and a lost
//! one, returned under each value of `BlockReturnOfWithdrawnItems` and
//! `BlockReturnOfLostItems`.

use super::debt::save_money;
use super::*;

const LENT: &str = "2026-11-19T10:00:00-03:00";
const BACK: &str = "2026-11-20T10:00:00-03:00";

fn turn(library: &Library, key: ChoiceKey, on: bool) {
    save_money(
        library,
        Choice(key),
        ChoiceValue::Boolean(on),
        Some("matrix test"),
    )
    .unwrap();
}

/// A library where Item `0001` is on loan and then gets `kind`.
fn lent_then(dir: &tempfile::TempDir, kind: StatusKind) -> Library {
    let library = library(dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    library.item("0001", ItemStatus::default());
    library.lend("0001", LENT, false).unwrap();
    set_status(&library, "0001", (kind, 0, 1), LENT).unwrap();
    library
}

fn open_loans(library: &Library) -> i64 {
    library.read("SELECT count(*) FROM loans")
}

#[test]
fn a_withdrawn_item_is_refused_until_the_library_takes_it_back() {
    let dir = tempfile::tempdir().unwrap();
    let library = lent_then(&dir, StatusKind::Withdrawn);
    assert_eq!(
        library.give_back("0001", library.central, BACK),
        Err(CheckinRefusal::Withdrawn)
    );
    assert_eq!(open_loans(&library), 1);
    turn(&library, ChoiceKey::BlockWithdrawnReturns, false);
    let back = library.give_back("0001", library.central, BACK).unwrap();
    assert_eq!(back.loan, LoanOutcome::Ended { overdue: false });
    assert!(back.withdrawn, "the desk is told");
    assert_eq!(open_loans(&library), 0);
    assert_eq!(
        library.read::<i64>("SELECT withdrawn FROM items WHERE barcode = '0001'"),
        1,
        "the return leaves the status as it is"
    );
}

#[test]
fn a_lost_item_stays_lost_and_on_loan_when_the_library_refuses_its_return() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    let lost = ItemStatus {
        lost: 1,
        ..ItemStatus::default()
    };
    library.item("0001", lost);
    turn(&library, ChoiceKey::BlockLostReturns, true);
    let kept = library.give_back("0001", library.central, BACK).unwrap();
    assert_eq!(
        (kept.loan, kept.lost),
        (LoanOutcome::NotOnLoan, LostOutcome::StaysLost)
    );
    let is_lost = "SELECT lost FROM items WHERE barcode = '0001'";
    assert_eq!(library.read::<i64>(is_lost), 1);
    turn(&library, ChoiceKey::BlockLostReturns, false);
    let found = library.give_back("0001", library.central, BACK).unwrap();
    assert_eq!(found.lost, LostOutcome::Found);
    assert_eq!(library.read::<i64>(is_lost), 0);
}
