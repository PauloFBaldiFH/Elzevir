// SPDX-License-Identifier: GPL-3.0-or-later
//! The renewal of a loan when the other copies fill the holds of its record (evolution
//! roadmap item W2-28; docs/specs/circulation/renewal.md, item 2a).

use super::*;

const AT: &str = "2026-11-20T10:00:00-03:00";

fn choose(library: &Library) {
    let row_version = library.store.circulation_row().unwrap().row_version;
    let saved = change(
        library,
        CirculationSettingsCommand::Save {
            choice: Choice(ChoiceKey::RenewWhenCopiesFillHolds),
            value: ChoiceValue::Boolean(true),
            row_version,
            reason: None,
        },
    );
    assert!(
        matches!(saved, Ok(WriteOutput::CirculationSettings)),
        "{saved:?}"
    );
}

fn renews(library: &Library) -> bool {
    match library.renew("0001", AT, false) {
        Ok(_) => true,
        Err(RenewRefusal::Refused(RenewalRefusal::OnHold)) => false,
        Err(refusal) => panic!("{refusal:?}"),
    }
}

/// `0001` is on loan and the record has two more copies, `0002` and `0003`, on the shelf.
fn waited_for(dir: &tempfile::TempDir, holds: usize) -> Library {
    let library = lending(dir);
    library.rules(&[("reservesallowed", ""), ("onshelfholds", "1")]);
    library.lend("0001", AT, false).unwrap();
    for card in ["0002", "0003", "0004"].iter().take(holds) {
        let waiting = library.another_patron(card, library.central);
        library
            .hold(waiting, "0001", HoldLevel::Record, library.central)
            .unwrap();
    }
    library
}

#[test]
fn a_loan_renews_when_there_is_a_copy_for_each_hold_and_the_library_chose_so() {
    for (holds, enough) in [(1, true), (2, true), (3, false)] {
        let dir = tempfile::tempdir().unwrap();
        let library = waited_for(&dir, holds);
        assert!(!renews(&library), "{holds} holds, by default");
        choose(&library);
        assert_eq!(renews(&library), enough, "{holds} holds");
    }
}

#[test]
fn a_copy_that_leaves_the_shelf_serves_nobody() {
    let dir = tempfile::tempdir().unwrap();
    let library = waited_for(&dir, 2);
    choose(&library);
    set_status(&library, "0003", (StatusKind::Lost, 0, 1), AT).unwrap();
    assert!(!renews(&library));
}

#[test]
fn a_hold_on_the_item_itself_still_stops_the_renewal() {
    let dir = tempfile::tempdir().unwrap();
    let library = waited_for(&dir, 0);
    choose(&library);
    let waiting = library.another_patron("0002", library.central);
    library
        .hold(waiting, "0001", HoldLevel::Item, library.central)
        .unwrap();
    assert!(!renews(&library));
}
