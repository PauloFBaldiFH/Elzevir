// SPDX-License-Identifier: GPL-3.0-or-later
//! What was given back of the charges a payment paid, and the lines of an item that left the
//! catalog (docs/specs/circulation/account.md, items 32a and 45).

use elzevir_app::accounts::AccountLine;
use elzevir_app::item_deletion::ItemDeletion;

use super::*;

fn line(library: &Library, id: i64) -> AccountLine {
    let account = library.store.account(library.patron).unwrap();
    account.into_iter().find(|found| found.id.0 == id).unwrap()
}

#[test]
fn a_payment_says_what_was_given_back_of_the_charges_it_paid() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    charge(&library, 500, 2);
    let paid = pay(&library, PaymentKind::Payment, 1_000, &[1]).unwrap();
    let other = pay(&library, PaymentKind::Payment, 500, &[2]).unwrap();
    assert_eq!(line(&library, paid.credit.0).given_back, Money(0));
    reduce(&library, asked(&library, 1, HANDED, 800, 3)).unwrap();
    assert_eq!(line(&library, paid.credit.0).given_back, Money(800));
    // The payment of another charge has nothing to do with it.
    assert_eq!(line(&library, other.credit.0).given_back, Money(0));
    // Whoever insists voids it, as in Koha.
    let voided = void(&library, paid.credit.0, None).unwrap();
    assert_eq!(voided.amount, Money(1_000));
}

#[test]
fn a_charge_offers_the_discount_that_the_refusal_allows() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    charge(&library, 1_000, 1);
    assert_eq!(line(&library, 1).discountable, Money(1_000));
    pay(&library, PaymentKind::Payment, 600, &[1]).unwrap();
    reduce(&library, asked(&library, 1, CREDITED, 500, 2)).unwrap();
    let most = line(&library, 1).discountable;
    let more = reduce(
        &library,
        asked(&library, 1, Reduction::Discount, most.0 + 1, 3),
    );
    assert!(more.is_err(), "{more:?}");
    if most > Money(0) {
        reduce(&library, asked(&library, 1, Reduction::Discount, most.0, 4)).unwrap();
    }
}

#[test]
fn more_lines_than_one_payment_takes_are_refused_with_nothing_posted() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    for form in 1..=201 {
        charge(&library, 100, form);
    }
    let every: Vec<i64> = (1..=201).collect();
    let refused = pay(&library, PaymentKind::Payment, 20_100, &every);
    assert!(
        matches!(refused, Err(PayRefusal::TooManyLines)),
        "{refused:?}"
    );
    assert_eq!(
        library.read::<i64>("SELECT count(*) FROM account_lines"),
        201
    );
    let paid = pay(&library, PaymentKind::Payment, 20_000, &every[..200]).unwrap();
    assert_eq!(paid.owed, Money(100));
}

#[test]
fn the_fine_of_a_deleted_item_still_says_which_item_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[
        ("maxissueqty", "5"),
        ("issuelength", "7"),
        ("fine", "0.50"),
        ("chargeperiod", "1"),
    ]);
    library
        .lend("0001", "2026-11-19T10:00:00-03:00", false)
        .unwrap();
    library
        .give_back("0001", library.central, "2026-11-30T10:00:00-03:00")
        .unwrap();
    let before = line(&library, 1);
    assert_eq!(before.barcode.as_deref(), Some("0001"));
    let item = ItemId(library.read::<i64>("SELECT id FROM items WHERE barcode = '0001'"));
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::DeleteItems(
            ItemDeletion::new(vec![item]).unwrap(),
        )),
    )
    .unwrap();
    assert_eq!(line(&library, 1).barcode.as_deref(), Some("0001"));
}
