// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's situation on the record: each line with the operation it stops or
//! conditions, its fact, and under "Why?" its source and next step, worded as the
//! operation's own refusal (docs/specs/circulation/patrons.md, items 45 and 46).

use elzevir_domain::checkout::{Alert, Confirm, Impossible};
use elzevir_domain::hold::HoldRefusal;
use elzevir_domain::situation::{CheckoutLine, SituationLine};
use elzevir_domain::suspension::RestrictionKind;
use elzevir_web_templates::{
    EnrolmentEnding, I18n, PatronWarnings, RestrictionLift, RestrictionRow, SituationAction,
    SituationRow,
};

use elzevir_app::restrictions::{HeldRestriction, RestrictionCause, StaffRestriction};
use elzevir_app::staff::Permission;

use crate::AppState;
use crate::circulation::{money, shortened_text, suspension_text};
use crate::circulation_rules::{Names, names};
use crate::loan_refusals::{
    Explained, Sources, confirm, debt_warning, impossible, names_a_level, renewal,
};
use crate::session::ActiveSession;
use crate::suspension_reason;

/// What the record lets the operator do, which decides each line's action.
pub(crate) struct Allowed {
    /// Register and edit patrons: renew the enrolment.
    pub(crate) renew_enrolment: bool,
    /// Receive a payment (docs/specs/operations/staff-profiles.md, item 41).
    pub(crate) pay: bool,
    /// Manage restrictions: lift a suspension (item 41).
    pub(crate) lift: bool,
}

/// The patron's restrictions as shown: a suspension with its end and calculation, the
/// restriction of the overdue notices or of a notice that failed, each with where it came
/// from, or one the staff placed, with its type, reason, author and day.
pub(crate) fn restriction_rows(
    t: &I18n,
    restrictions: &[HeldRestriction],
    names: &Names,
) -> Vec<RestrictionRow> {
    restrictions
        .iter()
        .map(|held| match &held.cause {
            RestrictionCause::Rule(made) => RestrictionRow {
                lift: RestrictionLift::Kind(made.kind.as_str()),
                text: match made.kind {
                    RestrictionKind::Suspension => {
                        suspension_reason::until_and_why(t, held.end, made)
                    }
                    RestrictionKind::Overdues => t.get("patron-restricted-overdues"),
                    RestrictionKind::FailedNotice => t.get("patron-restricted-failed-notice"),
                },
                detail: Some(suspension_reason::for_staff(t, made, names)),
            },
            RestrictionCause::Staff(placed) => RestrictionRow {
                lift: RestrictionLift::Placed(placed.id.0),
                text: suspension_text(
                    t,
                    held.end,
                    "patron-restricted-staff",
                    "patron-restricted-staff-lifted",
                ),
                detail: Some(placed_text(t, placed)),
            },
            RestrictionCause::Closing(closing) => RestrictionRow {
                lift: RestrictionLift::Reversal(closing.discharge.0),
                text: t.get("patron-restricted-closing"),
                detail: Some(crate::discharges::closed_text(
                    t,
                    closing.since,
                    closing.by.as_deref(),
                )),
            },
        })
        .collect()
}

/// What a restriction the staff placed says of itself: its type, why, and who placed it and
/// when, each only when the restriction has it.
fn placed_text(t: &I18n, placed: &StaffRestriction) -> String {
    let day = crate::patrons::shown(t, placed.placed_on);
    let mut said = Vec::new();
    if let Some(name) = &placed.type_name {
        said.push(t.get_with("patron-restricted-type", "type", name));
    }
    if let Some(reason) = &placed.reason {
        said.push(t.get_with("patron-restricted-reason", "reason", reason));
    }
    said.push(match &placed.placed_by {
        Some(login) => t.get_texts(
            "patron-restricted-placed-by",
            &[("login", login), ("date", &day)],
        ),
        None => t.get_with("patron-restricted-placed", "date", &day),
    });
    said.join(" ")
}

