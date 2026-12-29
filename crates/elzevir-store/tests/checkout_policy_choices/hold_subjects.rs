// SPDX-License-Identifier: GPL-3.0-or-later
//! What a library leaves out of holds (evolution roadmap item W2-28;
//! docs/specs/circulation/holds.md, item 6a): damaged Items, and titles the patron has.

use elzevir_app::holds_to_pull::{PullFilter, PullOrder, PullPart};

use super::*;

const AT: &str = "2026-11-20T10:00:00-03:00";

pub(super) fn turn_off(library: &Library, choice: ChoiceKey) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    let saved = change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(choice),
            value: ChoiceValue::Boolean(false),
            row_version,
            reason: None,
        },
    );
    assert!(
        matches!(saved, Ok(WriteOutput::CirculationSettings)),
        "{saved:?}"
    );
}

#[test]
fn a_damaged_item_takes_and_fills_no_hold_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let damaged = ItemStatus {
        damaged: 1,
        ..ItemStatus::default()
    };
    library.item("0004", damaged);
    library.rules(&[("reservesallowed", ""), ("onshelfholds", "1")]);
    let waiting = library.another_patron("0002", library.central);
    library
        .hold(waiting, "0004", HoldLevel::Record, library.central)
        .unwrap();
    let found = || {
        library
            .give_back("0004", library.central, AT)
            .unwrap()
            .hold
            .is_some()
    };
    let to_pull = || {
        library
            .store
            .holds_to_pull(
                PullFilter::opening(date(2026, 11, 20), date(2026, 11, 20), None),
                date(2026, 11, 20),
                PullOrder::default(),
                PullPart::Whole,
            )
            .unwrap()
            .rows
            .iter()
            .flat_map(|row| &row.items)
            .filter(|item| item.barcode == "0004")
            .count()
    };
    assert_eq!((found(), to_pull()), (true, 1));
    turn_off(&library, ChoiceKey::HoldsOnDamagedItems);
    assert_eq!((found(), to_pull()), (false, 0));
    let refused = library.hold(library.patron, "0004", HoldLevel::Item, library.central);
    assert_eq!(
        refused.map(|placed| placed.priority),
        Err(HoldRefused::Rules(HoldRefusal::Damaged))
    );
    // Another Item of the record may still be held.
    library
        .hold(library.patron, "0002", HoldLevel::Item, library.central)
        .unwrap();
}

#[test]
fn a_title_the_patron_has_is_not_held_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("reservesallowed", ""), ("onshelfholds", "1")]);
    library.lend("0001", AT, false).unwrap();
    turn_off(&library, ChoiceKey::HoldsOnOwnLoans);
    for level in [HoldLevel::Record, HoldLevel::Item] {
        let refused = library.hold(library.patron, "0002", level, library.central);
        assert_eq!(
            refused.map(|placed| placed.priority),
            Err(HoldRefused::Rules(HoldRefusal::AlreadyLent))
        );
    }
    // The choice is about the patron who has it.
    let other = library.another_patron("0002", library.central);
    library
        .hold(other, "0002", HoldLevel::Record, library.central)
        .unwrap();
    library.give_back("0001", library.central, AT).unwrap();
    library
        .hold(library.patron, "0001", HoldLevel::Record, library.central)
        .unwrap();
}
