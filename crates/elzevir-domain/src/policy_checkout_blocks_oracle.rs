// SPDX-License-Identifier: GPL-3.0-or-later
//! The checkout rows of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/checkout_blocks.pl` (docs/specs/circulation/desk-exceptions.md, items
//! 21 to 24): the loan limit, an Item not for loan and a lost Item, with each value of the
//! preference saved in the institution row, give through the single resolution the answer
//! Koha gives with the preference at the same value.

use super::*;
use crate::checkout::{
    Alert, CheckoutCheck, CheckoutFacts, Confirm, FamilyDebt, Impossible, ItemFacts, TooMany,
    TooManyReason, check_checkout,
};
use elzevir_data::RuleKind;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-checkout-blocks-oracle.tsv");

/// A patron with one loan of one allowed, when `reached`, and the Item as asked.
fn facts(reached: bool, item: ItemFacts) -> CheckoutFacts {
    CheckoutFacts {
        suspended: None,
        overdue: 0,
        expired_on: None,
        owed: Money(0),
        family: FamilyDebt::default(),
        item,
        too_many: reached.then(|| TooMany {
            reason: TooManyReason::Checkouts,
            count: 1,
            max_allowed: "1".to_owned(),
            rule: None,
            kind: RuleKind::Maxissueqty,
        }),
        held_for_another: None,
        title_on_loan: false,
        younger_than: None,
        previous_loan: None,
        parts: None,
        pieces_missing: None,
        apart: None,
    }
}

/// Where the only reason landed, and whether it needs an exception.
fn answer(check: &CheckoutCheck) -> (&'static str, bool) {
    match (
        check.impossible.as_slice(),
        check.confirm.as_slice(),
        check.alerts.as_slice(),
    ) {
        ([], [], []) => ("none", false),
        ([Impossible::TooMany(_) | Impossible::NotForLoan(_)], [], []) => ("impossible", false),
        ([], [reason], []) => ("confirm", reason.needs_exception()),
        ([], [], [Alert::Lost(1)]) => ("alert", false),
        _ => panic!("{check:?}"),
    }
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`TOO_MANY`, `NOT_FOR_LOAN`,
/// `NOT_FOR_LOAN_FORCING` and `ITEM_LOST`).
#[test]
fn the_checkout_rows_decide_as_koha_decides() {
    let lines: Vec<Vec<&str>> = ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    assert_eq!(lines.len(), 14);
    for fields in lines {
        let [key, value, situation, koha] = fields[..] else {
            panic!("{fields:?}");
        };
        let met = situation == "1";
        let mut row = CirculationRow::EMPTY;
        let mut item = ItemFacts::default();
        match key {
            "TOO_MANY" => row.allow_too_many_override = Some(value == "1"),
            "NOT_FOR_LOAN" => {
                row.allow_not_for_loan_override = Some(value == "1");
                item.not_for_loan = i64::from(met);
            }
            "ITEM_LOST" => {
                row.lost_item_checkout = Some(LostItemCheckout::from_koha(value).unwrap());
                item.lost = i64::from(met);
            }
            _ => panic!("{fields:?}"),
        }
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let facts = facts(key == "TOO_MANY" && met, item);
        let (decided, exception) = answer(&check_checkout(&facts, &policy.checkout()));
        assert_eq!(decided, koha, "{fields:?}");
        // A lost Item that asks is confirmed by anyone at the desk; the other two only pass
        // through an exception.
        assert_eq!(
            exception,
            decided == "confirm" && key != "ITEM_LOST",
            "{fields:?}"
        );
        if let [Confirm::Lost { origin, .. }] = check_checkout(&facts, &policy.checkout())
            .confirm
            .as_slice()
        {
            assert_eq!(*origin, Source::Institution { row_version: 0 });
        }
    }
}
