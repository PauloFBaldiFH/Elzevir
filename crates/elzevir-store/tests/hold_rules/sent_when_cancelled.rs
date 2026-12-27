// SPDX-License-Identifier: GPL-3.0-or-later
//! Cancelling on the list of waiting holds sends an Item of another branch home when the
//! library chose it (docs/specs/circulation/holds.md, item 35).

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::circulation_settings::{ChoiceKey, ChoiceValue};
use elzevir_app::loans::LoanDesk as _;
use elzevir_app::waiting_holds::{WaitingAction, WaitingHoldsActed, WaitingHoldsChange};

use super::*;

/// A hold waiting at the Central branch for an Item that belongs to the Annex, then
/// `prepare`, then the hold cancelled on the list.
fn cancelled(sends: bool, prepare: impl FnOnce(&Library)) -> (WaitingHoldsActed, Vec<String>) {
    let library = library(Some("1"));
    library.item("000A", ItemStatus::default());
    let patron = library.patron("000901");
    assert_eq!(
        library.hold(patron, "000A", HoldLevel::Record, false),
        Ok(1)
    );
    let holds = library.store.holds(patron, date(2026, 11, 20)).unwrap();
    let hold = holds.first().unwrap().id;
    let base = rusqlite::Connection::open(library.dir.path().join("elzevir.db")).unwrap();
    base.execute_batch(
        "INSERT INTO branches (name) VALUES ('Annex');
         UPDATE items SET home_branch = (SELECT id FROM branches WHERE name = 'Annex');
         UPDATE holds SET found = 'W', priority = 0, item_id = (SELECT id FROM items);",
    )
    .unwrap();
    library.choose(ChoiceKey::SendWhenCancelled, ChoiceValue::Boolean(sends));
    prepare(&library);
    let done = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ActOnWaitingHolds(WaitingHoldsChange {
            holds: vec![hold],
            action: WaitingAction::Cancel(None),
            at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
        })),
    )
    .unwrap();
    let WriteOutput::Circulation(CirculationOutput::WaitingHoldsActed(acted)) = done else {
        panic!("{done:?}");
    };
    assert_eq!(acted.done, [(hold, patron)]);
    let ways = base
        .prepare(
            "SELECT a.name || ' > ' || b.name || ' ' || t.reason FROM transfers t
             JOIN branches a ON a.id = t.from_branch JOIN branches b ON b.id = t.to_branch
             WHERE t.arrived_at IS NULL",
        )
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (acted, ways)
}

#[test]
fn an_item_of_another_branch_starts_its_way_home_when_the_library_chose_it() {
    let (acted, ways) = cancelled(true, |_| {});
    assert_eq!(acted.sent.len(), 1);
    assert_eq!(ways, ["Central > Annex CancelReserve"]);
}

#[test]
fn without_the_choice_it_waits_to_be_read() {
    let (acted, ways) = cancelled(false, |_| {});
    assert!(acted.sent.is_empty());
    assert!(ways.is_empty(), "{ways:?}");
}

#[test]
fn an_item_that_another_hold_can_take_stays() {
    let (acted, ways) = cancelled(true, |library| {
        let next = library.patron("000902");
        let place = library.hold(next, "000A", HoldLevel::Record, false);
        assert!(place.is_ok(), "{place:?}");
    });
    assert!(acted.sent.is_empty());
    assert!(ways.is_empty(), "{ways:?}");
}
