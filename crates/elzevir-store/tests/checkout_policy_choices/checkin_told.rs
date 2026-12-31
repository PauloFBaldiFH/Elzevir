// SPDX-License-Identifier: GPL-3.0-or-later
//! What a return tells the desk of the patron who had the Item
//! (docs/specs/circulation/check-in.md, item 33).

use super::desk_blocks::turn;
use super::*;

const WAITING: Choice = Choice(ChoiceKey::TellWaitingHoldsAtCheckin);
const DEBT: Choice = Choice(ChoiceKey::TellDebtAtCheckin);

/// What a return of `barcode` at `desk` tells, at a staff desk or at a terminal.
fn told(library: &Library, barcode: &str, desk: BranchId, at_desk: bool) -> PatronHas {
    let request = CheckinRequest {
        barcode: barcode.to_owned(),
        desk,
        at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        returned: None,
        at_desk,
        parts_checked: false,
        fill_hold: false,
        branch_desk: None,
    };
    let command = CirculationCommand::Checkin(request);
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => done.patron_has,
        other => panic!("{other:?}"),
    }
}

/// Off, as in Koha, a return says neither. On, it says the holds that wait at this branch and
/// not at another, and the debt less the unused credit; a terminal and an Item that was not on
/// loan say nothing.
#[test]
fn a_return_tells_what_the_library_chose_of_the_patron() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[
        ("maxissueqty", "9"),
        ("issuelength", "7"),
        ("reservesallowed", "5"),
        ("holds_per_record", "5"),
    ]);
    for barcode in ["0001", "0002", "0003", "0004", "0005", "0006"] {
        library.item(barcode, ItemStatus::default());
    }
    for barcode in ["0001", "0002", "0003", "0004"] {
        library
            .lend(barcode, "2026-11-20T10:00:00-03:00", false)
            .unwrap();
    }
    for (barcode, pickup) in [("0005", library.central), ("0006", library.annex)] {
        let placed = library
            .hold(library.patron, barcode, HoldLevel::Item, pickup)
            .unwrap();
        library
            .set_aside(placed.hold, barcode, (pickup, "2026-11-20T11:00:00-03:00"))
            .unwrap();
    }
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute(
            "INSERT INTO account_lines (patron_id, debit_type, amount, outstanding, created_at,
                                        updated_at)
             VALUES (?1, 'MANUAL', 700, 700, '2026-11-20', '2026-11-20')",
            [library.patron.0],
        )
        .unwrap();

    let nothing = PatronHas::default();
    assert_eq!(told(&library, "0001", library.central, true), nothing);
    turn(&library, WAITING, true);
    turn(&library, DEBT, true);
    assert_eq!(told(&library, "0002", library.central, false), nothing);
    assert_eq!(
        told(&library, "0003", library.central, true),
        PatronHas {
            waiting: 1,
            owes: Money(700),
        }
    );
    // Read again, it is on nobody's loan.
    assert_eq!(told(&library, "0003", library.central, true), nothing);
    // What was paid leaves nothing to tell, and one choice does not turn the other off.
    connection
        .execute("UPDATE account_lines SET outstanding = 0", [])
        .unwrap();
    turn(&library, WAITING, false);
    assert_eq!(told(&library, "0004", library.central, true), nothing);
}
