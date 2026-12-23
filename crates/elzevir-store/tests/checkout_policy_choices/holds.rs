// SPDX-License-Identifier: GPL-3.0-or-later
//! The group "Holds" (evolution roadmap item W2-28;
//! docs/specs/operations/policy-choices.md, item 31): the total of holds of a patron saved
//! by the library decides the next hold, at the desk and from the patron.

use super::*;

fn save_total(library: &Library, total: u32) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    let saved = change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::TotalHoldsLimit),
            value: ChoiceValue::WholeNumber(total),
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
fn the_total_of_holds_saved_decides_the_next_hold() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library.rules(&[("reservesallowed", ""), ("holds_per_record", "2")]);
    let asked = (HoldLevel::Record, library.central);
    let place = |by_patron| library.hold_asked(library.patron, "0001", asked, by_patron);
    place(false).unwrap();

    save_total(&library, 1);
    for by_patron in [true, false] {
        assert_eq!(
            place(by_patron).map(|placed| placed.priority),
            Err(HoldRefused::Rules(HoldRefusal::HoldLimit { limit: 1 })),
        );
    }

    // Zero is no limit, as in Koha.
    save_total(&library, 0);
    assert_eq!(place(true).map(|placed| placed.priority), Ok(2));
}
