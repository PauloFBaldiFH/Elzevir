// SPDX-License-Identifier: GPL-3.0-or-later
//! The statuses below zero whose Items fill no hold (docs/specs/circulation/holds.md,
//! item 13).

use elzevir_app::desk_statuses::{DeskMoment, DeskStatusChange, DeskStatusRefusal, DeskStatusRule};
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::koha_migration::KohaRulesBatch;
use elzevir_app::patrons::{PatronCommand, PatronOutput};

use super::desk_statuses::{set, with_status};
use super::*;

const fn fills(status: i64, fills: bool) -> DeskStatusChange {
    DeskStatusChange::FillsHolds { status, fills }
}

/// An Item with the status passes the first hold by, one with another status below zero does
/// not, and the status a rule gives at the return is the one that counts.
#[test]
fn an_item_with_a_status_left_out_fills_no_hold() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("reservesallowed", "5"), ("holds_per_record", "5")]);
    library.item("0001", with_status(-2));
    library.item("0002", with_status(-1));
    library.item("0003", ItemStatus::default());
    library
        .hold(library.patron, "0003", HoldLevel::Record, library.central)
        .unwrap();
    let back = |barcode: &str, day: &str| {
        library
            .give_back(
                barcode,
                library.central,
                &format!("2026-11-{day}T10:00:00-03:00"),
            )
            .unwrap()
            .hold
            .is_some()
    };
    set(&library, fills(-2, false)).unwrap();
    // Said twice, it is still once.
    set(&library, fills(-2, false)).unwrap();
    assert_eq!(library.store.statuses_without_holds().unwrap(), [-2]);
    assert!(!back("0001", "20"));
    set(
        &library,
        DeskStatusChange::Set(DeskStatusRule {
            moment: DeskMoment::CheckIn,
            policy: None,
            from: -1,
            to: Some(-2),
        }),
    )
    .unwrap();
    assert!(!back("0002", "20"));
    set(&library, fills(-2, true)).unwrap();
    assert!(back("0001", "21"));
}

#[test]
fn only_a_status_below_zero_is_taken() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for (status, why) in [
        (0, DeskStatusRefusal::NotBeforeTheShelf),
        (1, DeskStatusRefusal::NotBeforeTheShelf),
        (-100, DeskStatusRefusal::BadNumber),
    ] {
        assert_eq!(set(&library, fills(status, false)), Err(why.into()));
    }
    assert!(library.store.statuses_without_holds().unwrap().is_empty());
}

/// Run twice, the switch leaves the list the same.
#[test]
fn the_switch_brings_the_statuses() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for _ in 0..2 {
        let batch = KohaRulesBatch {
            statuses_without_holds: vec![-3, -1],
            ..KohaRulesBatch::default()
        };
        let Ok(WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(_))) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::MigrateKohaRules(Box::new(batch))),
        ) else {
            panic!("the rules were not migrated");
        };
        assert_eq!(library.store.statuses_without_holds().unwrap(), [-3, -1]);
    }
}
