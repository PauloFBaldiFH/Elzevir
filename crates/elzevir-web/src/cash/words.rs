// SPDX-License-Identifier: GPL-3.0-or-later
//! What is said of the registers and their sessions, and of what was refused.

use elzevir_app::cash::{ByAt, CashMovement, CashRefusal, NoCashSession};
use elzevir_data::policy_choice::ChoiceKey;
use elzevir_domain::catalog::Money;
use elzevir_web_templates::{CashFact, CashMovementRow, I18n, Notice};

use super::stored_moment;
use crate::circulation::{money, refused};
use crate::loan_refusals::{Setting, setting_source};

/// Who did something.
pub(super) fn who(t: &I18n, done: &ByAt) -> String {
    done.by.clone().unwrap_or_else(|| t.get("cash-somebody"))
}

/// "When, by whom", as a sentence of `key`.
pub(super) fn by_at(t: &I18n, key: &str, done: &ByAt) -> String {
    t.get_texts(
        key,
        &[
            ("when", &stored_moment(t, &done.at)),
            ("who", &who(t, done)),
        ],
    )
}

pub(super) fn fact(t: &I18n, key: &str, value: String) -> CashFact {
    CashFact {
        label: t.get(key),
        value,
    }
}

pub(super) fn movement(t: &I18n, movement: &CashMovement) -> CashMovementRow {
    CashMovementRow {
        when: stored_moment(t, &movement.done.at),
        way: t.get(if movement.amount.0 < 0 {
            "cash-way-out"
        } else {
            "cash-way-in"
        }),
        amount: size(t, movement.amount),
        reason: movement.reason.clone(),
        who: who(t, &movement.done),
    }
}

/// How much, whichever way it went.
fn size(t: &I18n, amount: Money) -> String {
    money(t, Money(amount.0.saturating_abs()))
}

/// A difference between the count and what was expected: missing, too much, or none.
pub(super) fn difference(t: &I18n, difference: Money) -> String {
    match difference.0 {
        0 => t.get("cash-difference-none"),
        ..0 => t.get_with("cash-difference-missing", "amount", &size(t, difference)),
        _ => t.get_with("cash-difference-over", "amount", &size(t, difference)),
    }
}

/// Why an account line has no session to go into, and what to do (items 24 and 34).
pub(crate) fn needs_register(t: &I18n, refusal: NoCashSession) -> Notice {
    let key = refusal.message_key();
    refused(match refusal {
        NoCashSession::Required(origin) => {
            let source = setting_source(t, Setting::Choice(ChoiceKey::RequireCashSession), origin);
            t.get_with(key, "source", &source)
        }
        NoCashSession::UnknownRegister | NoCashSession::NotOpen | NoCashSession::NoRegister => {
            t.get(key)
        }
    })
}

/// Why a command of the registers was refused: the fact, the value, its source, and the next
/// step.
pub(super) fn said(t: &I18n, refusal: &CashRefusal) -> Notice {
    refused(match refusal {
        CashRefusal::UnknownBranch => t.get("cash-refused-unknown-branch"),
        CashRefusal::UnknownRegister => t.get("cash-refused-unknown-register"),
        CashRefusal::UnknownSession => t.get("cash-refused-unknown-session"),
        CashRefusal::BadName => t.get("cash-refused-bad-name"),
        CashRefusal::NameTaken => t.get("cash-refused-name-taken"),
        CashRefusal::LongDescription => t.get("cash-refused-long-description"),
        CashRefusal::Stale => t.get("cash-refused-stale"),
        CashRefusal::Archived => t.get("cash-refused-archived"),
        CashRefusal::AlreadyOpen(opened) => by_at(t, "cash-refused-already-open", opened),
        CashRefusal::NotOpen => t.get("cash-refused-not-open"),
        CashRefusal::Closed => t.get("cash-refused-closed"),
        CashRefusal::NotCounted => t.get("cash-refused-not-counted"),
        CashRefusal::CountedMeanwhile => t.get("cash-refused-counted-meanwhile"),
        CashRefusal::BelowZero => t.get("cash-refused-below-zero"),
        CashRefusal::NotPositive => t.get("cash-refused-not-positive"),
        CashRefusal::Reason => t.get("cash-refused-reason"),
        CashRefusal::OpenedByOther(opened) => by_at(t, "cash-refused-opened-by-other", opened),
        CashRefusal::SecondPerson {
            difference,
            limit,
            origin,
        } => {
            let choice = Setting::Choice(ChoiceKey::DifferenceClosedAlone);
            t.get_texts(
                "cash-refused-second-person",
                &[
                    ("difference", &size(t, *difference)),
                    ("limit", &money(t, *limit)),
                    ("source", &setting_source(t, choice, *origin)),
                ],
            )
        }
    })
}
