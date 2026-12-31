// SPDX-License-Identifier: GPL-3.0-or-later
//! The block matrix row of a title the patron already has against Koha's own code, recorded
//! by `tools/koha-parity/several_copies.pl` (docs/specs/circulation/desk-exceptions.md, items
//! 33 and 34), with each value of `AllowMultipleIssuesOnABiblio` saved in the institution row.

use super::*;
use crate::checkout::{CheckoutFacts, Confirm, FamilyDebt, ItemFacts, LoanHolder, check_checkout};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-several-copies-oracle.tsv");

/// Koha: `C4::Circulation::CanBookBeIssued` (`BIBLIO_ALREADY_ISSUED`). A copy the patron
/// already has is renewed in Elzevir, which has its own confirmation, so of those lines only
/// the title's question is compared.
#[test]
fn a_second_copy_of_a_title_asks_as_in_koha() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 16);
    for fields in lines {
        let [value, subscribed, other, this, _, confirm] = fields[..] else {
            panic!("{fields:?}");
        };
        let row = CirculationRow {
            allow_several_copies: Some(value == "1"),
            row_version: 7,
            ..CirculationRow::EMPTY
        };
        let facts = CheckoutFacts {
            suspended: None,
            overdue: 0,
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts {
                on_loan: (this == "1").then_some(LoanHolder::ThisPatron),
                ..ItemFacts::default()
            },
            too_many: None,
            held_for_another: None,
            // What the store reads: another copy, of a record nobody subscribes to.
            title_on_loan: other == "1" && subscribed == "0",
            younger_than: None,
            previous_loan: None,
            parts: None,
            pieces_missing: None,
            apart: None,
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let check = check_checkout(&facts, &policy.checkout());
        let asked = Confirm::TitleOnLoan {
            origin: Source::Institution { row_version: 7 },
        };
        assert_eq!(
            check.confirm.contains(&asked),
            confirm == "BIBLIO_ALREADY_ISSUED",
            "{fields:?}"
        );
        assert!(check.impossible.is_empty(), "{fields:?}");
    }
}
