// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron renewing their own enrolment: what the category offers and what stops it
//! (docs/specs/circulation/self-renewal.md).

use jiff::civil::Date;
use jiff::{Span, ToSpan};
use serde::{Deserialize, Serialize};

use crate::catalog::Money;
use crate::checkout::LimitedDebt;

/// Most questions of a category (item 6).
pub const MAX_QUESTIONS: usize = 10;

/// Most characters of a question or of the text shown instead of the renewal.
pub const MAX_TEXT: usize = 500;

/// Most days before or after the last day (Koha: `smallint(6)`).
pub const MAX_DAYS: u32 = 32_767;

/// How the patrons of a category renew their own enrolment.
///
/// Koha: `categories.self_renewal_enabled`, `self_renewal_availability_start`,
/// `self_renewal_if_expired`, `self_renewal_fines_block`,
/// `self_renewal_information_message` and `self_renewal_failure_message`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelfRenewal {
    /// Whether they may.
    pub offered: bool,
    /// How many days before the last day it opens; none takes the days the library starts
    /// to warn (`notify_borrower_departure`).
    pub days_before: Option<u32>,
    /// How many days after the last day it still goes.
    pub days_after: u32,
    /// Below this debt the patron may renew even over the limit of a checkout.
    pub debt: Option<Money>,
    /// The questions the patron answers with yes before it.
    pub questions: Vec<String>,
    /// What the page says to who answered no; empty takes Elzevir's text.
    pub refusal: String,
}

/// Why a [`SelfRenewal`] cannot be kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum BadSelfRenewal {
    /// More than [`MAX_DAYS`].
    #[error("more than {MAX_DAYS} days")]
    Days,
    /// A debt below zero.
    #[error("a debt below zero")]
    Debt,
    /// More than [`MAX_QUESTIONS`] questions, or a text over [`MAX_TEXT`] characters.
    #[error("a text too long, or too many questions")]
    Text,
}

impl SelfRenewal {
    /// The rule as it is kept: texts trimmed, no empty question, and a debt of zero as none,
    /// because it raises nothing (Koha reads its zero as false).
    ///
    /// # Errors
    /// [`BadSelfRenewal`] for a value over its limit.
    pub fn checked(self) -> Result<Self, BadSelfRenewal> {
        if self.days_after > MAX_DAYS || self.days_before.is_some_and(|days| days > MAX_DAYS) {
            return Err(BadSelfRenewal::Days);
        }
        if self.debt.is_some_and(|debt| debt.0 < 0) {
            return Err(BadSelfRenewal::Debt);
        }
        let questions: Vec<String> = self
            .questions
            .iter()
            .map(|question| question.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|question| !question.is_empty())
            .collect();
        let refusal = self.refusal.trim().to_owned();
        let long = |text: &String| text.chars().count() > MAX_TEXT;
        if questions.len() > MAX_QUESTIONS || questions.iter().any(long) || long(&refusal) {
            return Err(BadSelfRenewal::Text);
        }
        Ok(Self {
            debt: self.debt.filter(|debt| debt.0 > 0),
            questions,
            refusal,
            ..self
        })
    }

    /// The first and the last day an enrolment ending on `expiry` may be renewed by the
    /// patron, `warned` being the days the library starts to warn. A day the calendar does
    /// not hold is its first or its last one.
    #[must_use]
    pub fn window(&self, expiry: Date, warned: u32) -> (Date, Date) {
        let days = |days: u32| -> Span { i64::from(days.min(MAX_DAYS)).days() };
        (
            expiry.saturating_sub(days(self.days_before.unwrap_or(warned))),
            expiry.saturating_add(days(self.days_after)),
        )
    }
}

/// What the check reads of the patron.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfRenewalFacts {
    /// The last day of the enrolment.
    pub expiry: Date,
    /// Today, in the library's time zone.
    pub today: Date,
    /// How many days before the last day the library starts to warn.
    pub warned: u32,
    /// Whether a restriction holds today.
    pub restricted: bool,
    /// The debts that count for a checkout, each with its limit: the patron's, their
    /// guarantees' and their family's.
    pub debts: Vec<LimitedDebt>,
    /// The last day once renewed today, by the period of the category; none when the
    /// calendar has no such day.
    pub renewed: Option<Date>,
}

/// Why a patron cannot renew their own enrolment now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SelfRenewalBlock {
    /// The category does not offer it.
    NotOffered,
    /// A restriction holds.
    Restricted,
    /// It opens on this day.
    TooEarly(Date),
    /// It closed after this day.
    TooLate(Date),
    /// A debt over the limit.
    Debt {
        /// What is owed.
        owed: Money,
        /// The limit it passed.
        limit: Money,
    },
    /// The period of the category gives no later day.
    NoLaterDay,
}

