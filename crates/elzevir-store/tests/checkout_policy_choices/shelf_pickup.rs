// SPDX-License-Identifier: GPL-3.0-or-later
//! Picking a hold up at a branch that has the title on the shelf (evolution roadmap item
//! W2-28; docs/specs/circulation/holds.md, item 4.10).

use elzevir_app::loans::LoanDesk as _;
use elzevir_app::patrons::CategoryChange;
use elzevir_domain::hold::HoldChoices;
use elzevir_domain::patron::PatronCategoryId;

use super::hold_subjects::turn_off;
use super::*;

const AT: &str = "2026-11-20T10:00:00-03:00";

fn choices(library: &Library) -> HoldChoices {
    library
        .store
        .hold_choices(library.patron, library.instance, date(2026, 11, 20))
        .unwrap()
        .unwrap()
}

#[test]
fn a_patron_fetches_the_title_from_the_shelf_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("reservesallowed", ""), ("holds_per_record", "9")]);
    let record = HoldLevel::Record;
    let ask = |patron, pickup, by_patron| {
        library
            .hold_asked(patron, "0001", (record, pickup), by_patron)
            .map(|placed| placed.priority)
    };
    let here = library.central;
    let other = library.another_patron("0002", here);
    // As in Koha at first: every branch may be chosen.
    assert_eq!(choices(&library).closed, []);
    assert_eq!(ask(other, here, true), Ok(1));

    turn_off(&library, ChoiceKey::PickupWhereOnShelf);
    let offered = choices(&library);
    assert_eq!(offered.closed, [here]);
    assert!(offered.any_item, "the other branch is still open");
    let refused = Err(HoldRefused::Rules(HoldRefusal::TitleAtPickup));
    assert_eq!(ask(library.patron, here, true), refused);
    assert_eq!(ask(library.patron, library.annex, true), Ok(2));
    // The desk is not held to it.
    assert_eq!(ask(library.patron, here, false), Ok(3));

    // The category the library left out of the rule chooses any branch.
    let category = PatronCategoryId(library.read("SELECT category_id FROM patrons LIMIT 1"));
    let allow = |allowed| {
        let change =
            PatronCommand::ChangeCategory(CategoryChange::SetShelfPickup { category, allowed });
        submit(&library.store, WriteCommand::Patrons(change)).unwrap();
    };
    allow(true);
    assert_eq!(choices(&library).closed, []);
    assert_eq!(ask(library.patron, here, true), Ok(4));
    allow(false);
    assert_eq!(ask(library.patron, here, true), refused);

    // With every Item lent, nothing is left to fetch.
    for barcode in ["0001", "0002", "0003"] {
        library.lend(barcode, AT, true).unwrap();
    }
    assert_eq!(choices(&library).closed, []);
    // Each loan ended one of the three holds of the patron.
    assert_eq!(ask(library.patron, here, true), Ok(2));
}
