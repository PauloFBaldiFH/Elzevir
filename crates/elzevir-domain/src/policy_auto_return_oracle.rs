// SPDX-License-Identifier: GPL-3.0-or-later
//! The block matrix row of an Item on loan to another patron against Koha's own code,
//! recorded by `tools/koha-parity/auto_return.pl` (docs/specs/circulation/desk-exceptions.md,
//! items 31 and 32), with each value of `AutoReturnCheckedOutItems` saved in the institution
//! row. What `AddIssue` leaves behind is proven on the store, in `checkout_policy_choices`.

use super::*;
use crate::checkout::{
    Alert, CheckoutFacts, Confirm, FamilyDebt, ItemFacts, LoanHolder, check_checkout,
};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-auto-return-oracle.tsv");

/// Koha: `C4::Circulation::CanBookBeIssued` (`ISSUED_TO_ANOTHER` and
/// `RETURNED_FROM_ANOTHER`), then `AddIssue`.
#[test]
fn an_item_on_loan_to_another_patron_is_lent_as_in_koha() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 4);
    for fields in lines {
        let [
            value,
            on_loan,
            impossible,
            confirm,
            alerts,
            lent,
            still,
            returned,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            auto_return_checked_out: Some(value == "1"),
            ..CirculationRow::EMPTY
        };
        let facts = CheckoutFacts {
            suspended: None,
            overdue: 0,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts {
                on_loan: (on_loan == "1").then_some(LoanHolder::AnotherPatron),
                ..ItemFacts::default()
            },
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            pieces_missing: None,
            apart: None,
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let check = check_checkout(&facts, &policy.checkout());
        assert_eq!(impossible, "none");
        assert!(check.impossible.is_empty(), "{fields:?}");
        assert_eq!(
            check.confirm == [Confirm::IssuedToAnother],
            confirm == "ISSUED_TO_ANOTHER",
            "{fields:?}"
        );
        assert_eq!(
            check.alerts == [Alert::ReturnedFromAnother],
            alerts == "RETURNED_FROM_ANOTHER",
            "{fields:?}"
        );
        // Lent either way, and the other patron's loan is closed, never left open.
        assert_eq!((lent, still, returned), ("1", "0", on_loan), "{fields:?}");
    }
}
