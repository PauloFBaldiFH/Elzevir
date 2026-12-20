// SPDX-License-Identifier: GPL-3.0-or-later
//! Checkout and renewal refusals with their four parts: the fact, the value in force, its
//! source, and the next step (docs/specs/circulation/checkout.md, items 24 to 29, and
//! docs/specs/circulation/renewal.md, items 8 and 9).
//!
//! The source of a rule value is the rule the decision used, carried in the refusal: this
//! module names it and resolves nothing again (ADR 0021, §3).

use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::loans::{CheckoutRefusal, RenewRefusal};
use elzevir_app::staff::Permission;
use elzevir_data::RuleKind;
use elzevir_domain::catalog::Money;
use elzevir_domain::checkout::{Confirm, HeldFor, Impossible, Owed, TooMany};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::renewal::RenewalRefusal;
use elzevir_domain::suspension::SuspensionEnd;
use elzevir_web_templates::{I18n, Notice};

use crate::AppState;
use crate::circulation::{due_text, money, refusal_notices, refused};
use crate::circulation_rules::{Names, names};
use crate::patrons::shown;
use crate::session::ActiveSession;

/// What the explanation needs besides the refusal: the names of the scope of a rule, and
/// whether the account may change the rules, which decides the next step (item 28).
pub(crate) struct Sources<'a> {
    /// Branch, patron category and policy names.
    pub(crate) names: &'a Names,
    /// Whether the account has the Administration permission.
    pub(crate) may_change_rules: bool,
}

/// The lines of `refusal` for the account of `session`: the scope names are read only when
/// the refusal names a rule.
pub(crate) async fn explained(
    state: &AppState,
    session: &ActiveSession,
    refusal: &CirculationRefusal,
) -> Vec<Notice> {
    let t = &state.inner.i18n;
    let names = if names_a_rule(refusal) {
        names(state).await
    } else {
        None
    };
    let empty = Names::default();
    let sources = Sources {
        names: names.as_ref().unwrap_or(&empty),
        may_change_rules: session.identity.can(Permission::Administration),
    };
    loan_refusal_notices(t, refusal, &sources)
}

/// Whether a line of `refusal` names the scope of a rule.
fn names_a_rule(refusal: &CirculationRefusal) -> bool {
    match refusal {
        CirculationRefusal::Checkout(
            CheckoutRefusal::Impossible(_) | CheckoutRefusal::NeedsConfirmation(_),
        ) => true,
        CirculationRefusal::Renew(RenewRefusal::Refused(reason)) => matches!(
            reason,
            RenewalRefusal::TooMany { rule: Some(_), .. } | RenewalRefusal::TooSoon { .. }
        ),
        _ => false,
    }
}

/// The lines of a refused checkout or renewal, one per reason in the order of the decision;
/// any other refusal as [`refusal_notices`] gives it.
pub(crate) fn loan_refusal_notices(
    t: &I18n,
    refusal: &CirculationRefusal,
    sources: &Sources<'_>,
) -> Vec<Notice> {
    let lines: Vec<String> = match refusal {
        CirculationRefusal::Checkout(CheckoutRefusal::Impossible(reasons)) => reasons
            .iter()
            .map(|reason| impossible(t, reason, sources))
            .collect(),
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(reasons)) => reasons
            .iter()
            .map(|reason| confirm(t, reason, sources))
            .collect(),
        CirculationRefusal::Renew(RenewRefusal::Refused(reason)) => {
            vec![renewal(t, reason, sources)]
        }
        other => return refusal_notices(t, other),
    };
    lines.into_iter().map(refused).collect()
}

/// The four parts as one line; each part is a whole sentence in both languages.
fn line(fact: String, source: String, next: String) -> String {
    format!("{fact} {source} {next}")
}

