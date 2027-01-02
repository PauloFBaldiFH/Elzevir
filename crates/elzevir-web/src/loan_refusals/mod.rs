// SPDX-License-Identifier: GPL-3.0-or-later
//! Checkout and renewal refusals with their four parts: the fact, the value in force, its
//! source, and the next step (docs/specs/circulation/checkout.md, items 24 to 29, and
//! docs/specs/circulation/renewal.md, items 8 and 9).
//!
//! The source of a rule value is the rule the decision used, and the source of a
//! library-wide value is the one the policy resolution gave the operation; both are carried
//! in the refusal, so this module names them and resolves nothing again (ADR 0021, §3).

use elzevir_app::circulation_rules::CirculationRefusal;
use elzevir_app::loans::{CheckinRefusal, CheckoutRefusal, RenewRefusal};
use elzevir_app::staff::Permission;
use elzevir_data::RuleKind;
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::{BranchId, Money};
use elzevir_domain::checkout::{
    Confirm, HeldFor, Impossible, OverdueLoans, Owed, Passed, TooMany, TooYoung,
};
use elzevir_domain::circulation_rules::RuleScopeKey;
use elzevir_domain::policy::{PolicyLevel, Source};
use elzevir_domain::previous_loan::PreviousLoan;
use elzevir_domain::renewal::{RenewalExceptions, RenewalRefusal};
use elzevir_domain::suspension::SuspensionEnd;
use elzevir_web_templates::{I18n, Notice};
use jiff::Zoned;
use jiff::civil::DateTime;

use crate::AppState;
use crate::bookings::when::begins;
use crate::circulation::{due_text, money, refusal_notices, refused};
use crate::circulation_rules::{Names, names};
use crate::patrons::shown;
use crate::session::ActiveSession;

mod recall;

/// What the explanation needs besides the refusal: the names of the scope of a rule, and
/// whether the account may change the rules, which decides the next step (item 28).
pub(crate) struct Sources<'a> {
    /// Branch, patron category and policy names.
    pub(crate) names: &'a Names,
    /// Whether the account may change the rules of loans and renewals, the circulation
    /// policy (docs/specs/operations/staff-profiles.md, item 43d).
    pub(crate) may_change_rules: bool,
    /// Whether the account may change the choices of debts and blocks, the only ones a
    /// loan refusal names (item 43d).
    pub(crate) may_change_choices: bool,
    /// Whether the account may open a desk exception, which decides the step of a debt
    /// over its limit (docs/specs/circulation/desk-exceptions.md, item 10).
    pub(crate) may_open_exception: bool,
    /// What an exception renews past, which decides the step of a refused renewal (item 46).
    pub(crate) renewals: RenewalExceptions,
}

/// What the library lets an exception renew past; nothing when its choices cannot be read,
/// so no screen offers what the server may refuse.
pub(crate) async fn renewal_exceptions(state: &AppState) -> RenewalExceptions {
    crate::policy_in_force::read(state)
        .await
        .map_or(RenewalExceptions::NONE, |policy| {
            policy.renewal().exceptions
        })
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
    let renewals = if matches!(refusal, CirculationRefusal::Renew(_)) {
        renewal_exceptions(state).await
    } else {
        RenewalExceptions::NONE
    };
    let empty = Names::default();
    let sources = Sources {
        names: names.as_ref().unwrap_or(&empty),
        may_change_rules: session.identity.can(Permission::CirculationPolicy),
        may_change_choices: session.identity.can(Permission::MoneyPolicy),
        may_open_exception: session.identity.can(Permission::DeskException),
        renewals,
    };
    loan_refusal_notices(t, refusal, &sources)
}

