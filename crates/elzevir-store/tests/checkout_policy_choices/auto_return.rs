// SPDX-License-Identifier: GPL-3.0-or-later
//! The block matrix row of an Item on loan to another patron (evolution roadmap item W2-28;
//! docs/specs/circulation/desk-exceptions.md, item 31): the checkout returns it and lends
//! it in one step, after asking or not, as `AutoReturnCheckedOutItems` says.

use elzevir_domain::checkout::Alert;

use super::debt::save_money;
use super::*;

const AT: &str = "2026-11-12T10:00:00-03:00";

fn without_asking(library: &Library, on: bool) {
    save_money(
        library,
        Choice(ChoiceKey::AutoReturnCheckedOut),
        ChoiceValue::Boolean(on),
        Some("matrix test"),
    )
    .unwrap();
}

/// How many loans `patron` has.
fn loans_of(library: &Library, patron: PatronId) -> i64 {
    library.read(&format!(
        "SELECT count(*) FROM loans WHERE patron_id = {}",
        patron.0
    ))
}

/// How many loans ended, whoever they were of: these patrons keep no reading history.
fn returned(library: &Library) -> i64 {
    library.read("SELECT count(*) FROM returned_loans")
}

#[test]
fn a_confirmed_checkout_returns_the_item_and_lends_it() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let other = library.another_patron("0002", library.annex);
    library.lend_to(other, "0001", AT, false).unwrap();
    // By default the desk is asked, and nothing changes until it answers.
    assert_eq!(
        library.lend("0001", AT, false),
        Err(CheckoutRefusal::NeedsConfirmation(vec![
            Confirm::IssuedToAnother
        ]))
    );
    assert_eq!((loans_of(&library, other), returned(&library)), (1, 0));
    let done = library.lend("0001", AT, true).unwrap();
    assert_eq!(done.returned_from, Some(other));
    assert_eq!((loans_of(&library, other), returned(&library)), (0, 1));
    assert_eq!(loans_of(&library, library.patron), 1);
    // The Item left the desk with the patron: nothing sent it away in between.
    assert_eq!(library.read::<i64>("SELECT count(*) FROM transfers"), 0);
}

#[test]
fn the_library_may_have_it_returned_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let other = library.another_patron("0002", library.annex);
    library.lend_to(other, "0001", AT, false).unwrap();
    without_asking(&library, true);
    let done = library.lend("0001", AT, false).unwrap();
    assert_eq!(done.returned_from, Some(other));
    assert_eq!(done.alerts, [Alert::ReturnedFromAnother]);
    assert_eq!((loans_of(&library, other), returned(&library)), (0, 1));
    // The patron's own Item still asks to renew, and is not returned and lent again.
    assert_eq!(
        library.lend("0001", AT, false),
        Err(CheckoutRefusal::NeedsConfirmation(vec![Confirm::Renew]))
    );
    assert_eq!(library.lend("0001", AT, true), Err(CheckoutRefusal::OnLoan));
}

#[test]
fn a_late_loan_ended_by_the_next_checkout_charges_whoever_was_late() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    library.rules(&[("fine", "0.50"), ("chargeperiod", "1")]);
    let other = library.another_patron("0002", library.annex);
    library.lend_to(other, "0001", AT, false).unwrap();
    without_asking(&library, true);
    library
        .lend("0001", "2026-12-10T10:00:00-03:00", false)
        .unwrap();
    let charged = |patron: PatronId| {
        library.read::<i64>(&format!(
            "SELECT count(*) FROM account_lines WHERE patron_id = {}",
            patron.0
        ))
    };
    assert_eq!(charged(library.patron), 0);
    assert_eq!(charged(other), 1);
}

#[test]
fn a_checkout_refused_for_another_reason_returns_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let library = lending(&dir);
    let other = library.another_patron("0002", library.annex);
    library.lend_to(other, "0001", AT, false).unwrap();
    without_asking(&library, true);
    library.rules(&[("maxissueqty", "0")]);
    library.lend("0001", AT, true).unwrap_err();
    assert_eq!((loans_of(&library, other), returned(&library)), (1, 0));
}
