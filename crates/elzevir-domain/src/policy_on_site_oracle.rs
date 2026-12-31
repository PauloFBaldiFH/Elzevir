// SPDX-License-Identifier: GPL-3.0-or-later
//! What on-site loans count for and become against Koha's own code, recorded by
//! `tools/koha-parity/on_site.pl` (docs/specs/circulation/checkout.md, items 4 and 23), with
//! each value of `ConsiderOnSiteCheckoutsAsNormalCheckouts` and `SwitchOnSiteCheckouts`
//! saved in the institution row.

use elzevir_data::RuleKind;

use super::*;
use crate::catalog::{BranchId, PolicyId};
use crate::checkout::{
    Alert, CheckoutCheck, CheckoutFacts, Confirm, CurrentLoan, FamilyDebt, Impossible, ItemFacts,
    LimitQuery, LoanHolder, TooManyReason, check_checkout, too_many,
};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::patron::PatronCategoryId;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-on-site-oracle.tsv");

/// The branch, the category and the Item policy of every loan of the recording.
const BRANCH: BranchId = BranchId(1);
const CATEGORY: PatronCategoryId = PatronCategoryId(1);
const POLICY: PolicyId = PolicyId(1);

/// The rules of the recording: one loan and one on-site loan at most.
fn rules() -> [CirculationRule; 2] {
    [RuleKind::Maxissueqty, RuleKind::Maxonsiteissueqty].map(|kind| CirculationRule {
        scope: RuleScopeKey {
            branch: Some(BRANCH),
            category: Some(CATEGORY),
            policy: None,
        },
        kind,
        value: "1".to_owned(),
    })
}

/// The check of a line by its first six fields: whether on-site loans count as normal and
/// are switched, the patron's other loan, other on-site loan and this Item on site, and
/// whether the checkout is on site.
fn check(fields: &[&str]) -> CheckoutCheck {
    let flags: Vec<bool> = fields.iter().map(|field| *field == "1").collect();
    let [normal, switches, other, other_on_site, this, on_site] = flags[..] else {
        panic!("{fields:?}");
    };
    let row = CirculationRow {
        on_site_counts_in_limit: Some(normal),
        switch_on_site: Some(switches),
        allow_too_many_override: Some(false),
        row_version: 7,
        ..CirculationRow::EMPTY
    };
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    let since: jiff::Zoned = "2026-11-12T10:00:00[America/Sao_Paulo]".parse().unwrap();
    let at: jiff::Zoned = "2026-11-12T16:00:00[America/Sao_Paulo]".parse().unwrap();
    let on_loan = this.then(|| {
        let switches = policy.switch_on_site().value;
        LoanHolder::this_patron(Some(&since), (&at, on_site), switches)
    });
    let loans: Vec<CurrentLoan> = [(other, false), (other_on_site, true), (this, true)]
        .into_iter()
        .filter(|(has, _)| *has)
        .map(|(_, on_site)| CurrentLoan {
            branch: BRANCH,
            policy: POLICY,
            on_site,
        })
        .collect();
    let query = LimitQuery {
        branch: BRANCH,
        category: CATEGORY,
        policy: POLICY,
        on_site,
        switching_on_site: on_loan == Some(LoanHolder::ThisPatronOnSite),
        on_site_counts_as_normal: policy.on_site_counts_in_limit().value,
    };
    let facts = CheckoutFacts {
        suspended: None,
        overdue: 0,
        expired_on: None,
        owed: Money(0),
        family: FamilyDebt::default(),
        item: ItemFacts {
            on_loan,
            ..ItemFacts::default()
        },
        too_many: too_many(&rules(), &query, &loans),
        held_for_another: None,
        title_on_loan: false,
        younger_than: None,
        previous_loan: None,
        parts: None,
        pieces_missing: None,
        apart: None,
    };
    check_checkout(&facts, &policy.checkout())
}

/// Koha: `C4::Circulation::CanBookBeIssued`, `TooMany` and `_check_max_qty`. An Item the
/// patron keeps is refused before the limits are asked, so of those lines only that is
/// compared; Koha gives the limit beside it.
#[test]
fn on_site_loans_count_and_become_regular_as_in_koha() {
    let mut compared = 0;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [.., this, on_site, impossible, "none", limit, messages] = fields[..] else {
            panic!("{line}");
        };
        let check = check(&fields[..6]);
        compared += 1;
        let becomes_regular = messages == "ONSITE_CHECKOUT_WILL_BE_SWITCHED";
        if this == "1" && (!becomes_regular || on_site == "1") {
            assert_eq!(check.confirm, [Confirm::Renew], "{line}");
            // Koha switches an on-site loan to an on-site one; here it stays refused.
            assert_eq!(
                impossible.contains("NO_RENEWAL_FOR_ONSITE_CHECKOUTS"),
                !becomes_regular,
                "{line}"
            );
            continue;
        }
        let expected = match limit {
            "none" => None,
            "TOO_MANY_CHECKOUTS" => Some(TooManyReason::Checkouts),
            "TOO_MANY_ONSITE_CHECKOUTS" => Some(TooManyReason::OnSiteCheckouts),
            other => panic!("{other}"),
        };
        let passed = check.impossible.iter().map(|reason| match reason {
            Impossible::TooMany(limit) => limit.reason,
            other => panic!("{other:?}: {line}"),
        });
        assert_eq!(
            passed.collect::<Vec<_>>(),
            Vec::from_iter(expected),
            "{line}"
        );
        assert!(check.confirm.is_empty(), "{line}: {:?}", check.confirm);
        let told = check.alerts == [Alert::SwitchedFromOnSite];
        assert_eq!(told, becomes_regular, "{line}");
    }
    assert_eq!(compared, 64);
}
