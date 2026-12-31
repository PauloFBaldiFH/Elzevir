// SPDX-License-Identifier: GPL-3.0-or-later
//! The parts an Item comes with, told or confirmed at the desk (docs/specs/circulation/
//! check-in.md, item 34; checkout.md, item 23j).

use elzevir_app::loans::CheckinRefusal;

use super::desk_blocks::turn;
use super::*;

const PARTS: Choice = Choice(ChoiceKey::ConfirmParts);

/// Returns "0001" at the desk; `checked` when it says that every part is there.
fn give_back(library: &Library, checked: bool) -> Result<Option<String>, CheckinRefusal> {
    let request = CheckinRequest {
        barcode: "0001".to_owned(),
        desk: library.annex,
        at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap(),
        returned: None,
        at_desk: true,
        parts_checked: checked,
        fill_hold: false,
        branch_desk: None,
    };
    let command = CirculationCommand::Checkin(request);
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) => {
            Ok(done.parts.map(|told| told.parts))
        }
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Checkin(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

/// Off, as in Koha, both operations only tell the parts. On, the Item neither goes out nor
/// comes back until the desk says that they are all there, and a refused return leaves the
/// loan as it was.
#[test]
fn the_parts_are_told_or_confirmed_as_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.rules(&[("maxissueqty", "9"), ("issuelength", "7")]);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "INSERT OR IGNORE INTO ontology_names(name) VALUES ('note'), ('Note'), ('noteType');
             INSERT INTO statements(id, subject_kind, subject_id, position, property, class, label)
             SELECT 9000, 4, i.id, 90, p.id, c.id, '2 discos'
             FROM items i, ontology_names p, ontology_names c
             WHERE i.barcode = '0001' AND p.name = 'note' AND c.name = 'Note';
             INSERT INTO statements(parent, position, property, literal)
             SELECT 9000, 0, id, 'accompanying material' FROM ontology_names
             WHERE name = 'noteType';",
        )
        .unwrap();
    let day = "2026-11-20T10:00:00-03:00";
    let parts = || "2 discos".to_owned();

    let done = library.lend("0001", day, false).unwrap();
    assert!(done.alerts.contains(&Alert::Parts(parts())));
    assert_eq!(give_back(&library, false), Ok(Some(parts())));

    turn(&library, PARTS, true);
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = library.lend("0001", day, false) else {
        panic!("the parts are to be confirmed");
    };
    assert!(matches!(&asked[..], [Confirm::Parts { parts, .. }] if parts == "2 discos"));
    library.lend("0001", day, true).unwrap();
    assert_eq!(
        give_back(&library, false),
        Err(CheckinRefusal::PartsToCheck(parts()))
    );
    let lent = || -> i64 {
        connection
            .query_row("SELECT count(*) FROM loans", [], |row| row.get(0))
            .unwrap()
    };
    assert_eq!(lent(), 1);
    assert_eq!(give_back(&library, true), Ok(Some(parts())));
    assert_eq!(lent(), 0);
    // An Item with no parts asks nothing.
    library.lend("0002", day, false).unwrap();
}
