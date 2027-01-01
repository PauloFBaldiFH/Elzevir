// SPDX-License-Identifier: GPL-3.0-or-later
//! Where a hold is picked up while the library chooses it for the patrons
//! (docs/specs/circulation/holds.md, item 5a).

use elzevir_app::circulation_settings::Impact;

use super::hold_end::{choose, taking_holds};
use super::*;

/// A hold of a new patron of the annex on the Item, whose home is the central library,
/// asked for at `pickup`: where it is picked up, as answered and as kept.
fn ask(
    library: &Library,
    card: &str,
    level: HoldLevel,
    (pickup, by_patron): (BranchId, bool),
) -> BranchId {
    let request = HoldRequest {
        exception: None,
        patron: library.another_patron(card, library.annex),
        barcode: "0001".to_owned(),
        level,
        pickup,
        from: None,
        until: None,
        note: None,
        at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        send: None,
        by_patron,
    };
    let placed = match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(request)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => placed,
        other => panic!("{other:?}"),
    };
    let kept: String = library.read(&format!(
        "SELECT CAST(pickup_id AS TEXT) FROM holds WHERE id = {}",
        placed.hold.0
    ));
    assert_eq!(kept, placed.pickup.0.to_string());
    placed.pickup
}

#[test]
fn the_library_chooses_where_the_patrons_pick_up() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_holds(&dir);
    let (central, annex) = (library.central, library.annex);
    let at_central = (central, true);
    assert_eq!(
        ask(&library, "000301", HoldLevel::Record, at_central),
        central
    );
    let preview = |on| {
        library
            .store
            .impact(
                ChoiceKey::PatronsChoosePickup,
                ChoiceValue::Boolean(on),
                &previewed(),
            )
            .unwrap()
    };
    let elsewhere = Impact::HoldsPickedUpElsewhere {
        holds: 1,
        elsewhere: 1,
    };
    assert_eq!(preview(false), Some(elsewhere));
    assert_eq!(preview(true), None);

    choose(
        &library,
        ChoiceKey::PatronsChoosePickup,
        ChoiceValue::Boolean(false),
    );
    // The patron's own branch, whatever was asked for; the staff still choose.
    for (card, level) in [("000302", HoldLevel::Record), ("000303", HoldLevel::Item)] {
        assert_eq!(ask(&library, card, level, at_central), annex);
    }
    let by_staff = (central, false);
    assert_eq!(
        ask(&library, "000304", HoldLevel::Record, by_staff),
        central
    );

    // An Item the rules deliver only at its home branch is picked up there.
    library.rules(&[("hold_fulfillment_policy", "homebranch")]);
    let at_annex = (annex, true);
    assert_eq!(ask(&library, "000305", HoldLevel::Item, at_annex), central);
}