/// Whether a line of `refusal` names the scope of a rule.
fn names_a_rule(refusal: &CirculationRefusal) -> bool {
    match refusal {
        CirculationRefusal::Checkout(
            CheckoutRefusal::Impossible(_)
            | CheckoutRefusal::NeedsConfirmation(_)
            | CheckoutRefusal::NeedsException(_)
            | CheckoutRefusal::ExceptionNotPermitted(_),
        )
        | CirculationRefusal::Checkin(
            CheckinRefusal::ReturnElsewhere(_) | CheckinRefusal::TransferLimit(_),
        )
        | CirculationRefusal::Recall(_) => true,
        CirculationRefusal::Renew(RenewRefusal::Refused(reason)) => matches!(
            reason,
            RenewalRefusal::TooMany { rule: Some(_), .. }
                | RenewalRefusal::LeftOut { .. }
                | RenewalRefusal::WantedBack { .. }
                | RenewalRefusal::NoMoreTime { .. }
                | RenewalRefusal::TooSoon { .. }
                | RenewalRefusal::AutomaticTooLate { .. }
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
            .map(|reason| impossible(t, reason, sources).joined())
            .collect(),
        CirculationRefusal::Checkout(CheckoutRefusal::NeedsConfirmation(reasons)) => reasons
            .iter()
            .map(|reason| confirm(t, reason, sources).joined())
            .collect(),
        // The exception's own refusal first, then the situations it was asked for
        // (desk-exceptions.md, item 11).
        CirculationRefusal::Checkout(
            refusal @ (CheckoutRefusal::NeedsException(reasons)
            | CheckoutRefusal::ExceptionNotPermitted(reasons)),
        ) => std::iter::once(t.get(refusal.message_key()))
            .chain(
                reasons
                    .iter()
                    .map(|reason| confirm(t, reason, sources).joined()),
            )
            .collect(),
        CirculationRefusal::Renew(RenewRefusal::Refused(reason)) => {
            vec![renewal(t, reason, sources).joined()]
        }
        CirculationRefusal::Renew(RenewRefusal::ExceptionNotPermitted) => {
            vec![t.get("renew-error-exception-not-permitted")]
        }
        CirculationRefusal::Checkin(
            refusal @ (CheckinRefusal::ReturnElsewhere(to) | CheckinRefusal::TransferLimit(to)),
        ) => {
            let branch = sources.names.branch(t, Some(*to));
            let next = t.get_with("checkin-next-return-at", "branch", &branch);
            vec![format!("{} {next}", t.get(refusal.message_key()))]
        }
        CirculationRefusal::Recall(refusal) => vec![recall::explained(t, refusal, sources)],
        CirculationRefusal::Booking(refusal) => {
            vec![crate::bookings::refusal_text(t, refusal)]
        }
        CirculationRefusal::Checkin(refusal @ CheckinRefusal::PartsToCheck(parts)) => {
            let next = t.get("checkin-next-parts-elsewhere");
            vec![format!(
                "{} {next}",
                t.get_with(refusal.message_key(), "parts", parts)
            )]
        }
        other => return refusal_notices(t, other),
    };
    lines.into_iter().map(refused).collect()
}

/// A refusal's fact (with its value), its source and its next step; each part is a whole
/// sentence in both languages.
pub(crate) struct Explained {
    /// What happened, with the value that decided.
    pub(crate) fact: String,
    /// Where the value comes from.
    pub(crate) source: String,
    /// What resolves it.
    pub(crate) next: String,
}

impl Explained {
    /// The parts as one line.
    pub(crate) fn joined(self) -> String {
        [self.fact, self.source, self.next].join(" ")
    }
}

const fn line(fact: String, source: String, next: String) -> Explained {
    Explained { fact, source, next }
}

/// A Work whose audience starts at an age the patron does not have yet.
fn too_young(t: &I18n, young: TooYoung, next: &str, sources: &Sources<'_>) -> Explained {
    line(
        t.get_with("checkout-too-young", "age", &young.from.to_string()),
        setting_source(
            t,
            Setting::Choice(ChoiceKey::YoungerThanAudience),
            young.origin,
        ),
        next_for_choice(t, next, sources),
    )
}

/// The parts of a reason that makes a checkout impossible.
pub(crate) fn impossible(t: &I18n, reason: &Impossible, sources: &Sources<'_>) -> Explained {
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
        Impossible::Overdue(overdue) => {
            overdue_loans(t, overdue, "loan-next-return-overdue", sources)
        }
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
            debt_source(t, owed, None, sources),
            next_for_debt(t, "loan-next-pay", owed, sources),
        ),
        Impossible::TooMany(too_many) => line(
            limit_text(t, "checkout-impossible-too-many", too_many),
            limit_source(t, too_many, sources),
            next_for_rule(t, "loan-next-return-loan", sources),
        ),
        Impossible::NotForLoan(_) => item_line(t, "checkout-impossible-not-for-loan"),
        Impossible::Withdrawn => item_line(t, "checkout-impossible-withdrawn"),
        Impossible::Restricted => item_line(t, "checkout-impossible-restricted"),
        Impossible::CameForAnother => line(
            t.get("checkout-impossible-came-for-another"),
            t.get("loan-source-partner-book"),
            t.get("loan-next-partner-book"),
        ),
        Impossible::TooYoung(young) => too_young(t, *young, "loan-next-another-title", sources),
        Impossible::ReturnElsewhere { return_to, origin } => line(
            t.get("checkout-impossible-return-elsewhere"),
            setting_source(t, Setting::Choice(ChoiceKey::ReturnAt), *origin),
            t.get_with(
                "loan-next-return-at",
                "branch",
                &sources.names.branch(t, Some(*return_to)),
            ),
        ),
        Impossible::OtherBranchItem { branch, origin } => {
            let branch = sources.names.branch(t, Some(*branch));
            line(
                t.get_with("checkout-impossible-other-branch", "branch", &branch),
                setting_source(t, Setting::Choice(ChoiceKey::BranchesKeptApart), *origin),
                t.get_with("loan-next-lend-at", "branch", &branch),
            )
        }
        Impossible::Held { held, origin } => line(
            t.get(held_key(*held)),
            setting_source(
                t,
                Setting::Choice(ChoiceKey::AllowHeldItemCheckout),
                *origin,
            ),
            next_for_choice(t, "loan-next-leave-for-hold", sources),
        ),
    }
}

