// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's situation read through the pool says what the next checkout, renewal and
//! hold decide, with the same values (evolution roadmap item W2-03, PR 1;
//! docs/specs/circulation/patrons.md, items 37 to 44).

use elzevir_app::catalog::{CatalogCommand, ItemData, NewItem};
use elzevir_domain::situation::{CheckoutLine, SituationLine};

use super::debt::owing;
use super::overdue_renewals::{choose, late};
use super::*;

fn now(at: &str) -> Zoned {
    format!("{at}[America/Sao_Paulo]").parse().unwrap()
}

fn situation(library: &Library, branch: BranchId, at: &str) -> Vec<SituationLine> {
    library
        .store
        .situation(library.patron, branch, &now(at))
        .unwrap()
        .unwrap()
}

/// An Item held at the annex, the desk of `Library::lend`.
fn annex_item(library: &Library, barcode: &str) {
    submit(
        &library.store,
        WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance: library.instance,
            item: ItemData {
                barcode: Some(barcode.to_owned()),
                ..ItemData::new("B2", "P1")
            },
        }))),
    )
    .unwrap();
}

#[test]
fn a_patron_in_good_standing_has_no_situation_and_an_unknown_one_has_none() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    let at = "2026-11-12T10:00:00-03:00";
    assert!(situation(&library, library.central, at).is_empty());
    library.lend("0001", at, false).unwrap();
    assert_eq!(
        library
            .store
            .situation(PatronId(9_999), library.central, &now(at))
            .unwrap(),
        None
    );
}

#[test]
fn a_debt_over_the_limit_is_listed_with_the_value_the_checkout_refuses_with() {
    let dir = tempfile::tempdir().unwrap();
    let library = owing(&dir);
    let at = "2026-11-12T10:00:00-03:00";
    let lines = situation(&library, library.annex, at);
    let [SituationLine::Checkout(CheckoutLine::Impossible(listed))] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    assert!(matches!(listed, Impossible::Debt(owed) if owed.owed == Money(600)));
    let Err(CheckoutRefusal::Impossible(refused)) = library.lend("0001", at, true) else {
        panic!("lent");
    };
    assert_eq!(refused, vec![listed.clone()]);
}

#[test]
fn an_expired_registration_is_listed_as_the_checkout_refuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    library.rules(&[("maxissueqty", "5"), ("issuelength", "7")]);
    // The category's enrolment ends on 2026-12-31.
    let at = "2027-01-04T10:00:00-03:00";
    let lines = situation(&library, library.annex, at);
    let [SituationLine::Checkout(CheckoutLine::Impossible(listed))] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    assert_eq!(listed, &Impossible::PatronExpired(date(2026, 12, 31)));
    let Err(CheckoutRefusal::Impossible(refused)) = library.lend("0001", at, true) else {
        panic!("lent");
    };
    assert_eq!(refused, vec![listed.clone()]);
}

#[test]
fn the_patrons_loan_limit_at_the_branch_is_listed_as_the_next_checkout_there_asks() {
    let dir = tempfile::tempdir().unwrap();
    let library = library(&dir);
    library.item("0001", ItemStatus::default());
    annex_item(&library, "0002");
    library.rules(&[
        ("maxissueqty", "5"),
        ("patron_maxissueqty", "1"),
        ("issuelength", "7"),
    ]);
    let at = "2026-11-12T10:00:00-03:00";
    // The loan is counted where its Item is now: at the annex, the desk.
    library.lend("0001", at, false).unwrap();
    assert!(situation(&library, library.central, at).is_empty());
    let lines = situation(&library, library.annex, at);
    let [SituationLine::Checkout(CheckoutLine::Confirm(Confirm::TooMany(listed)))] =
        lines.as_slice()
    else {
        panic!("{lines:?}");
    };
    assert_eq!((listed.count, listed.max_allowed.as_str()), (1, "1"));
    let Err(CheckoutRefusal::NeedsConfirmation(asked)) = library.lend("0002", at, false) else {
        panic!("lent");
    };
    assert_eq!(asked, vec![Confirm::TooMany(listed.clone())]);
}

#[test]
fn an_overdue_that_blocks_every_renewal_is_listed_and_one_that_blocks_its_own_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let library = late(&dir);
    let at = "2026-11-12T10:00:00-03:00";
    assert!(situation(&library, library.annex, at).is_empty());
    choose(&library, "block");
    let lines = situation(&library, library.annex, at);
    let [SituationLine::Renewal(listed)] = lines.as_slice() else {
        panic!("{lines:?}");
    };
    // 0002 is not overdue itself and still is not renewed, with the same refusal.
    assert_eq!(
        library.renew("0002", at, false).unwrap_err(),
        RenewRefusal::Refused(listed.clone())
    );
    choose(&library, "blockitem");
    assert!(situation(&library, library.annex, at).is_empty());
    library.renew("0002", at, false).unwrap();
}
