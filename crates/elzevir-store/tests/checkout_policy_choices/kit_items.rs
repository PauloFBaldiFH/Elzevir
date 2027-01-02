// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items kept in a kit (docs/specs/circulation/kits.md, items 14 to 20), beside what Koha
//! answered on the oracle (`tools/koha-parity/item_bundles.pl`).

use elzevir_app::catalog::{CatalogReader as _, ItemView, LoanedUntil, Movement};
use elzevir_app::item_deletion::{DeleteRefusal, DeletedResult, ItemDeletion};
use elzevir_app::kit_pieces::{CountPieces, KitCommand, KitRefusal, KitsAsked};
use elzevir_domain::hold::HoldRefusal;
use elzevir_domain::pieces::CountRefusal;

use super::*;

const ORACLE: &str = include_str!("../../../elzevir-domain/tests/data/koha-kits-oracle.tsv");

const KIT: &str = "KIT";
const DAY: &str = "2026-11-20T10:00:00-03:00";

/// What Koha answered for the `case` of the kind `what`.
fn koha(what: &str, case: &str) -> &'static str {
    ORACLE
        .lines()
        .find_map(|line| {
            let rest = line.strip_prefix(what)?.strip_prefix('\t')?;
            rest.strip_prefix(case)?.strip_prefix('\t')
        })
        .unwrap_or_else(|| panic!("{what}: {case}"))
}

fn at(day: &str) -> Zoned {
    format!("{day}[America/Sao_Paulo]").parse().unwrap()
}

fn id(library: &Library, barcode: &str) -> ItemId {
    let found = library.store.item_at_the_desk(barcode).unwrap().unwrap();
    found.item
}

fn kit_command(library: &Library, command: KitCommand) -> Result<(), KitRefusal> {
    let command = WriteCommand::Circulation(CirculationCommand::Kit(command));
    match submit(&library.store, command) {
        Ok(WriteOutput::Circulation(CirculationOutput::KitChanged(_))) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Kit(
            refusal,
        )))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn put(library: &Library, kit: &str, barcode: &str) -> Result<(), KitRefusal> {
    let command = KitCommand::Put {
        kit: id(library, kit),
        barcode: barcode.to_owned(),
        at: at(DAY),
    };
    kit_command(library, command)
}

fn take_out(library: &Library, kit: &str, barcode: &str) -> Result<(), KitRefusal> {
    let command = KitCommand::TakeOut {
        kit: id(library, kit),
        item: id(library, barcode),
    };
    kit_command(library, command)
}

fn seen(library: &Library, barcode: &str) -> ItemView {
    let items = library.store.items(library.instance).unwrap();
    let mut found = items.into_iter();
    found
        .find(|item| item.barcode.as_deref() == Some(barcode))
        .unwrap()
}

/// A kit with "0001" and "0002" in it, and "0003" and "0004" on their own.
fn kit(dir: &tempfile::TempDir) -> Library {
    let library = library(dir);
    library.rules(&[
        ("maxissueqty", "9"),
        ("issuelength", "7"),
        ("reservesallowed", "9"),
        ("holds_per_record", "9"),
    ]);
    for barcode in [KIT, "0001", "0002", "0003", "0004"] {
        library.item(barcode, ItemStatus::default());
    }
    put(&library, KIT, "0001").unwrap();
    put(&library, KIT, "0002").unwrap();
    library
}

