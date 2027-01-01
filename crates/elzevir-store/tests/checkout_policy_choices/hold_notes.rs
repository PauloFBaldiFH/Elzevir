// SPDX-License-Identifier: GPL-3.0-or-later
//! The note of a hold: who may write one, and who reads it (docs/specs/circulation/holds.md,
//! item 7a).

use elzevir_app::holds::HoldPlaced;
use elzevir_domain::hold_note::{HoldNoteRefusal, MAX_NOTE};

use super::hold_end::{choose, taking_holds};
use super::*;

/// A hold of a new patron with `card` on the record of the only Item.
fn ask(
    library: &Library,
    card: &str,
    note: &str,
    by_patron: bool,
) -> Result<HoldPlaced, HoldRefused> {
    let request = HoldRequest {
        exception: None,
        patron: library.another_patron(card, library.central),
        barcode: "0001".to_owned(),
        level: HoldLevel::Record,
        pickup: library.annex,
        from: None,
        until: None,
        note: Some(note.to_owned()),
        at: "2026-11-20T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        send: None,
        by_patron,
    };
    match submit(
        &library.store,
        WriteCommand::Circulation(CirculationCommand::PlaceHold(request)),
    ) {
        Ok(WriteOutput::Circulation(CirculationOutput::HoldPlaced(placed))) => Ok(placed),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// The note of each hold, in the order they were placed.
fn notes(library: &Library) -> String {
    library.read(
        "SELECT group_concat(coalesce(note, '-'), '; ') FROM (SELECT * FROM holds ORDER BY id)",
    )
}

#[test]
fn the_staff_always_write_a_note_and_a_patron_where_the_library_lets_them() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_holds(&dir);
    ask(&library, "000201", " Volume 2, please \r\n", false).unwrap();
    // Refused whole, and an empty note is no note.
    let refused = ask(&library, "000202", "Volume 1", true);
    assert_eq!(refused, Err(HoldRefused::Note(HoldNoteRefusal::NotAllowed)));
    ask(&library, "000203", "  ", true).unwrap();
    assert_eq!(notes(&library), "Volume 2, please; -");

    choose(&library, ChoiceKey::PatronNotes, ChoiceValue::Boolean(true));
    ask(&library, "000204", "Volume 1", true).unwrap();
    for by_patron in [false, true] {
        let card = if by_patron { "000205" } else { "000206" };
        assert_eq!(
            ask(&library, card, &"a".repeat(MAX_NOTE + 1), by_patron),
            Err(HoldRefused::Note(HoldNoteRefusal::TooLong(MAX_NOTE + 1)))
        );
    }
    assert_eq!(notes(&library), "Volume 2, please; -; Volume 1");
}

/// The note comes with the hold the Item answers at check-in, and goes away with the hold.
#[test]
fn the_check_in_tells_the_note_of_the_hold_it_finds() {
    let dir = tempfile::tempdir().unwrap();
    let library = taking_holds(&dir);
    let placed = ask(&library, "000201", "Large print", false).unwrap();
    let back = library
        .give_back("0001", library.annex, "2026-11-20T11:00:00-03:00")
        .unwrap();
    let hold = back.hold.unwrap();
    assert_eq!(hold.found, HoldMatch::Reserved(placed.hold));
    assert_eq!(hold.note.as_deref(), Some("Large print"));
}