/// The hold check's refusal of the patron, worded with its source and next step.
fn hold(t: &I18n, refusal: &HoldRefusal) -> Explained {
    let settings = |setting: &str| t.get_with("situation-source-hold-settings", "setting", setting);
    match refusal {
        // Asked only of a hold the patron places, so never of the desk.
        HoldRefusal::Expired => Explained {
            fact: t.get("hold-error-expired"),
            source: settings("BlockExpiredPatronOpacActions"),
            next: t.get("loan-next-renew-enrolment"),
        },
        HoldRefusal::Restricted => Explained {
            fact: t.get("hold-error-restricted"),
            source: t.get("loan-source-restriction"),
            next: t.get("loan-next-lift"),
        },
        HoldRefusal::DebtLimit { owed, limit } => Explained {
            fact: t.get_texts(
                "situation-hold-debt",
                &[("amount", &money(t, *owed)), ("limit", &money(t, *limit))],
            ),
            source: settings("maxoutstanding"),
            next: t.get("loan-next-pay"),
        },
        HoldRefusal::HoldLimit { limit } => Explained {
            fact: t.get_with("situation-hold-limit", "limit", &limit.to_string()),
            source: settings("maxreserves"),
            next: t.get("situation-next-cancel-hold"),
        },
        // The patron's check gives no other refusal; were it to, the line still says it.
        other => Explained {
            fact: t.get("hold-error-hold-limit"),
            source: settings(other.code()),
            next: t.get("situation-next-cancel-hold"),
        },
    }
}

/// The action a line offers: lift for a suspension, renew for an expired enrolment, pay
/// for a debt, each only for who may do it.
fn action(
    line: &SituationLine,
    restrictions: &[RestrictionRow],
    allowed: &Allowed,
) -> SituationAction {
    let debt = |reason: &Impossible| {
        matches!(
            reason,
            Impossible::Debt(_) | Impossible::GuaranteesDebt(_) | Impossible::FamilyDebt(_)
        )
    };
    match line {
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Suspended(_)))
            if allowed.lift && !restrictions.is_empty() =>
        {
            SituationAction::Lift(restrictions.to_vec())
        }
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::PatronExpired(_)))
            if allowed.renew_enrolment =>
        {
            SituationAction::RenewEnrolment
        }
        SituationLine::Checkout(CheckoutLine::Impossible(reason))
            if debt(reason) && allowed.pay =>
        {
            SituationAction::Pay
        }
        SituationLine::Checkout(
            CheckoutLine::Confirm(Confirm::Debt(_)) | CheckoutLine::Alert(Alert::Debt(_)),
        ) if allowed.pay => SituationAction::Pay,
        _ => SituationAction::None,
    }
}