/// Whether the patron may renew their own enrolment, and otherwise the first reason, in
/// Koha's order.
///
/// The days count whole and both ends are in: Koha leaves out the day it opens and the
/// last one (docs/specs/circulation/self-renewal.md, section 4).
///
/// Koha: `Koha::Patron::is_eligible_for_self_renewal`.
///
/// # Errors
/// [`SelfRenewalBlock`], the first reason.
pub fn check_self_renewal(
    rule: &SelfRenewal,
    facts: &SelfRenewalFacts,
) -> Result<(), SelfRenewalBlock> {
    if !rule.offered {
        return Err(SelfRenewalBlock::NotOffered);
    }
    if facts.restricted {
        return Err(SelfRenewalBlock::Restricted);
    }
    let (first, last) = rule.window(facts.expiry, facts.warned);
    if facts.today < first {
        return Err(SelfRenewalBlock::TooEarly(first));
    }
    if facts.today > last {
        return Err(SelfRenewalBlock::TooLate(last));
    }
    for debt in &facts.debts {
        let raised = rule.debt.is_some_and(|raised| raised > debt.owed);
        if debt.owed > debt.limit && !raised {
            return Err(SelfRenewalBlock::Debt {
                owed: debt.owed,
                limit: rule
                    .debt
                    .map_or(debt.limit, |raised| raised.max(debt.limit)),
            });
        }
    }
    if facts.renewed.is_none_or(|renewed| renewed <= facts.expiry) {
        return Err(SelfRenewalBlock::NoLaterDay);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    const TODAY: Date = date(2026, 12, 23);

    fn rule() -> SelfRenewal {
        SelfRenewal {
            offered: true,
            days_before: Some(10),
            days_after: 10,
            debt: Some(Money(1000)),
            ..SelfRenewal::default()
        }
    }

    fn facts(expiry: Date) -> SelfRenewalFacts {
        SelfRenewalFacts {
            expiry,
            today: TODAY,
            warned: 30,
            restricted: false,
            debts: Vec::new(),
            renewed: Some(TODAY + 365.days()),
        }
    }

    /// The subtest `is_eligible_for_self_renewal` of `t/db_dependent/Koha/Patron.t`.
    #[test]
    fn the_cases_of_kohas_own_test() {
        let check = |rule: &SelfRenewal, facts: &SelfRenewalFacts| check_self_renewal(rule, facts);
        let off = SelfRenewal {
            offered: false,
            ..rule()
        };
        assert_eq!(
            check(&off, &facts(TODAY)),
            Err(SelfRenewalBlock::NotOffered)
        );
        assert_eq!(check(&rule(), &facts(TODAY)), Ok(()));
        let restricted = SelfRenewalFacts {
            restricted: true,
            ..facts(TODAY)
        };
        assert_eq!(
            check(&rule(), &restricted),
            Err(SelfRenewalBlock::Restricted)
        );
        let far = facts(TODAY + 11.days());
        assert_eq!(
            check(&rule(), &far),
            Err(SelfRenewalBlock::TooEarly(TODAY + 1.days()))
        );
        let earlier = SelfRenewal {
            days_before: Some(12),
            ..rule()
        };
        assert_eq!(check(&earlier, &far), Ok(()));
        let ended = facts(TODAY - 11.days());
        assert_eq!(
            check(&rule(), &ended),
            Err(SelfRenewalBlock::TooLate(TODAY - 1.days()))
        );
        let later = SelfRenewal {
            days_after: 12,
            ..rule()
        };
        assert_eq!(check(&later, &ended), Ok(()));
        let owes = SelfRenewalFacts {
            debts: vec![LimitedDebt {
                owed: Money(1100),
                limit: Money(1000),
            }],
            ..ended
        };
        assert_eq!(
            check(&later, &owes),
            Err(SelfRenewalBlock::Debt {
                owed: Money(1100),
                limit: Money(1000)
            })
        );
    }

    #[test]
    fn the_window_has_both_its_ends_and_follows_the_warning_when_empty() {
        let plain = SelfRenewal {
            offered: true,
            ..SelfRenewal::default()
        };
        for (left, may) in [(31, false), (30, true), (1, true), (0, true), (-1, false)] {
            assert_eq!(
                check_self_renewal(&plain, &facts(TODAY + left.days())).is_ok(),
                may,
                "{left}"
            );
        }
        let edges = plain.window(Date::MAX, u32::MAX);
        assert_eq!(edges.1, Date::MAX);
    }

    #[test]
    fn the_categorys_debt_only_raises_the_limit() {
        let owes = |owed, limit| SelfRenewalFacts {
            debts: vec![LimitedDebt {
                owed: Money(owed),
                limit: Money(limit),
            }],
            ..facts(TODAY)
        };
        // Koha: under the category's debt it goes, over the checkout's limit or not.
        assert_eq!(check_self_renewal(&rule(), &owes(999, 500)), Ok(()));
        assert!(check_self_renewal(&rule(), &owes(1000, 500)).is_err());
        assert_eq!(
            check_self_renewal(&rule(), &owes(2000, 3000)),
            Ok(()),
            "a lower one stops nobody the desk would lend to"
        );
    }

    #[test]
    fn a_renewal_always_gives_a_later_day() {
        for (renewed, may) in [
            (None, false),
            (Some(TODAY - 1.days()), false),
            (Some(TODAY), false),
            (Some(TODAY + 1.days()), true),
        ] {
            let facts = SelfRenewalFacts {
                renewed,
                ..facts(TODAY)
            };
            assert_eq!(check_self_renewal(&rule(), &facts).is_ok(), may);
        }
    }

    #[test]
    fn what_is_kept_is_trimmed_and_has_limits() {
        let kept = SelfRenewal {
            debt: Some(Money(0)),
            questions: vec!["  Same\n address? ".to_owned(), " ".to_owned()],
            refusal: " Come to the desk. ".to_owned(),
            ..rule()
        }
        .checked()
        .unwrap();
        assert_eq!(kept.debt, None);
        assert_eq!(kept.questions, ["Same address?"]);
        assert_eq!(kept.refusal, "Come to the desk.");
        let bad = |rule: SelfRenewal| rule.checked().unwrap_err();
        assert_eq!(
            bad(SelfRenewal {
                days_after: MAX_DAYS + 1,
                ..rule()
            }),
            BadSelfRenewal::Days
        );
        assert_eq!(
            bad(SelfRenewal {
                debt: Some(Money(-1)),
                ..rule()
            }),
            BadSelfRenewal::Debt
        );
        assert_eq!(
            bad(SelfRenewal {
                questions: vec!["a".to_owned(); MAX_QUESTIONS + 1],
                ..rule()
            }),
            BadSelfRenewal::Text
        );
    }
}