/// What an on-site loan went past, told once it is made (checkout.md, item 23b).
pub(crate) fn on_site_anyway(t: &I18n, reason: &Impossible) -> String {
    let names = Names::default();
    // Only the fact is said, which names no rule.
    let sources = Sources {
        names: &names,
        may_change_rules: false,
        may_change_choices: false,
        may_open_exception: false,
        renewals: RenewalExceptions::NONE,
    };
    let fact = impossible(t, reason, &sources).fact;
    t.get_with("checkout-alert-on-site-anyway", "reason", &fact)
}

/// How the Item answers another patron's hold.
const fn held_key(held: HeldFor) -> &'static str {
    match held {
        HeldFor::Waiting => "checkout-confirm-held-waiting",
        HeldFor::InTransit => "checkout-confirm-held-in-transit",
        HeldFor::Reserved => "checkout-confirm-held",
    }
}

/// What comes next for a refusal an exception goes past: who may open one is told to, and
/// the others whom to ask.
const fn by_exception(
    sources: &Sources<'_>,
    opens: &'static str,
    asks: &'static str,
) -> &'static str {
    if sources.may_open_exception {
        opens
    } else {
        asks
    }
}

/// A date chosen after the one of the loan period.
fn due_beyond(t: &I18n, (chosen, period): (&Zoned, &Zoned), sources: &Sources<'_>) -> Explained {
    let dates = [
        ("chosen", &*due_text(t, chosen)),
        ("period", &*due_text(t, period)),
    ];
    line(
        t.get_texts("checkout-confirm-due-beyond", &dates),
        t.get("loan-source-loan-period"),
        t.get(by_exception(
            sources,
            "loan-next-open-exception-or-sooner",
            "loan-next-ask-exception-or-sooner",
        )),
    )
}

/// The parts of the question of a title the patron has or had (checkout.md, item 23g).
fn had_before(t: &I18n, loan: PreviousLoan, origin: Source, sources: &Sources<'_>) -> Explained {
    let text = match loan {
        PreviousLoan::OnLoan => "checkout-confirm-title-on-loan",
        PreviousLoan::Returned => "checkout-confirm-had-before",
    };
    line(
        t.get(text),
        setting_source(t, Setting::Choice(ChoiceKey::AskPreviousLoan), origin),
        next_for_choice(t, "loan-next-confirm-another-copy", sources),
    )
}

/// A patron of another branch, in a network that keeps its branches apart.
fn other_branch_patron(
    t: &I18n,
    branch: BranchId,
    origin: Source,
    sources: &Sources<'_>,
) -> Explained {
    line(
        t.get_with(
            "checkout-confirm-other-branch",
            "branch",
            &sources.names.branch(t, Some(branch)),
        ),
        setting_source(t, Setting::Choice(ChoiceKey::BranchesKeptApart), origin),
        t.get("loan-next-confirm"),
    )
}

/// The Item is with somebody else, who gives it back first.
fn somebody_has_it(t: &I18n, fact: &str, source: &str) -> Explained {
    let next = t.get("loan-next-check-in-first");
    line(t.get(fact), t.get(source), next)
}

