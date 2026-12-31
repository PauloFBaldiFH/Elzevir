// SPDX-License-Identifier: GPL-3.0-or-later
//! The situation and the operations' decisions never disagree for the same patron
//! (docs/specs/circulation/patrons.md, item 43).

use elzevir_data::RuleKind;
use jiff::Zoned;
use proptest::prelude::*;

use super::*;
use crate::account::DebtSettings;
use crate::catalog::{BranchId, PolicyId};
use crate::checkout::{
    CurrentLoan, HeldFor, LimitQuery, LimitedDebt, LoanHolder, OverduesBlockCheckout, patron_limit,
    too_many,
};
use crate::circulation_rules::{CirculationRule, RuleScopeKey};
use crate::hold::HoldsApart;
use crate::patron::PatronCategoryId;
use crate::policy::{Resolved, Source};
use crate::renewal::{OverduesBlockRenewing, RenewalFacts, can_renew};
use crate::rule_branch::HoldRules;

const CATEGORY: PatronCategoryId = PatronCategoryId(1);

fn hold_patron(suspended: bool, balance: Money) -> HoldPatron {
    HoldPatron {
        expired: false,
        branch: BranchId(1),
        rules_of: HoldRules::Patron,
        apart: HoldsApart::No,
        category: CATEGORY,
        suspended,
        balance,
    }
}

fn in_good_standing() -> SituationFacts {
    SituationFacts {
        suspended: None,
        expired_on: None,
        owed: Money(0),
        family: FamilyDebt::default(),
        limit: None,
        overdue: 0,
        balance: Money(0),
        hold: hold_patron(false, Money(0)),
        holds: 0,
    }
}

fn koha() -> SituationSettings {
    SituationSettings::of(&CirculationPolicy::koha_defaults())
}

#[test]
fn a_patron_with_nothing_to_stop_them_has_an_empty_situation() {
    assert!(situation(&in_good_standing(), &koha()).is_empty());
}

#[test]
fn several_situations_come_in_the_operations_order() {
    let day = Date::constant(2026, 12, 1);
    let facts = SituationFacts {
        suspended: Some(SuspensionEnd::WhenLifted),
        expired_on: Some(day),
        owed: Money(2_300),
        overdue: 1,
        balance: Money(2_300),
        hold: hold_patron(true, Money(2_300)),
        ..in_good_standing()
    };
    let lines = situation(&facts, &koha());
    // Koha's defaults: a limit of 5.00, overdues allow renewing, no renewal fine limit.
    assert!(matches!(
        lines.as_slice(),
        [
            SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Suspended(_))),
            SituationLine::Checkout(CheckoutLine::Impossible(Impossible::PatronExpired(_))),
            SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Debt(_))),
            SituationLine::Hold(HoldRefusal::Restricted),
        ]
    ));
    assert!(lines.iter().all(SituationLine::stops));
}

#[test]
fn a_small_debt_asks_to_confirm_and_does_not_stop() {
    let facts = SituationFacts {
        owed: Money(300),
        ..in_good_standing()
    };
    let lines = situation(&facts, &koha());
    assert!(matches!(
        lines.as_slice(),
        [SituationLine::Checkout(CheckoutLine::Confirm(
            Confirm::Debt(_)
        ))]
    ));
    assert!(!lines[0].stops());
}

fn money() -> impl Strategy<Value = Money> {
    prop_oneof![Just(Money(0)), (1_i64..4_000).prop_map(Money)]
}

fn limit() -> impl Strategy<Value = Option<Money>> {
    prop_oneof![Just(None), Just(Some(Money(0))), money().prop_map(Some)]
}

fn resolved<T>(value: T) -> Resolved<T> {
    Resolved {
        value,
        source: Source::Institution { row_version: 3 },
    }
}