/// The record's rows of `lines`, in their order.
pub(crate) fn rows(
    t: &I18n,
    lines: &[SituationLine],
    restrictions: &[RestrictionRow],
    (sources, allowed): (&Sources<'_>, &Allowed),
) -> Vec<SituationRow> {
    lines
        .iter()
        .map(|line| {
            let (operation, tone, explained) = match line {
                SituationLine::Checkout(CheckoutLine::Impossible(reason)) => (
                    "patron-situation-stops-checkout",
                    "refused",
                    impossible(t, reason, sources),
                ),
                SituationLine::Checkout(CheckoutLine::Confirm(reason)) => (
                    if reason.needs_exception() {
                        "patron-situation-exception-checkout"
                    } else {
                        "patron-situation-confirm-checkout"
                    },
                    "warn",
                    confirm(t, reason, sources),
                ),
                SituationLine::Checkout(CheckoutLine::Alert(alert)) => (
                    "patron-situation-warns-checkout",
                    "warn",
                    match alert {
                        Alert::Debt(owed) => debt_warning(t, owed, sources),
                        // Only a debt reaches the situation: the other warnings are the
                        // Item's, and the situation asks with an Item that has none.
                        Alert::Lost(_) => item_alert(t, t.get("checkout-alert-lost")),
                        Alert::Parts(parts) => {
                            item_alert(t, t.get_with("checkout-alert-parts", "parts", parts))
                        }
                        Alert::PiecesMissing(pieces) => {
                            item_alert(t, t.get_with("checkout-alert-missing", "pieces", pieces))
                        }
                        Alert::ReturnedFromAnother => {
                            item_alert(t, t.get("checkout-alert-returned"))
                        }
                        Alert::ReturnedFromPartner => {
                            item_alert(t, t.get("checkout-alert-returned-from-partner"))
                        }
                        Alert::SwitchedFromOnSite => {
                            item_alert(t, t.get("checkout-alert-switched-from-on-site"))
                        }
                        Alert::LoanBeforeBooking(_) | Alert::BookingCollected => {
                            item_alert(t, crate::circulation::alert_notice(t, alert).text)
                        }
                        Alert::OnSiteAnyway(reason) => {
                            item_alert(t, crate::loan_refusals::on_site_anyway(t, reason))
                        }
                        Alert::LoanShortened(shortened) => {
                            item_alert(t, shortened_text(t, "checkout-alert-shortened", shortened))
                        }
                        Alert::LoanNotShortened(shortened) => item_alert(
                            t,
                            shortened_text(t, "checkout-alert-not-shortened", shortened),
                        ),
                    },
                ),
                SituationLine::Renewal(refusal) => (
                    "patron-situation-stops-renewal",
                    "refused",
                    renewal(t, refusal, sources),
                ),
                SituationLine::Hold(refusal) => {
                    ("patron-situation-stops-hold", "refused", hold(t, refusal))
                }
            };
            SituationRow {
                operation: t.get(operation),
                tone,
                fact: explained.fact,
                source: restricted_source(line, explained.source, restrictions),
                next: explained.next,
                action: action(line, restrictions, allowed),
            }
        })
        .collect()
}

/// The source of a stop: for one made by a restriction, also what each restriction says of
/// itself, whoever may lift it (suspension.md, items 23 and 28).
fn restricted_source(
    line: &SituationLine,
    source: String,
    restrictions: &[RestrictionRow],
) -> String {
    let by_restriction = matches!(
        line,
        SituationLine::Checkout(CheckoutLine::Impossible(Impossible::Suspended(_)))
            | SituationLine::Hold(HoldRefusal::Restricted)
    );
    if !by_restriction {
        return source;
    }
    restrictions
        .iter()
        .filter_map(|row| row.detail.as_deref())
        .fold(source, |said, detail| format!("{said} {detail}"))
}

/// A warning that belongs to the Item: its fact, with the Item as its source.
fn item_alert(t: &I18n, fact: String) -> Explained {
    Explained {
        fact,
        source: t.get("loan-source-item"),
        next: t.get("loan-next-item-status"),
    }
}

/// The rows of `lines` for the account of `session`, with the actions of `restrictions`
/// and the scope names of a limit's or a suspension's rule, read only when one is named.
pub(crate) async fn shown(
    state: &AppState,
    session: &ActiveSession,
    lines: &[SituationLine],
    restrictions: &[HeldRestriction],
) -> Vec<SituationRow> {
    let t = &state.inner.i18n;
    let names_a_rule = lines.iter().any(|line| match line {
        SituationLine::Checkout(
            CheckoutLine::Impossible(Impossible::TooMany(_))
            | CheckoutLine::Confirm(Confirm::TooMany(_)),
        ) => true,
        SituationLine::Checkout(
            CheckoutLine::Impossible(Impossible::Debt(owed))
            | CheckoutLine::Confirm(Confirm::Debt(owed)),
        ) => names_a_level(owed),
        _ => false,
    });
    let names = if names_a_rule || suspension_reason::names_a_rule(restrictions) {
        names(state).await
    } else {
        None
    };
    let empty = Names::default();
    let identity = &session.identity;
    let sources = Sources {
        names: names.as_ref().unwrap_or(&empty),
        may_change_rules: identity.can(Permission::CirculationPolicy),
        may_change_choices: identity.can(Permission::MoneyPolicy),
        may_open_exception: identity.can(Permission::DeskException),
        renewals: crate::loan_refusals::renewal_exceptions(state).await,
    };
    let allowed = Allowed {
        renew_enrolment: identity.can(Permission::EditPatrons),
        pay: identity.can(Permission::ReceivePayments),
        lift: identity.can(Permission::ManageRestrictions),
    };
    rows(
        t,
        lines,
        &restriction_rows(t, restrictions, sources.names),
        (&sources, &allowed),
    )
}

/// What the record warns of without stopping anything.
pub(crate) async fn warnings(
    state: &AppState,
    session: &ActiveSession,
    patron: &elzevir_app::patrons::Patron,
    today: jiff::civil::Date,
) -> PatronWarnings {
    PatronWarnings {
        renew: crate::enrolment_fee::renew_button(state, patron.fields.category).await,
        ending: enrolment_ending(state, session, patron, today).await,
        ages: crate::category_ages::warning(state, session, patron, today).await,
    }
}

/// The warning that the enrolment is about to end, with whether this operator renews it.
/// It stops nothing, so it is no line of the situation (docs/specs/circulation/patrons.md,
/// item 37).
async fn enrolment_ending(
    state: &AppState,
    session: &ActiveSession,
    patron: &elzevir_app::patrons::Patron,
    today: jiff::civil::Date,
) -> Option<EnrolmentEnding> {
    let ending = crate::enrolment_ending::warning(state, patron.fields.expires?, today).await?;
    Some(EnrolmentEnding {
        text: ending.text(&state.inner.i18n, "patron-enrolment-ending"),
        renew: session.identity.can(Permission::EditPatrons),
    })
}

#[cfg(test)]
mod tests;
