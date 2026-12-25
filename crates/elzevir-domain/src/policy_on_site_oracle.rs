// SPDX-License-Identifier: GPL-3.0-or-later
//! What on-site loans count for and become against Koha's own code, recorded by
//! `tools/koha-parity/on_site.pl` (docs/specs/circulation/checkout.md, items 4 and 23), with
//! each value of `ConsiderOnSiteCheckoutsAsNormalCheckouts` and `SwitchOnSiteCheckouts`
//! saved in the institution row.

use elzevir_data::RuleKind;

use super::*;
use crate::catalog::{BranchId, PolicyId};
use crate::checkout::{
    Alert, CheckoutFacts, Confirm, CurrentLoan, FamilyDebt, Impossible, ItemFacts, LimitQuery,
    LoanHolder, TooManyReason, check_checkout, too_many,
};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::patron::PatronCategoryId;

/// The recording.
const ORACLE: &str = include_str!("../tests/data/koha-on-site-oracle.tsv");

/// The branch, the category and the Item policy of every loan of the recording.
const BRANCH: BranchId = BranchId(1);
const CATEGORY: PatronCategoryId = PatronCategoryId(1);
const POLICY: PolicyId = PolicyId(1);

/// Koha: `C4::Circulation::CanBookBeIssued`, `TooMany` and `_check_max_qty`. An Item the
/// patron keeps is refused before the limits are asked, so of those lines only that is
/// compared; Koha gives the limit beside it.
#[test]
fn on_site_loans_count_and_become_regular_as_in_koha() {
    let rule = |kind| CirculationRule {
        scope: RuleScopeKey {
            branch: Some(BRANCH),
            category: Some(CATEGORY),
            policy: None,
        },
        kind,
        value: "1".to_owned(),
    };
    let rules = [
        rule(RuleKind::Maxissueqty),
        rule(RuleKind::Maxonsiteissueqty),
    ];
    let mut compared = 0;
    for line in ORACLE.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [
            normal,
            switches,
            other,
            other_on_site,
            this,
            asked,
            impossible,
            confirm,
            limit,
            messages,
        ] = fields[..]
        else {
            panic!("{fields:?}");
        };
        assert_eq!(confirm, "none", "{line}");
        let row = CirculationRow {
            on_site_counts_in_limit: Some(normal == "1"),
            switch_on_site: Some(switches == "1"),
            allow_too_many_override: Some(false),
            row_version: 7,
            ..CirculationRow::EMPTY
        };
        let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
        let on_site = asked == "1";
        let on_loan = (this == "1")
            .then(|| LoanHolder::this_patron(true, on_site, policy.switch_on_site().value, false));
        let loans: Vec<CurrentLoan> = [(other, false), (other_on_site, true), (this, true)]
            .into_iter()
            .filter(|(has, _)| *has == "1")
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
        let check = check_checkout(
            &CheckoutFacts {
                suspended: None,
                overdue: 0,
                expired_on: None,
                owed: Money(0),
                family: FamilyDebt::default(),
                item: ItemFacts {
                    on_loan,
                    ..ItemFacts::default()
                },
                too_many: too_many(&rules, &query, &loans),
                held_for_another: None,
                title_on_loan: false,
            },
            &policy.checkout(),
        );
        compared += 1;
        let switched = messages == "ONSITE_CHECKOUT_WILL_BE_SWITCHED";
        if this == "1" && (!switched || on_site) {
            assert_eq!(check.confirm, [Confirm::Renew], "{line}");
            // Koha switches an on-site loan to an on-site one; here it stays refused.
            assert_eq!(
                impossible.contains("NO_RENEWAL_FOR_ONSITE_CHECKOUTS"),
                !switched,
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
        assert_eq!(
            check.alerts == [Alert::SwitchedFromOnSite],
            switched,
            "{line}"
        );
    }
    assert_eq!(compared, 64);
}