fn checkout_settings() -> impl Strategy<Value = CheckoutSettings> {
    (
        limit(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        any::<bool>(),
        prop_oneof![
            Just(OverduesBlockCheckout::Allow),
            Just(OverduesBlockCheckout::Confirm),
            Just(OverduesBlockCheckout::Block),
        ],
    )
        .prop_map(
            |(
                limit,
                allow_override,
                all_need_override,
                too_many_override,
                nfl_override,
                overdues,
            )| {
                let mut settings = CirculationPolicy::koha_defaults().checkout();
                settings.debt = DebtSettings {
                    limit: resolved(limit),
                    allow_override: resolved(allow_override),
                    all_need_override: resolved(all_need_override),
                    ..settings.debt
                };
                settings.allow_too_many_override = too_many_override;
                settings.allow_not_for_loan_override = nfl_override;
                settings.overdues = resolved(overdues);
                settings
            },
        )
}

fn limited() -> impl Strategy<Value = Option<LimitedDebt>> {
    prop::option::of((money(), money()).prop_map(|(owed, limit)| LimitedDebt { owed, limit }))
}

fn item() -> impl Strategy<Value = ItemFacts> {
    (
        -1_i64..2,
        0_i64..2,
        0_i64..2,
        0_i64..2,
        prop::option::of(Just(LoanHolder::AnotherPatron)),
    )
        .prop_map(
            |(not_for_loan, withdrawn, restricted, lost, on_loan)| ItemFacts {
                not_for_loan,
                withdrawn,
                restricted,
                lost,
                on_loan,
            },
        )
}

fn held() -> impl Strategy<Value = Option<HeldFor>> {
    prop::option::of(prop_oneof![
        Just(HeldFor::Waiting),
        Just(HeldFor::InTransit),
        Just(HeldFor::Reserved),
    ])
}

/// A few loan limits, at the desk's branch or any, for a policy or any.
fn rules() -> impl Strategy<Value = Vec<CirculationRule>> {
    let value = prop_oneof![Just(""), Just("0"), Just("1"), Just("2"), Just("3")];
    let rule = (
        prop_oneof![
            Just(RuleKind::Maxissueqty),
            Just(RuleKind::PatronMaxissueqty)
        ],
        prop::option::of(Just(BranchId(1))),
        prop::option::of(1_i64..3),
        value,
    )
        .prop_map(|(kind, branch, policy, value)| CirculationRule {
            kind,
            scope: RuleScopeKey {
                branch,
                category: Some(CATEGORY),
                // The patron's limit has no policy.
                policy: policy
                    .filter(|_| kind == RuleKind::Maxissueqty)
                    .map(PolicyId),
            },
            value: value.to_owned(),
        });
    prop::collection::vec(rule, 0..4)
}

fn loans() -> impl Strategy<Value = Vec<CurrentLoan>> {
    prop::collection::vec(
        (1_i64..3, 1_i64..3).prop_map(|(branch, policy)| CurrentLoan {
            branch: BranchId(branch),
            policy: PolicyId(policy),
            on_site: false,
        }),
        0..5,
    )
}

fn is_patron_reason(reason: &Impossible) -> bool {
    matches!(
        reason,
        Impossible::Suspended(_)
            | Impossible::Overdue(_)
            | Impossible::PatronExpired(_)
            | Impossible::Debt(_)
            | Impossible::GuaranteesDebt(_)
            | Impossible::FamilyDebt(_)
    )
}

fn is_patron_confirmation(reason: &Confirm) -> bool {
    matches!(
        reason,
        Confirm::Overdue(_)
            | Confirm::Debt(_)
            | Confirm::GuaranteesDebt(_)
            | Confirm::FamilyDebt(_)
    )
}

#[derive(Debug)]
struct Patron {
    suspended: Option<SuspensionEnd>,
    overdue: usize,
    expired_on: Option<Date>,
    owed: Money,
    family: FamilyDebt,
}

fn patron() -> impl Strategy<Value = Patron> {
    (
        any::<bool>(),
        0_usize..3,
        any::<bool>(),
        money(),
        limited(),
        limited(),
    )
        .prop_map(
            |(suspended, overdue, expired, owed, guarantees, family)| Patron {
                suspended: suspended.then_some(SuspensionEnd::WhenLifted),
                overdue,
                expired_on: expired.then_some(Date::constant(2026, 12, 1)),
                owed,
                family: FamilyDebt { guarantees, family },
            },
        )
}

proptest! {
    /// The list says the patron cannot borrow exactly when a checkout of any Item is
    /// refused for a reason of the patron, with the same reasons and values.
    #[test]
    fn the_checkout_lines_are_the_checkout_decision(
        patron in patron(),
        settings in checkout_settings(),
        item in item(),
        held in held(),
        rules in rules(),
        loans in loans(),
        policy in 1_i64..3,
    ) {
        let query = LimitQuery {
            branch: BranchId(1),
            category: CATEGORY,
            policy: PolicyId(policy),
            on_site: false,
            switching_on_site: false,
            on_site_counts_as_normal: true,
        };
        let decided = check_checkout(
            &CheckoutFacts {
                suspended: patron.suspended,
                overdue: patron.overdue,
                expired_on: patron.expired_on,
                owed: patron.owed,
                family: patron.family,
                item,
                too_many: too_many(&rules, &query, &loans),
                held_for_another: held,
                title_on_loan: false,
                younger_than: None,
                previous_loan: None,
                parts: None,
                pieces_missing: None,
                apart: None,
            },
            &settings,
        );
        let facts = SituationFacts {
            suspended: patron.suspended,
            overdue: patron.overdue,
            expired_on: patron.expired_on,
            owed: patron.owed,
            family: patron.family,
            limit: patron_limit(&rules, &query, &loans),
            ..in_good_standing()
        };
        let all = SituationSettings { checkout: settings, ..koha() };
        let lines = situation(&facts, &all);
        let listed_impossible: Vec<&Impossible> = lines.iter().filter_map(|line| match line {
            SituationLine::Checkout(CheckoutLine::Impossible(reason)) => Some(reason),
            _ => None,
        }).collect();
        let listed_confirm: Vec<&Confirm> = lines.iter().filter_map(|line| match line {
            SituationLine::Checkout(CheckoutLine::Confirm(reason)) => Some(reason),
            _ => None,
        }).collect();
        let listed_alerts: Vec<&Alert> = lines.iter().filter_map(|line| match line {
            SituationLine::Checkout(CheckoutLine::Alert(alert)) => Some(alert),
            _ => None,
        }).collect();
        // The patron's own reasons, value for value.
        prop_assert_eq!(
            decided.impossible.iter().filter(|reason| is_patron_reason(reason)).collect::<Vec<_>>(),
            listed_impossible.iter().copied().filter(|reason| is_patron_reason(reason)).collect::<Vec<_>>()
        );
        prop_assert_eq!(
            decided.confirm.iter().filter(|reason| is_patron_confirmation(reason)).collect::<Vec<_>>(),
            listed_confirm.iter().copied().filter(|reason| is_patron_confirmation(reason)).collect::<Vec<_>>()
        );
        prop_assert_eq!(
            decided.alerts.iter().filter(|alert| matches!(alert, Alert::Debt(_))).collect::<Vec<_>>(),
            listed_alerts.iter().copied().filter(|alert| matches!(alert, Alert::Debt(_))).collect::<Vec<_>>()
        );
        // A limit the list states is passed by every checkout at the branch, in the same way.
        if listed_impossible.iter().any(|reason| matches!(reason, Impossible::TooMany(_))) {
            prop_assert!(decided.impossible.iter().any(|reason| matches!(reason, Impossible::TooMany(_))));
        }
        if listed_confirm.iter().any(|reason| matches!(reason, Confirm::TooMany(_))) {
            prop_assert!(decided.confirm.iter().any(|reason| matches!(reason, Confirm::TooMany(_))));
        }
        // The list stops the checkout exactly when the patron's reasons refuse it.
        let stops = lines.iter().any(|line| matches!(line, SituationLine::Checkout(_)) && line.stops());
        if stops {
            prop_assert!(!decided.is_possible());
        }
        if decided.impossible.iter().any(is_patron_reason) {
            prop_assert!(stops);
        }
        // Nothing of the Item reaches the list.
        prop_assert!(listed_impossible.iter().all(|reason| is_patron_reason(reason) || matches!(reason, Impossible::TooMany(_))));
    }

    /// A renewal line stops every renewal of the patron; a refusal of a loan that is not
    /// itself overdue is always listed, with the same values.
    #[test]
    fn the_renewal_line_is_the_renewal_decision(
        overdue in prop::collection::vec(any::<bool>(), 1..5),
        restricted in any::<bool>(),
        restriction_blocks in any::<bool>(),
        balance in money(),
        fine_limit in limit(),
        mode in prop_oneof![
            Just(OverduesBlockRenewing::Allow),
            Just(OverduesBlockRenewing::Block),
            Just(OverduesBlockRenewing::BlockItem),
        ],
    ) {
        let mut renewal = CirculationPolicy::koha_defaults().renewal();
        renewal.overdues = resolved(mode);
        renewal.fine_limit = resolved(fine_limit);
        renewal.restriction = resolved(restriction_blocks);
        let settings = SituationSettings { renewal, ..koha() };
        let facts = SituationFacts {
            suspended: restricted.then_some(SuspensionEnd::WhenLifted),
            overdue: overdue.iter().filter(|late| **late).count(),
            balance,
            hold: hold_patron(false, balance),
            ..in_good_standing()
        };
        let listed = situation(&facts, &settings).into_iter().find_map(|line| match line {
            SituationLine::Renewal(refusal) => Some(refusal),
            _ => None,
        });
        let now: Zoned = "2026-12-21T12:00:00-03:00[America/Sao_Paulo]".parse().unwrap();
        let rules = [CirculationRule {
            kind: RuleKind::Renewalsallowed,
            scope: RuleScopeKey { branch: None, category: None, policy: None },
            value: "9".to_owned(),
        }];
        for (index, late) in overdue.iter().enumerate() {
            let due = if *late { now.yesterday().unwrap() } else { now.tomorrow().unwrap() };
            let other_overdue = overdue.iter().enumerate().any(|(other, late)| other != index && *late);
            let decided = can_renew(
                &RenewalFacts {
                    automatic: None,
expired: false,
                    rules: &rules,
                    at: RuleScopeKey { branch: Some(BranchId(1)), category: Some(CATEGORY), policy: Some(PolicyId(1)) },
                    due,
                    renewals: 0,
                    on_site: false,
                    restricted,
                    other_overdue,
                    balance,
                    on_hold: false,
                    left_out: None,
                    wanted_back: None,
                    now: now.clone(),
                },
                &renewal,
                false,
            );
            if listed.is_some() {
                prop_assert!(decided.is_err());
            }
            if !*late && let Err(refusal) = decided {
                prop_assert_eq!(Some(refusal), listed.clone());
            }
        }
    }

    /// The hold line is the hold check's answer for the patron.
    #[test]
    fn the_hold_line_is_the_hold_decision(
        suspended in any::<bool>(),
        balance in money(),
        holds in 0_usize..60,
        max_outstanding in limit(),
        max_reserves in prop::option::of(0_u32..60),
    ) {
        let mut hold = CirculationPolicy::koha_defaults().hold(HoldPlacer::Staff);
        hold.max_outstanding = max_outstanding;
        hold.max_reserves = max_reserves;
        let settings = SituationSettings { hold, ..koha() };
        let patron = hold_patron(suspended, balance);
        let facts = SituationFacts { hold: patron, holds, ..in_good_standing() };
        let listed = situation(&facts, &settings).into_iter().find_map(|line| match line {
            SituationLine::Hold(refusal) => Some(refusal),
            _ => None,
        });
        prop_assert_eq!(listed, check_patron(&patron, holds, &hold).err());
    }
}
