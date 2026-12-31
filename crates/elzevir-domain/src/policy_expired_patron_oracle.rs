// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron whose enrolment ended, and the debt that stops a renewal, against Koha's own
//! code, recorded by `tools/koha-parity/expired_patron.pl` (docs/specs/opac/patron-account.md,
//! item 23a; docs/specs/circulation/renewal.md, item 2), with each value of the choices saved
//! in the institution row.

use elzevir_data::RuleKind;
use jiff::Zoned;
use jiff::civil::date;

use super::*;
use crate::auto_renewal::{AutoRenewal, auto_renewal};
use crate::catalog::{BranchId, PolicyId};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::expired_patron::{ExpiredPatronBlocks, OwnAction};
use crate::hold::HoldsApart;
use crate::hold::{HoldPatron, HoldRefusal, check_patron};
use crate::patron::PatronCategoryId;
use crate::renewal::{RenewalFacts, RenewalRefusal, can_renew};
use crate::rule_branch::HoldRules;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-expired-patron-oracle.tsv");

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

fn blocking(text: &str) -> CirculationPolicy {
    CirculationPolicy::resolve(
        &CirculationFile::default(),
        &CirculationRow {
            expired_patron_may_not: Some(ExpiredPatronBlocks::from_koha(text)),
            renewal_debt_limit: Some(MoneyLimit::Above(Money(500))),
            ..CirculationRow::EMPTY
        },
    )
}

fn money(text: &str) -> Money {
    Money(text.parse::<i64>().unwrap() * 100)
}

/// The enrolment has ended when its last day is behind.
fn expired(ends_in: &str) -> bool {
    ends_in.parse::<i64>().unwrap() < 0
}

fn at(day: i8, hour: i8) -> Zoned {
    date(2026, 12, day)
        .at(hour, 0, 0, 0)
        .in_tz("America/Sao_Paulo")
        .unwrap()
}

/// The recorder's loan: lent ten days ago, due tomorrow, with five days to renew by itself
/// where it is too late.
fn rules(late: bool) -> Vec<CirculationRule> {
    [
        (RuleKind::Renewalsallowed, "5"),
        (RuleKind::Noautorenewalbefore, "3"),
        (RuleKind::Lengthunit, "days"),
        (RuleKind::NoAutoRenewalAfter, if late { "5" } else { "" }),
    ]
    .map(|(kind, value)| CirculationRule {
        kind,
        scope: RuleScopeKey::default(),
        value: value.to_owned(),
    })
    .to_vec()
}

fn facts(rules: &[CirculationRule], expired: bool, balance: Money) -> RenewalFacts<'_> {
    RenewalFacts {
        rules,
        at: AT,
        due: at(16, 23),
        renewals: 0,
        on_site: false,
        restricted: false,
        expired,
        automatic: None,
        other_overdue: false,
        balance,
        on_hold: false,
        recalled: false,
        left_out: None,
        wanted_back: None,
        now: at(15, 12),
    }
}

/// What Koha answers for a renewal the cron asks, or the desk.
fn renewal(facts: &RenewalFacts<'_>, policy: &CirculationPolicy, cron: bool) -> &'static str {
    if !cron {
        return match can_renew(facts, &policy.renewal(), false) {
            Ok(()) => "ok",
            Err(RenewalRefusal::TooMuchOwing { .. }) => "too_much_owing",
            Err(other) => panic!("{other:?}"),
        };
    }
    match auto_renewal(facts, &policy.renewal(), &at(5, 10)) {
        AutoRenewal::Renewed { .. } => "ok",
        AutoRenewal::Refused(why) => why.code(),
    }
}

/// Koha: `Koha::Patron::can_place_holds`, as the OPAC asks it.
#[test]
fn a_patron_s_own_hold_is_refused_where_koha_refuses_it() {
    for fields in cases("hold", 36) {
        let [_, blocked, ends_in, debt, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let patron = HoldPatron {
            branch: BranchId(1),
            rules_of: HoldRules::Patron,
            apart: HoldsApart::No,
            category: PatronCategoryId(1),
            suspended: false,
            expired: expired(ends_in),
            balance: money(debt),
        };
        let policy = blocking(blocked);
        let decided = check_patron(&patron, 0, &policy.hold(HoldPlacer::Patron));
        assert_eq!(
            decided.as_ref().map_or_else(HoldRefusal::code, |()| "ok"),
            answer,
            "{fields:?}"
        );
        // The desk places the same hold.
        assert!(check_patron(&patron, 0, &policy.hold(HoldPlacer::Staff)).is_ok());
    }
}

/// Koha: `opac/opac-renew.pl`.
#[test]
fn a_patron_s_own_renewal_is_refused_where_koha_refuses_it() {
    for fields in cases("own", 18) {
        let [_, blocked, ends_in, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let refused = expired(ends_in)
            && blocking(blocked)
                .expired_patron_may_not()
                .value
                .contains(OwnAction::Renew);
        assert_eq!(refused, answer == "card_expired", "{fields:?}");
    }
}

/// Koha: `C4::Circulation::CanBookBeRenewed`.
#[test]
fn an_expired_patron_s_loan_renews_itself_only_where_koha_renews_it() {
    for fields in cases("renew", 72) {
        let [_, blocked, ends_in, cron, late, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let rules = rules(late == "1");
        let facts = facts(&rules, expired(ends_in), Money(0));
        assert_eq!(
            renewal(&facts, &blocking(blocked), cron == "1"),
            answer,
            "{fields:?}"
        );
    }
}

/// Koha: `FineNoRenewalsIncludeCredits`, at the desk and in the cron.
#[test]
fn credits_lower_the_renewal_debt_where_koha_lowers_it() {
    let rules = rules(false);
    for fields in cases("debt", 72) {
        let [_, counts, limit, owed, credit, cron, answer] = fields[..] else {
            panic!("{fields:?}");
        };
        let policy = CirculationPolicy::resolve(
            &CirculationFile::default(),
            &CirculationRow {
                credits_lower_renewal_debt: Some(counts == "1"),
                debt_blocks_automatic_renewal: Some(true),
                renewal_debt_limit: Some(match limit {
                    "0" => MoneyLimit::NoLimit,
                    amount => MoneyLimit::Above(money(amount)),
                }),
                ..CirculationRow::EMPTY
            },
        );
        let owed = money(owed);
        let debt = policy.renewal().debt(Money(owed.0 - money(credit).0), owed);
        assert_eq!(
            renewal(&facts(&rules, false, debt), &policy, cron == "1"),
            answer,
            "{fields:?}"
        );
    }
}
