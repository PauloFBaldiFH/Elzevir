// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item is kept once it passes the desk
//! (docs/specs/circulation/lost-items.md, item 2b).

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::desk_statuses::DeskMoment;
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::koha_migration::{
    KohaItem, KohaItemPassing, KohaPlaceGiven, KohaPlaceHad, KohaShelfRule, KohaStatusesBatch,
};
use elzevir_app::patrons::{PatronCommand, PatronOutput};
use elzevir_app::registries::{RegistryChange, RegistryEntry};
use elzevir_app::shelf_rules::{
    PlaceGiven, PlaceHad, ShelfMove, ShelfRule, ShelfRuleChange, ShelfRuleRefusal,
};
use elzevir_domain::catalog::SublocationId;

use super::*;

fn set(library: &Library, change: ShelfRuleChange) -> Result<(), CirculationRefusal> {
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::ChangeShelfRule(change)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::ShelfRuleChanged)) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Lends the Item to the patron.
fn lend(library: &Library, day: &str) {
    library
        .lend("0001", &format!("2026-11-{day}T09:00:00-03:00"), true)
        .unwrap();
}

/// Runs SQL in the file, for the places and codes the tests start from.
fn write(dir: &tempfile::TempDir, sql: &str) {
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection.execute_batch(sql).unwrap();
}

/// The locations "Stacks" (1), "Cart" (2) and "New books" (3) of the central branch, and
/// "Annex" (4) of the other.
fn with_places(dir: &tempfile::TempDir, library: &Library) {
    write(
        dir,
        &format!(
            "INSERT INTO sublocations (id, branch_id, name) VALUES
                 (1, {0}, 'Stacks'), (2, {0}, 'Cart'), (3, {0}, 'New books'), (4, {1}, 'Annex');",
            library.central.0, library.annex.0
        ),
    );
}

const STACKS: SublocationId = SublocationId(1);
const CART: SublocationId = SublocationId(2);
const NEW: SublocationId = SublocationId(3);

fn at(library: &Library, barcode: &str) -> Option<i64> {
    library.read(&format!(
        "SELECT sublocation_id FROM items WHERE barcode = '{barcode}'"
    ))
}

fn rule(library: &Library, moment: DeskMoment, from: PlaceHad, to: PlaceGiven) -> ShelfRule {
    ShelfRule {
        moment,
        branch: library.central,
        from,
        to,
    }
}

/// A returned Item goes to the cart, a loan takes it back to its own location, and a
/// location the staff write is a new one of its own.
#[test]
fn an_item_waits_on_the_cart_until_it_is_lent() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    with_places(&dir, &library);
    write(&dir, "UPDATE items SET sublocation_id = 1");
    let back = |day: &str| {
        library
            .give_back(
                "0001",
                library.central,
                &format!("2026-11-{day}T10:00:00-03:00"),
            )
            .unwrap()
            .place
    };
    assert_eq!(back("19"), None);
    let to_cart = rule(
        &library,
        DeskMoment::CheckIn,
        PlaceHad::Any,
        PlaceGiven::Passing(CART),
    );
    set(&library, ShelfRuleChange::Set(to_cart)).unwrap();
    assert_eq!(
        back("20"),
        Some(ShelfMove {
            from: Some(STACKS),
            to: Some(CART)
        })
    );
    // Read again, it is still there and says nothing.
    assert_eq!(back("20"), None);
    lend(&library, "21");
    assert_eq!(at(&library, "0001"), Some(STACKS.0));
    assert!(back("22").is_some());
    write(&dir, "UPDATE items SET sublocation_id = 3");
    lend(&library, "23");
    assert_eq!(at(&library, "0001"), Some(NEW.0));
}

/// A new book goes to the shelves for good after its first loan.
#[test]
fn a_lent_item_changes_location_for_good() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    with_places(&dir, &library);
    write(&dir, "UPDATE items SET sublocation_id = 3");
    let shelved = rule(
        &library,
        DeskMoment::CheckOut,
        PlaceHad::At(NEW),
        PlaceGiven::At(STACKS),
    );
    set(&library, ShelfRuleChange::Set(shelved)).unwrap();
    lend(&library, "24");
    assert_eq!(at(&library, "0001"), Some(STACKS.0));
    let kept: i64 = library.read("SELECT count(*) FROM items_in_passing");
    assert_eq!(kept, 0);
}