#[test]
fn what_koha_keeps_out_of_a_kit_is_kept_out() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    assert_eq!(koha("enter", "an Item of another record"), "made");
    let refused = |case: &str, exception: &str| {
        assert!(koha("enter", case).ends_with(exception), "{case}");
    };
    refused("itself", "IsBundle");
    assert_eq!(put(&library, KIT, KIT), Err(KitRefusal::Itself));
    refused("another bundle", "IsBundle");
    assert_eq!(put(&library, "0003", KIT), Err(KitRefusal::IsKit));
    refused("a piece of another bundle", "DuplicateID");
    assert_eq!(
        put(&library, "0003", "0001"),
        Err(KitRefusal::AlreadyInKit(KIT.to_owned()))
    );
    refused("into a piece", "IsBundle");
    assert_eq!(put(&library, "0001", "0003"), Err(KitRefusal::KitInKit));

    library.lend("0003", DAY, false).unwrap();
    refused("an Item on loan", "ItemIsCheckedOut");
    assert_eq!(put(&library, KIT, "0003"), Err(KitRefusal::ItemOnLoan));
    let other = library.another_patron("K2", library.central);
    library
        .hold(other, "0004", HoldLevel::Item, library.central)
        .unwrap();
    refused("an Item on hold", "ItemHasHolds");
    assert_eq!(put(&library, KIT, "0004"), Err(KitRefusal::ItemOnHold));

    library.give_back("0003", library.annex, DAY).unwrap();
    library.lend(KIT, DAY, false).unwrap();
    refused("into a bundle on loan", "BundleIsCheckedOut");
    assert_eq!(put(&library, KIT, "0003"), Err(KitRefusal::KitOnLoan));
    refused("out of a bundle on loan", "BundleIsCheckedOut");
    assert_eq!(take_out(&library, KIT, "0001"), Err(KitRefusal::KitOnLoan));

    // What is Elzevir's: the barcode nobody has, and the Item that is not there.
    assert_eq!(put(&library, KIT, "nada"), Err(KitRefusal::UnknownItem));
    assert_eq!(take_out(&library, KIT, "0004"), Err(KitRefusal::NotInKit));
}

fn cancel(library: &Library, patron: PatronId, hold: HoldId) {
    let cancellation = HoldCancellation {
        patron,
        hold,
        at: at(DAY),
        by_patron: false,
        reason: None,
    };
    let command = CirculationCommand::CancelHold(cancellation);
    submit(&library.store, WriteCommand::Circulation(command)).unwrap();
}

#[test]
fn an_item_in_a_kit_goes_with_it_only() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    assert!(koha("loan", "a piece by itself").starts_with("NOT_FOR_LOAN"));
    let Err(CheckoutRefusal::InKit(within)) = library.lend("0001", DAY, true) else {
        panic!("lent out of its kit");
    };
    assert_eq!(within.name, KIT);

    // Koha changes its status to say so; here it is left alone, and shown as such.
    assert!(koha("piece", "in the bundle").starts_with("3\t"));
    let item = seen(&library, "0001");
    assert_eq!(item.movement, Movement::InKit);
    assert_eq!((item.status.not_for_loan, item.due), (0, None));
    assert_eq!(item.statuses(), ["not_for_loan"]);
    assert!(!item.state().is_available());

    // Koha takes a hold that it never fills; here it is not taken (item 17).
    assert_eq!(koha("hold", "a piece by itself"), "OK");
    let other = library.another_patron("K2", library.central);
    assert_eq!(
        library
            .hold(other, "0001", HoldLevel::Item, library.central)
            .err(),
        Some(HoldRefused::Rules(HoldRefusal::OutOfCirculation))
    );
    // Where the library accepts it, it waits: the Item is of the kit still.
    let accept = |yes| {
        hold_end::choose(
            &library,
            ChoiceKey::HoldItemInKit,
            ChoiceValue::Boolean(yes),
        );
    };
    accept(true);
    let waits = library.hold(other, "0001", HoldLevel::Item, library.central);
    let waiting = waits.unwrap().hold;
    assert_eq!(seen(&library, "0001").movement, Movement::InKit);
    let back = library.give_back("0001", library.central, DAY).unwrap();
    assert!(back.in_kit.is_some());
    assert_eq!((back.hold, back.set_aside), (None, None));
    cancel(&library, other, waiting);
    accept(false);
    assert_eq!(koha("hold", "the bundle"), "OK");
    let of_the_kit = library.hold(other, KIT, HoldLevel::Item, library.central);
    cancel(&library, other, of_the_kit.unwrap().hold);

    // The kit is lent whole, and its Items are away until it is due.
    assert!(koha("loan", "the bundle").starts_with("-\t"));
    let lent = library.lend(KIT, DAY, false).unwrap();
    let told = Alert::Parts("Dom Casmurro (0001), Dom Casmurro (0002)".to_owned());
    assert!(lent.alerts.contains(&told), "{:?}", lent.alerts);
    assert_eq!(
        seen(&library, "0001").due,
        Some(LoanedUntil::Day(lent.due.date()))
    );

    // Read by itself, an Item is told to be of its kit, which stays on loan.
    assert!(koha("return", "a piece by itself").contains("InBundle"));
    let back = library.give_back("0001", library.central, DAY).unwrap();
    assert_eq!(back.in_kit.unwrap().name, KIT);
    assert!(koha("return", "the bundle").starts_with("yes"));
    let back = library.give_back(KIT, library.central, DAY).unwrap();
    assert!(back.in_kit.is_none());
    assert_eq!(seen(&library, "0001").due, None);

    assert_eq!(koha("piece", "taken out"), "0\t0\tno\tno");
    take_out(&library, KIT, "0001").unwrap();
    assert!(seen(&library, "0001").state().is_available());
    library.lend("0001", DAY, false).unwrap();
}