fn impossible(t: &I18n, reason: &Impossible, sources: &Sources<'_>) -> String {
    match reason {
        Impossible::Suspended(SuspensionEnd::Day(day)) => {
            let day = shown(t, *day);
            line(
                t.get_with("checkout-impossible-suspended", "date", &day),
                t.get("loan-source-restriction"),
                t.get_with("loan-next-lift-or-wait", "date", &day),
            )
        }
        Impossible::Suspended(SuspensionEnd::WhenLifted) => line(
            t.get("checkout-impossible-suspended-lifted"),
            t.get("loan-source-restriction"),
            t.get("loan-next-lift"),
        ),
        Impossible::PatronExpired(day) => line(
            t.get_with("checkout-impossible-expired", "date", &shown(t, *day)),
            t.get("loan-source-patron-record"),
            t.get("loan-next-renew-enrolment"),
        ),
        Impossible::GuaranteesDebt(owed) => line(
            owed_text(t, "checkout-impossible-guarantees-debt", owed),
            t.get("loan-source-category-guarantees"),
            t.get("loan-next-pay"),
        ),
        Impossible::FamilyDebt(owed) => line(
            owed_text(t, "checkout-impossible-family-debt", owed),
            t.get("loan-source-category-family"),
            t.get("loan-next-pay"),
        ),
        Impossible::Debt(owed) => line(
            owed_text(t, "checkout-impossible-debt", owed),
            koha_default(t, "noissuescharge"),
            t.get("loan-next-pay"),
        ),
        Impossible::TooMany(too_many) => line(
            limit_text(t, "checkout-impossible-too-many", too_many),
            limit_source(t, too_many, sources),
            next_for_rule(t, "loan-next-return-loan", sources),
        ),
        Impossible::NotForLoan(_) => item_line(t, "checkout-impossible-not-for-loan"),
        Impossible::Withdrawn => item_line(t, "checkout-impossible-withdrawn"),
        Impossible::Restricted => item_line(t, "checkout-impossible-restricted"),
    }
}

fn confirm(t: &I18n, reason: &Confirm, sources: &Sources<'_>) -> String {
    match reason {
        Confirm::Renew => line(
            t.get("checkout-confirm-renew"),
            t.get("loan-source-loan"),
            t.get("loan-next-renew-instead"),
        ),
        Confirm::IssuedToAnother => line(
            t.get("checkout-confirm-issued-to-another"),
            t.get("loan-source-loan"),
            t.get("loan-next-confirm-or-check-in"),
        ),
        Confirm::GuaranteesDebt(owed) => debt_to_confirm(
            t,
            "checkout-confirm-guarantees-debt",
            owed,
            "loan-source-category-guarantees",
        ),
        Confirm::FamilyDebt(owed) => debt_to_confirm(
            t,
            "checkout-confirm-family-debt",
            owed,
            "loan-source-category-family",
        ),
        Confirm::Debt(owed) => {
            let source = if owed.limit.is_some() {
                koha_default(t, "noissuescharge")
            } else {
                koha_default(t, "AllFinesNeedOverride")
            };
            line(
                owed_text(t, "checkout-confirm-debt", owed),
                source,
                t.get("loan-next-confirm-or-pay"),
            )
        }
        Confirm::PatronCannotBorrow => line(
            t.get("checkout-confirm-cannot-borrow"),
            t.get("loan-source-see-limit"),
            t.get("loan-next-confirm"),
        ),
        Confirm::TooMany(too_many) => line(
            limit_text(t, "checkout-confirm-too-many", too_many),
            limit_source(t, too_many, sources),
            next_for_rule(t, "loan-next-confirm-limit", sources),
        ),
        Confirm::NotForLoan(_) => line(
            t.get("checkout-confirm-not-for-loan"),
            t.get("loan-source-item"),
            t.get("loan-next-confirm-or-status"),
        ),
        Confirm::Lost(_) => line(
            t.get("checkout-confirm-lost"),
            koha_default(t, "IssueLostItem"),
            t.get("loan-next-confirm-found"),
        ),
        Confirm::Held(held) => line(
            t.get(match held {
                HeldFor::Waiting => "checkout-confirm-held-waiting",
                HeldFor::InTransit => "checkout-confirm-held-in-transit",
                HeldFor::Reserved => "checkout-confirm-held",
            }),
            t.get("loan-source-hold"),
            t.get("loan-next-confirm-or-leave"),
        ),
    }
}