/// The patron would hold more loans than the limit.
fn over_the_limit(t: &I18n, too_many: &TooMany, sources: &Sources<'_>) -> Explained {
    line(
        limit_text(t, "checkout-confirm-too-many", too_many),
        limit_source(t, too_many, sources),
        next_for_rule(
            t,
            by_exception(
                sources,
                "loan-next-open-exception-or-return",
                "loan-next-ask-exception-or-return",
            ),
            sources,
        ),
    )
}

/// The parts of a reason a checkout asks to confirm.
pub(crate) fn confirm(t: &I18n, reason: &Confirm, sources: &Sources<'_>) -> Explained {
    match reason {
        Confirm::Renew => line(
            t.get("checkout-confirm-renew"),
            t.get("loan-source-loan"),
            t.get("loan-next-renew-instead"),
        ),
        Confirm::IssuedToAnother => {
            somebody_has_it(t, "checkout-confirm-issued-to-another", "loan-source-loan")
        }
        Confirm::WithPartner => {
            somebody_has_it(t, "checkout-confirm-with-partner", "loan-source-partner")
        }
        Confirm::Overdue(overdue) => {
            overdue_loans(t, overdue, "loan-next-return-overdue-or-confirm", sources)
        }
        Confirm::GuaranteesDebt(owed) => debt_to_confirm(
            t,
            "checkout-confirm-guarantees-debt",
            owed,
            Some("loan-source-category-guarantees"),
            sources,
        ),
        Confirm::FamilyDebt(owed) => debt_to_confirm(
            t,
            "checkout-confirm-family-debt",
            owed,
            Some("loan-source-category-family"),
            sources,
        ),
        Confirm::Debt(owed) => debt_to_confirm(t, "checkout-confirm-debt", owed, None, sources),
        Confirm::PatronCannotBorrow => line(
            t.get("checkout-confirm-cannot-borrow"),
            t.get("loan-source-see-limit"),
            t.get("loan-next-confirm"),
        ),
        Confirm::TooMany(too_many) => over_the_limit(t, too_many, sources),
        Confirm::NotForLoan(_) => line(
            t.get("checkout-confirm-not-for-loan"),
            t.get("loan-source-item"),
            t.get(by_exception(
                sources,
                "loan-next-open-exception-or-status",
                "loan-next-ask-exception-or-status",
            )),
        ),
        Confirm::Lost { origin, .. } => line(
            t.get("checkout-confirm-lost"),
            setting_source(t, Setting::Choice(ChoiceKey::LostItemCheckout), *origin),
            next_for_choice(t, "loan-next-confirm-found", sources),
        ),
        Confirm::TooYoung(young) => too_young(t, *young, "loan-next-confirm-too-young", sources),
        Confirm::PreviousLoan { loan, origin } => had_before(t, *loan, *origin, sources),
        Confirm::Parts { parts, origin } => line(
            t.get_with("checkout-confirm-parts", "parts", parts),
            setting_source(t, Setting::Choice(ChoiceKey::ConfirmParts), *origin),
            t.get("loan-next-confirm-parts"),
        ),
        Confirm::OtherBranchPatron { branch, origin } => {
            other_branch_patron(t, *branch, *origin, sources)
        }
        Confirm::TitleOnLoan { origin } => line(
            t.get("checkout-confirm-title-on-loan"),
            setting_source(t, Setting::Choice(ChoiceKey::AllowSeveralCopies), *origin),
            next_for_choice(t, "loan-next-confirm-another-copy", sources),
        ),
        Confirm::RentalFee { amount, origin } => line(
            t.get_with("checkout-confirm-rental-fee", "amount", &money(t, *amount)),
            setting_source(t, Setting::Choice(ChoiceKey::ConfirmRentalFee), *origin),
            next_for_choice(t, "loan-next-confirm-rental-fee", sources),
        ),
        Confirm::HighHolds { shortened, origin } => line(
            crate::circulation::shortened_text(t, "checkout-confirm-high-holds", shortened),
            setting_source(
                t,
                Setting::Choice(ChoiceKey::DecreaseLoanHighHolds),
                *origin,
            ),
            next_for_choice(t, "loan-next-confirm-shortened", sources),
        ),
        Confirm::Booked { from, until } => booked(t, (*from, *until), sources),
        Confirm::OwnBookingLater { from } => own_booking(t, *from),
        Confirm::DuePast(chosen) => line(
            t.get_with("checkout-confirm-due-past", "chosen", &due_text(t, chosen)),
            t.get("loan-source-chosen-date"),
            t.get("loan-next-confirm-past-date"),
        ),
        Confirm::RulesDuePast(due) => line(
            t.get_with("checkout-confirm-rules-due-past", "due", &due_text(t, due)),
            t.get("loan-source-hard-due-date"),
            next_for_rule(t, "loan-next-confirm-rules-due-past", sources),
        ),
        Confirm::DueBeyond { chosen, period } => due_beyond(t, (chosen, period), sources),
        Confirm::Held(held) => line(
            t.get(held_key(*held)),
            t.get("loan-source-hold"),
            t.get("loan-next-confirm-or-leave"),
        ),
    }
}