#[test]
fn a_rule_that_cannot_hold_is_refused_and_one_replaces_another() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    with_places(&dir, &library);
    let from_new = |to| rule(&library, DeskMoment::CheckIn, PlaceHad::At(NEW), to);
    let elsewhere = ShelfRule {
        branch: library.annex,
        ..from_new(PlaceGiven::Own)
    };
    for (rule, why) in [
        (from_new(PlaceGiven::At(NEW)), ShelfRuleRefusal::SamePlace),
        (
            from_new(PlaceGiven::At(SublocationId(4))),
            ShelfRuleRefusal::OtherBranch,
        ),
        (elsewhere, ShelfRuleRefusal::OtherBranch),
    ] {
        assert_eq!(set(&library, ShelfRuleChange::Set(rule)), Err(why.into()));
    }
    for to in [PlaceGiven::Nowhere, PlaceGiven::At(STACKS)] {
        set(&library, ShelfRuleChange::Set(from_new(to))).unwrap();
        assert_eq!(library.store.shelf_rules().unwrap(), [from_new(to)]);
    }
    let remove = ShelfRuleChange::Remove {
        moment: DeskMoment::CheckIn,
        branch: library.central,
        from: PlaceHad::At(NEW),
    };
    set(&library, remove).unwrap();
    assert!(library.store.shelf_rules().unwrap().is_empty());
}

/// The location an Item goes back to is in use, though no Item is in it now, and so is one
/// that a rule names.
#[test]
fn a_location_an_item_or_a_rule_needs_is_not_removed() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    with_places(&dir, &library);
    let remove = |place| {
        submit(
            &library.store,
            WriteCommand::Catalog(CatalogCommand::ChangeRegistry(RegistryChange::Delete(
                RegistryEntry::Sublocation(place),
            ))),
        )
    };
    write(
        &dir,
        "UPDATE items SET sublocation_id = 2;
         INSERT INTO items_in_passing SELECT id, 2, 1 FROM items;",
    );
    let own = remove(STACKS);
    assert!(own.is_err(), "{own:?}");
    let rule = rule(
        &library,
        DeskMoment::CheckIn,
        PlaceHad::At(NEW),
        PlaceGiven::Own,
    );
    set(&library, ShelfRuleChange::Set(rule)).unwrap();
    let named = remove(NEW);
    assert!(named.is_err(), "{named:?}");
    set(
        &library,
        ShelfRuleChange::Remove {
            moment: rule.moment,
            branch: rule.branch,
            from: rule.from,
        },
    )
    .unwrap();
    remove(NEW).unwrap();
}

/// Koha's rules are for every branch: each one that has the location gets them, with the
/// location they send to made where it is missing. Run twice, they are the same.
#[test]
fn the_switch_brings_the_rules_and_the_items_in_passing() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    with_places(&dir, &library);
    write(
        &dir,
        "UPDATE items SET sublocation_id = 2;
         INSERT INTO koha_codes (kind, local_id, code)
             VALUES (2, 1, 'STACKS'), (2, 2, 'CART'), (2, 3, 'NEW'), (2, 4, 'NEW');",
    );
    let batch = KohaStatusesBatch {
        shelf_rules: vec![KohaShelfRule {
            moment: DeskMoment::CheckIn,
            from: KohaPlaceHad::At("NEW".to_owned()),
            to: KohaPlaceGiven::Passing("CART".to_owned()),
        }],
        in_passing: vec![KohaItemPassing {
            item: KohaItem {
                itemnumber: 1,
                barcode: Some("0001".to_owned()),
            },
            own: Some("STACKS".to_owned()),
        }],
        ..KohaStatusesBatch::default()
    };
    for _ in 0..2 {
        let Ok(WriteOutput::Patrons(PatronOutput::KohaStatusesMigrated(done))) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::MigrateKohaStatuses(Box::new(batch.clone()))),
        ) else {
            panic!("the rules were not migrated");
        };
        assert_eq!((done.shelf_rules, done.in_passing), (2, 1));
        let rules = library.store.shelf_rules().unwrap();
        assert_eq!(rules.len(), 2);
        assert!(
            rules
                .iter()
                .all(|rule| matches!(rule.to, PlaceGiven::Passing(_)))
        );
    }
    lend(&library, "24");
    assert_eq!(at(&library, "0001"), Some(STACKS.0));
}
