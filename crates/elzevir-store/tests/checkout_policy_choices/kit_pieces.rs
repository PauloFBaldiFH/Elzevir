// SPDX-License-Identifier: GPL-3.0-or-later
//! The pieces of a kit, counted and told (docs/specs/circulation/kits.md).

use elzevir_app::catalog::{PropertyEdit, PropertyStatements};
use elzevir_app::kit_pieces::{CountPieces, CountPiecesRefusal, KitsAsked};
use elzevir_domain::pieces::{
    CountRefusal, CountedPiece, MissingPiece, PIECES_PROPERTY, Piece, parts_with,
};
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::desk_blocks::turn;
use super::*;

fn pieces(all: &[(u32, &str)]) -> Vec<Piece> {
    all.iter()
        .map(|(count, name)| Piece {
            name: (*name).to_owned(),
            count: *count,
        })
        .collect()
}

fn item(library: &Library) -> ItemId {
    let found = library.store.item_at_the_desk("0001").unwrap().unwrap();
    found.item
}

/// Writes the list of "0001", as its page does.
fn list(library: &Library, all: &[(u32, &str)]) {
    let item = item(library);
    let kit = library.store.item_pieces(item).unwrap().unwrap();
    let edit = PropertyEdit {
        subject: EntityRef {
            entity: EntityKind::Item,
            id: item.0,
        },
        row_version: kit.row_version,
        changes: vec![PropertyStatements {
            property: PIECES_PROPERTY.to_owned(),
            statements: parts_with(&kit.statements, &pieces(all)),
        }],
    };
    let command = CatalogCommand::EditStatements(Box::new(edit));
    submit(&library.store, WriteCommand::Catalog(command)).unwrap();
}

/// Counts "0001" on `day`: how many there are, of what, and how many are here.
fn count(
    library: &Library,
    day: &str,
    counted: &[(u32, &str, u32)],
) -> Result<Vec<MissingPiece>, CountPiecesRefusal> {
    let asked = CountPieces {
        item: item(library),
        counted: counted
            .iter()
            .map(|(count, name, here)| CountedPiece {
                piece: pieces(&[(*count, name)]).remove(0),
                here: *here,
            })
            .collect(),
        items: Vec::new(),
        at: format!("{day}T10:00:00-03:00[America/Sao_Paulo]")
            .parse()
            .unwrap(),
    };
    let command = CirculationCommand::CountPieces(asked);
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(WriteOutput::Circulation(CirculationOutput::PiecesCounted { missing })) => Ok(missing),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Pieces(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn missing(missing: u32, name: &str, since: jiff::civil::Date) -> MissingPiece {
    MissingPiece {
        name: name.to_owned(),
        missing,
        since,
    }
}

fn incomplete(library: &Library, branch: Option<BranchId>) -> (u64, Vec<Vec<MissingPiece>>) {
    let asked = KitsAsked { branch, page: 1 };
    let list = library.store.incomplete_kits(asked).unwrap();
    let kits = list.kits.into_iter().map(|kit| kit.missing).collect();
    (list.total, kits)
}

fn kit(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.rules(&[("maxissueqty", "9"), ("issuelength", "7")]);
    library.item("0001", ItemStatus::default());
    library.item("0002", ItemStatus::default());
    library
}

#[test]
fn a_count_is_of_the_list_that_was_read_and_keeps_the_first_day() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    assert_eq!(
        count(&library, "2026-11-20", &[]),
        Err(CountPiecesRefusal::NoPieces)
    );
    list(&library, &[(24, "cards"), (1, "board")]);
    let first = date(2026, 11, 20);
    let short = [(24, "cards", 22), (1, "board", 0)];
    assert_eq!(
        count(&library, "2026-11-20", &short),
        Ok(vec![missing(2, "cards", first), missing(1, "board", first)])
    );
    let later = [(24, "cards", 20), (1, "board", 1)];
    assert_eq!(
        count(&library, "2026-11-25", &later),
        Ok(vec![missing(4, "cards", first)])
    );
    // What cannot be changes nothing.
    let more = CountRefusal::MoreThanThereAre {
        name: "board".to_owned(),
        here: 2,
        count: 1,
    };
    assert_eq!(
        count(
            &library,
            "2026-11-26",
            &[(24, "cards", 24), (1, "board", 2)]
        ),
        Err(more.into())
    );
    let stale = [(20, "cards", 20), (1, "board", 1)];
    assert_eq!(
        count(&library, "2026-11-26", &stale),
        Err(CountRefusal::Stale.into())
    );
    let still = vec![missing(4, "cards", first)];
    assert_eq!(incomplete(&library, None), (1, vec![still.clone()]));
    assert_eq!(incomplete(&library, Some(library.central)).0, 1);
    assert_eq!(incomplete(&library, Some(library.annex)).0, 0);

    // Fewer cards than were missing, then none on the list, then back again.
    list(&library, &[(3, "cards"), (1, "board")]);
    assert_eq!(
        incomplete(&library, None),
        (1, vec![vec![missing(3, "cards", first)]])
    );
    list(&library, &[(1, "board")]);
    assert_eq!(incomplete(&library, None), (0, vec![]));
    list(&library, &[]);
    let gone = library.store.item_pieces(item(&library)).unwrap().unwrap();
    assert!(gone.pieces().is_empty() && gone.missing().is_empty());
}

#[test]
fn the_desk_is_told_the_pieces_and_what_was_already_missing() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    let day = "2026-11-20T10:00:00-03:00";
    list(&library, &[(24, "cards"), (1, "board")]);
    count(
        &library,
        "2026-11-20",
        &[(24, "cards", 22), (1, "board", 1)],
    )
    .unwrap();
    let told = Alert::Parts("24 cards, 1 board".to_owned());
    let short = Alert::PiecesMissing("2 cards".to_owned());
    let alerts = library.lend("0001", day, false).unwrap().alerts;
    assert!(
        alerts.contains(&told) && alerts.contains(&short),
        "{alerts:?}"
    );
    let back = |checked: bool| {
        let request = CheckinRequest {
            barcode: "0001".to_owned(),
            desk: library.central,
            at: "2026-11-21T10:00:00-03:00[America/Sao_Paulo]"
                .parse()
                .unwrap(),
            returned: None,
            at_desk: true,
            parts_checked: checked,
            fill_hold: false,
            branch_desk: None,
        };
        submit(
            &library.store,
            WriteCommand::Circulation(CirculationCommand::Checkin(request)),
        )
    };
    let Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(done))) = back(false) else {
        panic!("not returned");
    };
    let told = done.parts.unwrap();
    assert_eq!(told.parts, "24 cards, 1 board");
    assert_eq!(told.missing.as_deref(), Some("2 cards"));

    // Where the library has the parts confirmed, the pieces are parts (item 8).
    turn(&library, Choice(ChoiceKey::ConfirmParts), true);
    assert!(library.lend("0001", day, false).is_err());
    let lent = library.lend("0001", day, true).unwrap();
    assert!(lent.alerts.contains(&short), "{:?}", lent.alerts);
    assert!(back(false).is_err());
    assert!(back(true).is_ok());

    // An Item without a list says nothing.
    let plain = library.lend("0002", day, false).unwrap();
    assert!(plain.alerts.is_empty(), "{:?}", plain.alerts);
}