/// Counts the kit on `day`, with who is here.
fn count(library: &Library, day: &str, items: &[(&str, bool)]) -> Result<(), CirculationRefusal> {
    let command = CirculationCommand::CountPieces(CountPieces {
        item: id(library, KIT),
        counted: Vec::new(),
        items: (items.iter())
            .map(|(barcode, here)| (id(library, barcode), *here))
            .collect(),
        at: at(&format!("{day}T10:00:00-03:00")),
    });
    match submit(&library.store, WriteCommand::Circulation(command)) {
        Ok(_) => Ok(()),
        Err(CommandFailed::Rejected(WriteRefusal::Circulation(refusal))) => Err(refusal),
        other => panic!("{other:?}"),
    }
}

fn missing(library: &Library) -> Vec<(String, jiff::civil::Date)> {
    let asked = KitsAsked {
        branch: None,
        page: 1,
    };
    let list = library.store.incomplete_kits(asked).unwrap();
    (list.kits.into_iter().flat_map(|kit| kit.items))
        .filter_map(|item| Some((item.barcode?, item.missing_since?)))
        .collect()
}

#[test]
fn a_missing_item_is_told_and_the_kit_is_lent_without_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    let stale = CirculationRefusal::Pieces(CountRefusal::Stale.into());
    assert_eq!(count(&library, "2026-11-20", &[("0001", true)]), Err(stale));
    count(&library, "2026-11-20", &[("0001", true), ("0002", false)]).unwrap();
    count(&library, "2026-11-25", &[("0002", false), ("0001", true)]).unwrap();
    let gone = ("0002".to_owned(), date(2026, 11, 20));
    assert_eq!(missing(&library), [gone]);

    // Nobody is charged and it is not lost by itself; the kit is lent, telling it.
    assert!(koha("loan", "the bundle with a lost piece").starts_with("-\t"));
    assert_eq!(seen(&library, "0002").status, ItemStatus::default());
    let lent = library.lend(KIT, "2026-11-26T10:00:00-03:00", false);
    let told = Alert::PiecesMissing("Dom Casmurro (0002)".to_owned());
    let alerts = lent.unwrap().alerts;
    assert!(alerts.contains(&told), "{alerts:?}");

    // It turns up at the desk, by itself.
    let found = library.give_back("0002", library.annex, "2026-11-27T10:00:00-03:00");
    assert!(found.unwrap().in_kit.is_some());
    assert!(missing(&library).is_empty());
}

#[test]
fn neither_the_kit_nor_an_item_of_it_is_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let library = kit(&dir);
    let delete = |barcode: &str| {
        let listed = ItemDeletion::new(vec![id(&library, barcode)]).unwrap();
        let command = CatalogCommand::DeleteItems(listed);
        match submit(&library.store, WriteCommand::Catalog(command)) {
            Ok(WriteOutput::Catalog(CatalogOutput::ItemsDeleted(done))) => done.items[0].result,
            other => panic!("{other:?}"),
        }
    };
    for barcode in [KIT, "0001"] {
        let kept = DeletedResult::Refused(DeleteRefusal::InKit);
        assert_eq!(delete(barcode), kept);
    }
    take_out(&library, KIT, "0001").unwrap();
    take_out(&library, KIT, "0002").unwrap();
    for barcode in ["0001", KIT] {
        assert_eq!(delete(barcode), DeletedResult::Deleted);
    }
}