/// The parts of a loan to who booked the Item, before the first day of the booking.
fn own_booking(t: &I18n, from: DateTime) -> Explained {
    let next = "loan-next-confirm-own-booking";
    by_booking(t, from, "checkout-confirm-own-booking", next)
}

/// The parts of a reason that is a booking from `from`.
fn by_booking(t: &I18n, from: DateTime, why: &str, next: &str) -> Explained {
    line(
        t.get_with(why, "date", &begins(t, from)),
        t.get("loan-source-booking"),
        t.get(next),
    )
}

/// The parts of a loan that reaches the days somebody else booked
/// (docs/specs/circulation/bookings.md, items 11 and 12).
fn booked(
    t: &I18n,
    (from, until): (DateTime, Option<DateTime>),
    sources: &Sources<'_>,
) -> Explained {
    let from = begins(t, from);
    match until {
        Some(until) => line(
            t.get_texts(
                "checkout-confirm-booked-until",
                &[
                    ("from", &from),
                    ("until", &t.forms().due(t.language(), until)),
                ],
            ),
            t.get("loan-source-booking"),
            t.get("loan-next-confirm-shortened"),
        ),
        None => line(
            t.get_with("checkout-confirm-booked", "date", &from),
            t.get("loan-source-booking"),
            t.get(by_exception(
                sources,
                "loan-next-open-exception-booked",
                "loan-next-ask-exception-booked",
            )),
        ),
    }
}

/// The parts of a refused renewal. Where the library lets an exception pass the reason, the
/// next step says who renews it anyway (desk-exceptions.md, item 46); the overdue row says so
/// in its own words.
pub(crate) fn renewal(t: &I18n, reason: &RenewalRefusal, sources: &Sources<'_>) -> Explained {
    let mut explained = why_not_renewed(t, reason, sources);
    if !matches!(reason, RenewalRefusal::Overdue { .. }) && sources.renewals.pass(reason) {
        let who = if sources.may_open_exception {
            "loan-next-renew-by-exception"
        } else {
            "loan-next-renew-by-asking"
        };
        explained.next = format!("{} {}", explained.next, t.get(who));
    }
    explained
}

