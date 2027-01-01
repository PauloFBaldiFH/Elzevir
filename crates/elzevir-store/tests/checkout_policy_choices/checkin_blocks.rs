// SPDX-License-Identifier: GPL-3.0-or-later
//! The check-in rows of the block matrix (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, items 25 and 26): a withdrawn Item and a lost
//! one, returned under each value of `BlockReturnOfWithdrawnItems` and
//! `BlockReturnOfLostItems`.

use elzevir_app::transfers::{TransferRefusal, TransferRequest};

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

/// Sends `0001` by hand from the desk of `from` to the other branch.
fn send(library: &Library, (from, to): (BranchId, BranchId)) -> Result<(), TransferRefusal> {
    let request = TransferRequest {
        barcode: "0001".to_owned(),
        from,
        to,
        ignore_hold: false,
        at: format!("{BACK}[America/Sao_Paulo]").parse().unwrap(),
    };
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::Transfer(request)),
    ) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Transfer(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// A lost Item whose loan the library keeps would be with a patron and on its way to another
/// branch at once (docs/specs/circulation/transfers.md, item 3).
#[test]
fn a_lost_item_kept_on_loan_is_not_sent_to_another_branch() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    library.item("0001", ItemStatus::default());
    library.lend("0001", LENT, false).unwrap();
    // As the long overdue run leaves it: lost, and still on loan.
    let settings = LongOverdueSettings {
        days: 1,
        max_days: DEFAULT_MAX_DAYS,
        lost_status: 1,
        charge: false,
        mark_returned: false,
        skip_lost_statuses: Vec::new(),
    };
    let marked = mark_long_overdue(&library, "2026-12-10T10:00:00-03:00", settings);
    assert_eq!(marked.lost, 1);
    turn(&library, ChoiceKey::BlockLostReturns, true);
    let way = (library.central, library.annex);
    assert_eq!(send(&library, way), Err(TransferRefusal::KeptLost));
    let there = "SELECT (SELECT count(*) FROM loans) || ' ' || (SELECT count(*) FROM transfers)";
    assert_eq!(library.read::<String>(there), "1 0");
    // Without the choice the loan ends, and the Item goes.
    turn(&library, ChoiceKey::BlockLostReturns, false);
    send(&library, way).unwrap();
    assert_eq!(library.read::<String>(there), "0 1");
}

/// A lost Item read at the desk goes to the branch of its hold and stays lost. Saying that it is
/// not lost any more ends its trip, as in Koha, so the hold waits for an Item again
/// (docs/specs/circulation/holds.md, item 16b).
#[test]
fn a_hold_whose_trip_ends_with_the_lost_status_goes_back_to_the_queue() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("reservesallowed", "5"),
    ]);
    library.item("0001", ItemStatus::default());
    let hold = library
        .hold(library.patron, "0001", HoldLevel::Record, library.annex)
        .unwrap();
    set_status(&library, "0001", (StatusKind::Lost, 0, 1), LENT).unwrap();
    turn(&library, ChoiceKey::BlockLostReturns, true);
    library
        .set_aside(hold.hold, "0001", (library.central, BACK))
        .unwrap();
    let state = "SELECT coalesce(found, 'queue') || ' ' || priority || ' '
                        || (SELECT count(*) FROM transfers WHERE arrived_at IS NULL) FROM holds";
    assert_eq!(library.read::<String>(state), "T 0 1");
    let done = set_status(&library, "0001", (StatusKind::Lost, 1, 0), BACK).unwrap();
    assert_eq!(library.read::<String>(state), "queue 1 0");
    assert!(done.transfer_cancelled && done.hold_back, "{done:?}");
}
