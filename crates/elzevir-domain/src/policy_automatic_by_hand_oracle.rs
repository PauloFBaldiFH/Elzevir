// SPDX-License-Identifier: GPL-3.0-or-later
//! A loan that renews itself, renewed by hand, and which loans a checkout marks for that,
//! against Koha's own code, recorded by `tools/koha-parity/automatic_by_hand.pl`
//! (docs/specs/circulation/renewal.md, item 2c; automatic-renewal.md, item 1).

use elzevir_data::RuleKind;
use jiff::civil::date;

use super::*;
use crate::auto_renewal::marks_loan;
use crate::catalog::{BranchId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::expired_patron::ExpiredPatronBlocks;
use crate::patron::PatronCategoryId;
use crate::renewal::{RenewalFacts, RenewalRefusal, can_renew};

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-automatic-by-hand-oracle.tsv");

const AT: RuleScopeKey = RuleScopeKey {
    branch: Some(BranchId(1)),
    category: Some(PatronCategoryId(1)),
    policy: Some(PolicyId(1)),
};

fn cases(kind: &str, count: usize) -> Vec<Vec<&'static str>> {
    let cases: Vec<Vec<_>> = ORACLE
        .lines()
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(|fields| fields[0] == kind)
        .collect();
    assert_eq!(cases.len(), count, "{kind}");
    cases
}

fn rule(kind: RuleKind, value: &str) -> CirculationRule {
    CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    }
}

/// Koha: `C4::Circulation::CanBookBeRenewed` and `_CanBookBeAutoRenewed`.
#[test]
fn a_loan_that_renews_itself_is_renewed_by_hand_where_koha_renews_it() {
    let policy = CirculationPolicy::resolve(
        &CirculationFile::default(),
        &CirculationRow {
            expired_patron_may_not: Some(ExpiredPatronBlocks::from_koha("renew")),
            debt_blocks_automatic_renewal: Some(true),
            renewal_debt_limit: Some(MoneyLimit::Above(Money(500))),
            ..CirculationRow::EMPTY
        },
    );
    let at = |day: i8| {
        date(2026, 12, day)
            .at(12, 0, 0, 0)
            .in_tz("America/Sao_Paulo")
            .unwrap()
    };
    for fields in cases("renew", 192) {
        let [_, marked, on, staff, expired, ended, debt, allowed, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let mut rules = vec![
            rule(RuleKind::Renewalsallowed, allowed),
            rule(RuleKind::Noautorenewalbefore, "3"),
            rule(RuleKind::Lengthunit, "days"),
        ];
        match ended {
            "after" => rules.push(rule(RuleKind::NoAutoRenewalAfter, "5")),
            "limit" => rules.push(rule(RuleKind::NoAutoRenewalAfterHardLimit, "2026-12-14")),
            _ => {}
        }
        let facts = RenewalFacts {
            rules: &rules,
            at: AT,
            due: at(16),
            renewals: 0,
            on_site: false,
            restricted: false,
            other_overdue: false,
            expired: expired == "1",
            automatic: (marked == "1" && on == "1").then(|| at(5)),
            balance: Money(debt.parse::<i64>().unwrap() * 100),
            on_hold: false,
            recalled: false,
            left_out: None,
            wanted_back: None,
            now: at(15),
        };
        let decided = match can_renew(&facts, &policy.renewal(), staff == "1") {
            Ok(()) => "ok",
            Err(RenewalRefusal::AutomaticExpired { .. }) => "auto_account_expired",
            Err(RenewalRefusal::AutomaticTooLate { .. }) => "auto_too_late",
            Err(RenewalRefusal::AutomaticDebt { .. }) => "auto_too_much_owing",
            Err(RenewalRefusal::TooMany { .. }) => "too_many",
            Err(RenewalRefusal::TooMuchOwing { .. }) => "too_much_owing",
            Err(other) => panic!("{other:?}"),
        };
        assert_eq!(decided, answer, "{fields:?}");
    }
}

/// Koha: `C4::Circulation::AddIssue`.
#[test]
fn a_checkout_marks_the_loan_where_koha_marks_it() {
    for fields in cases("mark", 8) {
        let [_, value, asked, marked] = fields[..] else {
            panic!("{fields:?}");
        };
        let rules: Vec<_> = (value != "-")
            .then(|| rule(RuleKind::AutoRenew, value))
            .into_iter()
            .collect();
        assert_eq!(
            asked == "1" || marks_loan(&rules, &AT),
            marked == "1",
            "{fields:?}"
        );
    }
}
