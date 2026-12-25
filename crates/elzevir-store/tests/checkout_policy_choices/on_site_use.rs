// SPDX-License-Identifier: GPL-3.0-or-later
//! On-site loans of who cannot borrow (evolution roadmap item W2-29;
//! docs/specs/circulation/checkout.md, item 23b).

use super::hold_end::choose;
use super::on_site::{AT, lend, reading_room};
use super::*;

/// The refusals the desk is told a loan went past.
fn passed(done: &CheckedOut) -> Vec<&Impossible> {
    done.alerts
        .iter()
        .filter_map(|alert| match alert {
            Alert::OnSiteAnyway(reason) => Some(reason),
            _ => None,
        })
        .collect()
}

#[test]
fn who_cannot_borrow_uses_an_item_on_site_only_when_the_library_chose_so() {
    let dir = tempfile::tempdir().unwrap();
    let library = reading_room(&dir, "0");
    // The enrolment of the category ends on 2026-12-31.
    let late = AT.replace("2026-11-12", "2027-01-05");
    library.item(
        "0004",
        ItemStatus {
            withdrawn: 1,
            ..ItemStatus::default()
        },
    );
    assert!(matches!(
        lend(&library, "0004", &late, true),
        Err(CheckoutRefusal::Impossible(reasons))
            if matches!(reasons[..], [Impossible::PatronExpired(_), Impossible::Withdrawn])
    ));
    choose(
        &library,
        ChoiceKey::OnSiteWhenBlocked,
        ChoiceValue::Boolean(true),
    );
    // Only what a checkout asks any desk account to confirm still asks: the limit is zero.
    assert_eq!(
        lend(&library, "0004", &late, true),
        Err(CheckoutRefusal::NeedsConfirmation(vec![
            Confirm::PatronCannotBorrow
        ]))
    );
    library.rules(&[("maxissueqty", "5")]);
    let done = lend(&library, "0004", &late, true).unwrap();
    assert!(
        matches!(
            passed(&done)[..],
            [Impossible::PatronExpired(_), Impossible::Withdrawn]
        ),
        "{done:?}"
    );
    // The on-site limit is one, which only a desk exception passes otherwise.
    let over = lend(&library, "0001", &late, true).unwrap();
    assert!(
        matches!(
            passed(&over)[..],
            [Impossible::PatronExpired(_), Impossible::TooMany(_)]
        ),
        "{over:?}"
    );
    // A regular loan is refused as before, and so is an Item the patron already has.
    assert!(matches!(
        lend(&library, "0002", &late, false),
        Err(CheckoutRefusal::Impossible(_))
    ));
    assert_eq!(
        lend(&library, "0001", &late, true),
        Err(CheckoutRefusal::NeedsConfirmation(vec![Confirm::Renew]))
    );
}
