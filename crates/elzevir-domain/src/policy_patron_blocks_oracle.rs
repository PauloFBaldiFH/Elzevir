// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron rows of the block matrix against Koha's own code, recorded by
//! `tools/koha-parity/patron_blocks.pl` (docs/specs/circulation/desk-exceptions.md, items
//! 28 to 30): a patron with an overdue loan at checkout and a suspended patron at renewal,
//! with each value of the preference saved in the institution row, get Koha's answer.

use super::*;
use crate::checkout::{CheckoutFacts, Confirm, FamilyDebt, Impossible, ItemFacts, check_checkout};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::renewal::{RenewalFacts, RenewalRefusal, can_renew};
use crate::suspension::SuspensionEnd;
use elzevir_data::RuleKind;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-patron-blocks-oracle.tsv");

/// The recorded lines of `preference`, as value, overdue, suspended, override and answer.
fn lines(preference: &str) -> Vec<(&'static str, bool, bool, bool, &'static str)> {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == preference)
        .map(|fields| {
            let [_, value, overdue, suspended, passed, answer] = fields[..] else {
                panic!("{fields:?}");
            };
            (
                value,
                overdue == "1",
                suspended == "1",
                passed == "1",
                answer,
            )
        })
        .collect()
}

fn policy(row: &CirculationRow) -> CirculationPolicy {
    CirculationPolicy::resolve(&CirculationFile::default(), row)
}

/// Koha: `C4::Circulation::CanBookBeIssued` (`USERBLOCKEDOVERDUE`).
#[test]
fn an_overdue_loan_stops_a_checkout_as_in_koha() {
    let lines = lines("OverduesBlockCirc");
    assert_eq!(lines.len(), 12);
    for (value, overdue, suspended, passed, koha) in lines {
        assert!(!passed);
        let row = CirculationRow {
            overdues_block_checkout: Some(OverduesBlockCheckout::from_koha(value).unwrap()),
            ..CirculationRow::EMPTY
        };
        let facts = CheckoutFacts {
            suspended: suspended.then_some(SuspensionEnd::WhenLifted),
            overdue: usize::from(overdue),
            expired_on: None,
            owed: Money(0),
            family: FamilyDebt::default(),
            item: ItemFacts::default(),
            too_many: None,
            held_for_another: None,
            title_on_loan: false,
            younger_than: None,
            previous_loan: None,
            parts: None,
            pieces_missing: None,
            apart: None,
        };
        let check = check_checkout(&facts, &policy(&row).checkout());
        let answer = if check
            .impossible
            .iter()
            .any(|reason| matches!(reason, Impossible::Overdue(_)))
        {
            "impossible"
        } else if check
            .confirm
            .iter()
            .any(|reason| matches!(reason, Confirm::Overdue(_)))
        {
            "confirm"
        } else {
            "none"
        };
        assert_eq!(answer, koha, "{value} {overdue} {suspended}");
    }
}

/// Koha: `C4::Circulation::CanBookBeRenewed` (`restriction`).
#[test]
fn a_suspension_stops_a_renewal_as_in_koha() {
    let lines = lines("RestrictionBlockRenewing");
    assert_eq!(lines.len(), 8);
    let now = jiff::civil::date(2026, 11, 19)
        .at(10, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap();
    let rules = [CirculationRule {
        scope: RuleScopeKey::default(),
        kind: RuleKind::Renewalsallowed,
        value: "3".to_owned(),
    }];
    for (value, overdue, suspended, passed, koha) in lines {
        assert!(!overdue);
        let row = CirculationRow {
            restriction_blocks_renewing: Some(value == "1"),
            ..CirculationRow::EMPTY
        };
        let facts = RenewalFacts {
            expired: false,
            automatic: None,
            rules: &rules,
            at: RuleScopeKey::default(),
            due: now.checked_add(jiff::Span::new().days(5)).unwrap(),
            renewals: 0,
            on_site: false,
            restricted: suspended,
            other_overdue: false,
            balance: Money(0),
            on_hold: false,
            left_out: None,
            wanted_back: None,
            now: now.clone(),
        };
        let answer = match can_renew(&facts, &policy(&row).renewal(), passed) {
            Ok(()) => "renews",
            Err(RenewalRefusal::Restricted { origin }) => {
                assert_eq!(origin, Source::Institution { row_version: 0 });
                "restriction"
            }
            Err(refusal) => panic!("{refusal:?}"),
        };
        assert_eq!(answer, koha, "{value} {suspended} {passed}");
    }
}
