// SPDX-License-Identifier: GPL-3.0-or-later
//! A branch where no hold is picked up (docs/specs/circulation/holds.md, item 5b; Koha:
//! `branches.pickup_location`).

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::holds::HoldPickupChange;
use elzevir_app::loans::LoanDesk;
use elzevir_app::registries::RegistryChange;
use elzevir_app::trail::{TrailReader, What, describe};
use rusqlite::Connection;

use super::*;

const NORTH: BranchId = BranchId(2);

/// Central and "Norte", an Item that lives at each, and a patron.
fn two_branches() -> (Library, PatronId) {
    let library = library(Some("1"));
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "B2".to_owned(),
            name: "Norte".to_owned(),
        }])),
    )
    .unwrap();
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    db(&library)
        .execute(
            "UPDATE items SET home_branch = 2, holding_branch = 2 WHERE barcode = '0002'",
            [],
        )
        .unwrap();
    let patron = library.patron("000901");
    (library, patron)
}

fn db(library: &Library) -> Connection {
    Connection::open(library.dir.path().join("elzevir.db")).unwrap()
}

fn take(library: &Library, branch: BranchId, taken: bool) {
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::HoldPickup {
            branch,
            taken,
        })),
    )
    .unwrap();
}

/// A hold on any Item of the title, picked up at `pickup`.
fn hold_at(
    library: &Library,
    patron: PatronId,
    pickup: BranchId,
    by_patron: bool,
) -> Result<HoldId, HoldRefused> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(HoldRequest {
            exception: None,
            patron,
            barcode: "0001".to_owned(),
            level: HoldLevel::Record,
            pickup,
            from: None,
            until: None,
            note: None,
            at: AT.parse().unwrap(),
            send: None,
            by_patron,
        })),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => Ok(placed.hold),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_branch_without_pickup_refuses_new_holds_and_keeps_those_it_has() {
    let (library, patron) = two_branches();
    let kept = hold_at(&library, patron, NORTH, false).unwrap();
    take(&library, NORTH, false);
    // Marked twice is marked once.
    take(&library, NORTH, false);
    let other = library.patron("000902");
    for by_patron in [false, true] {
        assert_eq!(
            hold_at(&library, other, NORTH, by_patron),
            Err(HoldRefused::NoPickupThere)
        );
    }
    assert_eq!(
        hold_at(&library, other, BranchId(99), false),
        Err(HoldRefused::UnknownBranch)
    );
    hold_at(&library, other, library.central, false).unwrap();
    let there = library.store.holds(patron, date(2026, 11, 20)).unwrap();
    assert_eq!(
        (there[0].id, there[0].pickup.as_str()),
        (kept, "Norte"),
        "the hold placed before stays"
    );

    take(&library, NORTH, true);
    let third = library.patron("000903");
    hold_at(&library, third, NORTH, true).unwrap();
}

#[test]
fn a_patron_does_not_move_a_hold_to_a_branch_without_pickup() {
    let (library, patron) = two_branches();
    let hold = hold_at(&library, patron, library.central, false).unwrap();
    db(&library)
        .execute(
            "UPDATE circulation_settings SET patron_changes_pickup = 'pending'",
            [],
        )
        .unwrap();
    take(&library, NORTH, false);
    let today = date(2026, 11, 20);
    let choices = library.store.pickup_choices(patron, hold, today).unwrap();
    let offered: Vec<_> = choices
        .unwrap()
        .unwrap()
        .branches
        .iter()
        .map(|(branch, _)| *branch)
        .collect();
    assert_eq!(offered, [library.central]);
    let moved = submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeHoldPickup(HoldPickupChange {
            patron,
            hold,
            pickup: NORTH,
            at: AT.parse().unwrap(),
        })),
    );
    assert!(
        matches!(
            moved,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Hold(HoldRefused::NoPickupThere)
            )))
        ),
        "{moved:?}"
    );
}

/// A rule that sends the hold to the Item's own branch opens nothing the library closed.
#[test]
fn the_rule_of_the_items_branch_does_not_pass_the_mark() {
    let (library, patron) = two_branches();
    submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::SetRules(RuleChange {
            scope: RuleScopeKey::default(),
            values: vec![(
                "hold_fulfillment_policy".to_owned(),
                Some("homebranch".to_owned()),
            )],
        })),
    )
    .unwrap();
    take(&library, NORTH, false);
    assert_eq!(
        hold_at(&library, patron, NORTH, false),
        Err(HoldRefused::NoPickupThere)
    );
    assert_eq!(library.hold(patron, "0001", HoldLevel::Item, false), Ok(1));
}

#[test]
fn the_history_of_the_branch_says_it() {
    let (library, _) = two_branches();
    for (taken, said) in [(false, ".no_hold_pickup"), (true, ".hold_pickup")] {
        take(&library, NORTH, taken);
        let page = library
            .store
            .trail(AuditEntity::Branch, NORTH.0, 0, 5)
            .unwrap();
        let entry = page.entries.first().unwrap();
        let What::Done { kind, .. } = describe(entry, None) else {
            panic!("{entry:?}");
        };
        assert!(kind.ends_with(said), "{kind}");
    }
}