fn renewal(t: &I18n, reason: &RenewalRefusal, sources: &Sources<'_>) -> String {
    match reason {
        RenewalRefusal::OnSite => line(
            t.get("renew-error-on-site"),
            t.get("loan-source-on-site"),
            t.get("loan-next-return-today"),
        ),
        RenewalRefusal::TooMany { renewals, rule } => line(
            t.get_texts(
                "renew-why-too-many",
                &[
                    ("count", &renewals.to_string()),
                    ("max", rule.as_ref().map_or("0", |rule| rule.value.as_str())),
                ],
            ),
            match rule {
                Some(rule) => rule_source(t, rule.kind, &rule.value, &rule.scope, sources),
                None => no_rule(t, RuleKind::Renewalsallowed),
            },
            next_for_rule(t, "loan-next-return-and-lend", sources),
        ),
        RenewalRefusal::Overdue => line(
            t.get("renew-error-overdue"),
            t.get("loan-source-overdues"),
            t.get("loan-next-return-overdue"),
        ),
        RenewalRefusal::TooMuchOwing { owed, limit } => line(
            amounts(t, "renew-why-too-much-owing", *owed, *limit),
            koha_default(t, "FineNoRenewals"),
            t.get("loan-next-pay"),
        ),
        RenewalRefusal::OnHold => line(
            t.get("renew-error-on-hold"),
            t.get("loan-source-hold"),
            t.get("loan-next-return-for-hold"),
        ),
        RenewalRefusal::TooSoon { soonest, rule } => {
            let date = due_text(t, soonest);
            line(
                t.get_with("renew-why-too-soon", "date", &date),
                rule_source(t, rule.kind, &rule.value, &rule.scope, sources),
                t.get_with("loan-next-renew-from", "date", &date),
            )
        }
    }
}

fn item_line(t: &I18n, fact: &str) -> String {
    line(
        t.get(fact),
        t.get("loan-source-item"),
        t.get("loan-next-item-status"),
    )
}

fn debt_to_confirm(t: &I18n, fact: &str, owed: &Owed, category: &str) -> String {
    let source = if owed.limit.is_some() {
        t.get(category)
    } else {
        koha_default(t, "AllFinesNeedOverride")
    };
    line(
        owed_text(t, fact, owed),
        source,
        t.get("loan-next-confirm-or-pay"),
    )
}

/// What is owed and, when one was passed, the limit: `{fact}` without a limit, `{fact}-over`
/// with it.
fn owed_text(t: &I18n, fact: &str, owed: &Owed) -> String {
    match owed.limit {
        Some(limit) => amounts(t, &format!("{fact}-over"), owed.owed, limit),
        None => t.get_with(fact, "amount", &money(t, owed.owed)),
    }
}

fn amounts(t: &I18n, key: &str, owed: Money, limit: Money) -> String {
    t.get_texts(
        key,
        &[("amount", &money(t, owed)), ("limit", &money(t, limit))],
    )
}

fn limit_text(t: &I18n, key: &str, too_many: &TooMany) -> String {
    t.get_texts(
        key,
        &[
            ("count", &too_many.count.to_string()),
            ("max", &too_many.max_allowed),
        ],
    )
}

fn limit_source(t: &I18n, too_many: &TooMany, sources: &Sources<'_>) -> String {
    match &too_many.rule {
        Some(scope) => rule_source(t, too_many.kind, &too_many.max_allowed, scope, sources),
        None => no_rule(t, too_many.kind),
    }
}

/// The rule that decided, by its label, its value and the scope it was set for.
fn rule_source(
    t: &I18n,
    kind: RuleKind,
    value: &str,
    scope: &RuleScopeKey,
    sources: &Sources<'_>,
) -> String {
    let [branch, category, policy] = sources.names.scope(t, scope);
    t.get_texts(
        "loan-source-rule",
        &[
            ("rule", &rule_label(t, kind)),
            ("value", value),
            ("branch", &branch),
            ("category", &category),
            ("policy", &policy),
        ],
    )
}

fn no_rule(t: &I18n, kind: RuleKind) -> String {
    t.get_with("loan-source-no-rule", "rule", &rule_label(t, kind))
}

fn rule_label(t: &I18n, kind: RuleKind) -> String {
    t.get(&format!("rule-kind-{}", kind.koha_name()))
}

fn koha_default(t: &I18n, setting: &str) -> String {
    t.get_with("loan-source-koha-default", "setting", setting)
}

/// The step that resolves a rule value: the operator's own step, then who changes the
/// rule (item 28).
fn next_for_rule(t: &I18n, own: &str, sources: &Sources<'_>) -> String {
    let rule = if sources.may_change_rules {
        t.get("loan-next-change-rule")
    } else {
        t.get("loan-next-ask-rule")
    };
    format!("{} {rule}", t.get(own))
}

#[cfg(test)]
mod tests;
