// SPDX-License-Identifier: GPL-3.0-or-later
//! The statuses whose Items are read at the library (docs/specs/opac/search-and-record.md,
//! item 4a).

use elzevir_app::catalog::{CatalogReader, ItemState, Movement};
use elzevir_app::desk_statuses::{DeskStatusChange, DeskStatusRefusal};
use elzevir_app::item_status::ItemStatusDesk;
use elzevir_app::koha_migration::KohaRulesBatch;
use elzevir_app::patrons::{PatronCommand, PatronOutput};

use super::desk_statuses::set;
use super::*;

const fn read_here(status: i64, read_here: bool) -> DeskStatusChange {
    DeskStatusChange::ReadHere { status, read_here }
}

#[test]
fn a_marked_status_and_nothing_else_against_it_is_read_here() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    let kept = ItemState {
        status: ItemStatus {
            not_for_loan: 2,
            ..ItemStatus::default()
        },
        on_loan: false,
        movement: Movement::Shelved,
    };
    let reads = |state: &ItemState| library.store.codes().unwrap().is_read_here(state);
    assert!(!reads(&kept));
    // Said twice, it is still once.
    for _ in 0..2 {
        set(&library, read_here(2, true)).unwrap();
        assert_eq!(library.store.statuses_read_here().unwrap(), [2]);
    }
    assert!(reads(&kept));
    let but = |status: ItemStatus| ItemState { status, ..kept };
    for state in [
        ItemState {
            on_loan: true,
            ..kept
        },
        ItemState {
            movement: Movement::InTransit,
            ..kept
        },
        but(ItemStatus {
            not_for_loan: 3,
            ..kept.status
        }),
        but(ItemStatus {
            not_for_loan: 0,
            ..kept.status
        }),
        but(ItemStatus {
            damaged: 1,
            ..kept.status
        }),
        but(ItemStatus {
            lost: 1,
            ..kept.status
        }),
        but(ItemStatus {
            withdrawn: 1,
            ..kept.status
        }),
        but(ItemStatus {
            restricted: 1,
            ..kept.status
        }),
    ] {
        assert!(!reads(&state), "{state:?}");
    }
    set(&library, read_here(2, false)).unwrap();
    assert!(!reads(&kept));
}

#[test]
fn what_is_lent_or_on_order_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for (status, why) in [
        (0, DeskStatusRefusal::NothingToReadHere),
        (-1, DeskStatusRefusal::NothingToReadHere),
        (100, DeskStatusRefusal::BadNumber),
    ] {
        assert_eq!(set(&library, read_here(status, true)), Err(why.into()));
    }
    assert!(library.store.statuses_read_here().unwrap().is_empty());
}

/// Run twice, the switch leaves the list the same.
#[test]
fn the_switch_brings_the_statuses_read_here() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for _ in 0..2 {
        let batch = KohaRulesBatch {
            statuses_read_here: vec![1, 2],
            ..KohaRulesBatch::default()
        };
        let Ok(WriteOutput::Patrons(PatronOutput::KohaRulesMigrated(_))) = submit(
            &library.store,
            WriteCommand::Patrons(PatronCommand::MigrateKohaRules(Box::new(batch))),
        ) else {
            panic!("the rules were not migrated");
        };
        assert_eq!(library.store.statuses_read_here().unwrap(), [1, 2]);
    }
}