fn why_not_renewed(t: &I18n, reason: &RenewalRefusal, sources: &Sources<'_>) -> Explained {
    match reason {
        RenewalRefusal::AutomaticExpired { .. }
        | RenewalRefusal::AutomaticTooLate { .. }
        | RenewalRefusal::AutomaticDebt { .. } => automatic(t, reason, sources),
        RenewalRefusal::OnSite => line(
            t.get("renew-error-on-site"),
            t.get("loan-source-on-site"),
            t.get("loan-next-return-today"),
        ),
        RenewalRefusal::LeftOut { by } => line(
            t.get("renew-error-left-out"),
            t.get_with(
                "loan-source-left-out",
                "items",
                &crate::no_renewal::name(t, sources.names, &[], *by),
            ),
            t.get("loan-next-return-by-due"),
        ),
        RenewalRefusal::WantedBack { by } => line(
            t.get_with("renew-why-wanted-back", "date", &due_text(t, by)),
            t.get("loan-source-wanted-back"),
            t.get("loan-next-wanted-back"),
        ),
        RenewalRefusal::NoMoreTime { due } => line(
            t.get_with("renew-why-no-more-time", "date", &due_text(t, due)),
            t.get("loan-source-no-more-time"),
            next_for_rule(t, "loan-next-return-by-due", sources),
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
        RenewalRefusal::Restricted { origin } => line(
            t.get("renew-error-suspended"),
            setting_source(
                t,
                Setting::Choice(ChoiceKey::RestrictionBlocksRenewing),
                *origin,
            ),
            next_for_choice(t, "loan-next-lift", sources),
        ),
        RenewalRefusal::Overdue { origin } => line(
            t.get("renew-error-overdue"),
            setting_source(
                t,
                Setting::Choice(ChoiceKey::OverduesBlockRenewing),
                *origin,
            ),
            // The overdue row passes through a desk exception (desk-exceptions.md, item 17).
            next_for_choice(
                t,
                if sources.may_open_exception {
                    "loan-next-return-overdue-or-exception"
                } else {
                    "loan-next-return-overdue-or-ask"
                },
                sources,
            ),
        ),
        RenewalRefusal::TooMuchOwing {
            owed,
            limit,
            origin,
        } => line(
            amounts(t, "renew-why-too-much-owing", *owed, *limit),
            setting_source(t, Setting::Choice(ChoiceKey::RenewalDebtLimit), *origin),
            next_for_choice(t, "loan-next-pay", sources),
        ),
        RenewalRefusal::Recalled => line(
            t.get("renew-error-recalled"),
            t.get("loan-source-recall"),
            t.get("loan-next-recalled"),
        ),
        RenewalRefusal::Booked { from } => {
            by_booking(t, *from, "renew-why-booked", "loan-next-return-by-due")
        }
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

/// The parts of a refused renewal of a loan that renews itself (renewal.md, item 2c).
fn automatic(t: &I18n, reason: &RenewalRefusal, sources: &Sources<'_>) -> Explained {
    match reason {
        RenewalRefusal::AutomaticTooLate { rule } => line(
            t.get("renew-error-automatic-too-late"),
            rule_source(t, rule.kind, &rule.value, &rule.scope, sources),
            next_for_rule(t, "loan-next-return-and-lend", sources),
        ),
        RenewalRefusal::AutomaticDebt {
            owed,
            limit,
            origin,
        } => line(
            amounts(t, "renew-why-automatic-debt", *owed, *limit),
            setting_source(
                t,
                Setting::Choice(ChoiceKey::DebtBlocksAutomaticRenewal),
                *origin,
            ),
            next_for_choice(t, "loan-next-pay", sources),
        ),
        RenewalRefusal::AutomaticExpired { origin } => line(
            t.get("renew-error-automatic-expired"),
            setting_source(t, Setting::Choice(ChoiceKey::ExpiredPatronMayNot), *origin),
            next_for_choice(t, "loan-next-renew-enrolment", sources),
        ),
        // The others are `why_not_renewed`'s.
        other => why_not_renewed(t, other, sources),
    }
}

/// The patron's overdue loans, with the choice that makes them stop or ask.
fn overdue_loans(t: &I18n, overdue: &OverdueLoans, next: &str, sources: &Sources<'_>) -> Explained {
    line(
        t.get_with("checkout-why-overdue", "count", &overdue.count.to_string()),
        setting_source(
            t,
            Setting::Choice(ChoiceKey::OverduesBlockCheckout),
            overdue.origin,
        ),
        next_for_choice(t, next, sources),
    )
}

fn item_line(t: &I18n, fact: &str) -> Explained {
    line(
        t.get(fact),
        t.get("loan-source-item"),
        t.get("loan-next-item-status"),
    )
}

fn debt_to_confirm(
    t: &I18n,
    fact: &str,
    owed: &Owed,
    category: Option<&str>,
    sources: &Sources<'_>,
) -> Explained {
    // A debt over its limit only passes through a desk exception (desk-exceptions.md,
    // item 10): the step says who can open it, and no account is told to merely confirm.
    let own = match (owed.passed.limit(), sources.may_open_exception) {
        (None, _) => "loan-next-confirm-or-pay",
        (Some(_), true) => "loan-next-open-exception-or-pay",
        (Some(_), false) => "loan-next-ask-exception-or-pay",
    };
    line(
        owed_text(t, fact, owed),
        debt_source(t, owed, category, sources),
        next_for_debt(t, own, owed, sources),
    )
}

/// The parts of a debt the library chose only to warn about (desk-exceptions.md, item 9).
pub(crate) fn debt_warning(t: &I18n, owed: &Owed, sources: &Sources<'_>) -> Explained {
    line(
        t.get_with("situation-debt-warning", "amount", &money(t, owed.owed)),
        debt_source(t, owed, None, sources),
        next_for_debt(t, "loan-next-pay", owed, sources),
    )
}

/// Whether the limit that `owed` passed is an exception of a branch or a patron category,
/// whose name its line gives.
pub(crate) const fn names_a_level(owed: &Owed) -> bool {
    matches!(
        owed.passed,
        Passed::Library {
            origin: Source::Exception { .. },
            ..
        }
    )
}

/// The source of what a debt passed: the library's limit, the patron category's limit
/// (named by `category`, which only the guarantees' and the family debt have), or the rule
/// that any debt asks to confirm.
fn debt_source(t: &I18n, owed: &Owed, category: Option<&str>, sources: &Sources<'_>) -> String {
    match owed.passed {
        Passed::Library {
            origin: Source::Exception { level, .. },
            ..
        } => {
            let setting = Setting::Choice(ChoiceKey::CheckoutDebtLimit).name(t);
            let (key, name) = match level {
                PolicyLevel::Branch(id) => (
                    "loan-source-exception-branch",
                    sources.names.branch(t, Some(id)),
                ),
                PolicyLevel::Category(id) => (
                    "loan-source-exception-category",
                    sources.names.category(t, Some(id)),
                ),
            };
            t.get_texts(key, &[("setting", &setting), ("name", &name)])
        }
        Passed::Library { origin, .. } => {
            setting_source(t, Setting::Choice(ChoiceKey::CheckoutDebtLimit), origin)
        }
        Passed::AnyDebt(origin) => {
            setting_source(t, Setting::Choice(ChoiceKey::AllFinesNeedOverride), origin)
        }
        // Only the guarantees' and the family debt pass a category's limit, and they name it.
        Passed::Category { .. } => category.map_or_else(String::new, |key| t.get(key)),
    }
}

/// The step that resolves a debt: a library-wide value is a choice, and a patron category's
/// limit is not.
fn next_for_debt(t: &I18n, own: &str, owed: &Owed, sources: &Sources<'_>) -> String {
    match owed.passed {
        Passed::Library { .. } | Passed::AnyDebt(_) => next_for_choice(t, own, sources),
        Passed::Category { .. } => t.get(own),
    }
}

/// What is owed and, when one was passed, the limit: `{fact}` without a limit, `{fact}-over`
/// with it.
fn owed_text(t: &I18n, fact: &str, owed: &Owed) -> String {
    match owed.passed.limit() {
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

/// A library-wide value a refusal names.
#[derive(Clone, Copy)]
pub(crate) enum Setting {
    /// A choice of the choice registry, named by the question its screen asks.
    Choice(ChoiceKey),
}

impl Setting {
    /// Its name as the interface gives it, never Koha's (checkout, item 26): the desk looks
    /// for these words on the screen of the choices.
    fn name(self, t: &I18n) -> String {
        match self {
            Self::Choice(choice) => {
                let text = t.get(choice.info().question);
                // The text of a choice may go on to explain it after the question.
                let question = text.split_inclusive('?').next().unwrap_or_default();
                t.get_with("loan-setting-choice", "question", question)
            }
        }
    }
}

/// Where a library-wide value comes from, as the policy resolution gave it to the operation
/// (checkout, item 26): Koha's default, the `elzevir.toml` key, or the library's saved
/// choice at its version.
pub(crate) fn setting_source(t: &I18n, setting: Setting, origin: Source) -> String {
    let setting = setting.name(t);
    match origin {
        Source::KohaDefault => t.get_with("loan-source-koha-default", "setting", &setting),
        Source::File(key) => {
            t.get_texts("loan-source-file", &[("setting", &setting), ("key", key)])
        }
        Source::Institution { row_version } => t.get_texts(
            "loan-source-institution",
            &[("setting", &setting), ("version", &row_version.to_string())],
        ),
        // `debt_source` names the branch or the category, for the choice that has them here.
        Source::Exception { .. } => t.get_with("loan-source-exception", "setting", &setting),
    }
}

/// The step that resolves the value of a choice: the operator's own step, then who changes
/// the choice (checkout, item 28). A saved choice wins over the file and over Koha's
/// default, so the step holds whatever the value came from.
fn next_for_choice(t: &I18n, own: &str, sources: &Sources<'_>) -> String {
    let choice = if sources.may_change_choices {
        t.get("loan-next-change-choice")
    } else {
        t.get("loan-next-ask-choice")
    };
    format!("{} {choice}", t.get(own))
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
