// SPDX-License-Identifier: GPL-3.0-or-later
//! What it means that a patron says a book on loan was already returned
//! (docs/specs/circulation/return-claims.md).

use jiff::civil::Date;
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};

use crate::account::DebitType;
use crate::catalog::Money;
use crate::long_overdue::lost_charges;

/// Whether a claim charges the patron for the loss (`ClaimReturnedChargeFee`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ClaimCharge {
    /// `ask`, Koha's default: the staff say it at each claim.
    #[default]
    Ask,
    /// `charge`: always.
    Charge,
    /// `no_charge`: never.
    NoCharge,
}

impl ClaimCharge {
    /// Koha's name of the value.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Charge => "charge",
            Self::NoCharge => "no_charge",
        }
    }

    /// The value of Koha's name; `None` for a value Koha does not read.
    #[must_use]
    pub fn from_koha(name: &str) -> Option<Self> {
        [Self::Ask, Self::Charge, Self::NoCharge]
            .into_iter()
            .find(|value| value.koha_name() == name)
    }

    /// Whether this claim charges; `asked` is what the staff said, heard only with
    /// [`ClaimCharge::Ask`].
    ///
    /// Koha: `Koha::Checkout::claim_returned`.
    #[must_use]
    pub const fn charges(self, asked: bool) -> bool {
        match self {
            Self::Ask => asked,
            Self::Charge => true,
            Self::NoCharge => false,
        }
    }
}

/// The loan and its Item when the claim is made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClaimedLoan {
    /// The Item's lost status, 0 when it is not lost.
    pub lost: i64,
    /// The loan already has a claim, whatever became of it.
    pub claimed: bool,
    /// The loan was already charged for the loss of the Item.
    pub charged: bool,
    /// The lost item processing fee of the circulation rules.
    pub processing_fee: Option<Money>,
    /// The Item's replacement price.
    pub replacement_price: Option<Money>,
}

/// What a claim does. The loan stays open in every case (item 2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimMade {
    /// The Item's lost status from now on.
    pub lost: i64,
    /// The fine posted so far becomes `LOST`; otherwise it stays as it is. It grows no
    /// more either way, because the Item is lost.
    pub fine_lost: bool,
    /// What the patron is charged, in order.
    pub charges: Vec<(DebitType, Money)>,
}

/// Why a claim is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ClaimRefusal {
    /// A loan has at most one claim (item 1).
    #[error("the loan already has a claim")]
    AlreadyClaimed,
}

/// Whether a claim made on `made` reached the library's term of `days` by `today`, and its
/// Item is given up (item 12). A term of 0 days never comes.
#[must_use]
pub fn term_over(made: Date, days: u32, today: Date) -> bool {
    days > 0 && days_after(made, days).is_some_and(|last| last <= today)
}

/// Whether a claim settled on `settled` is past the `days` the library keeps it on `today`
/// (item 16). 0 days keeps it always.
///
/// Koha: `misc/cronjobs/cleanup_database.pl --return-claims`, through
/// `Koha::Objects::filter_by_last_update`.
#[must_use]
pub fn past_keeping(settled: Date, days: u32, today: Date) -> bool {
    days > 0 && days_after(settled, days).is_some_and(|last| last < today)
}

/// `None` past the end of the calendar, which no claim reaches.
fn days_after(day: Date, days: u32) -> Option<Date> {
    day.checked_add(jiff::Span::new().try_days(i64::from(days)).ok()?)
        .ok()
}

/// Decides a claim, with `lost_status` for the Item and `charge` for the patron.
///
/// Koha: `Koha::Checkout::claim_returned`, `C4::Circulation::LostItem` from
/// `claim_returned`, `C4::Accounts::chargelostitem`.
///
/// # Errors
///
/// [`ClaimRefusal::AlreadyClaimed`] when the loan already has a claim.
pub fn claim(
    loan: &ClaimedLoan,
    lost_status: i64,
    charge: bool,
) -> Result<ClaimMade, ClaimRefusal> {
    if loan.claimed {
        return Err(ClaimRefusal::AlreadyClaimed);
    }
    Ok(ClaimMade {
        lost: if loan.lost == 0 {
            lost_status
        } else {
            loan.lost
        },
        fine_lost: charge,
        charges: if charge && !loan.charged {
            lost_charges(loan.processing_fee, loan.replacement_price)
        } else {
            Vec::new()
        },
    })
}

/// How a claim ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClaimOutcome {
    /// The Item was in the library: the patron was right (item 8).
    FoundHere,
    /// The patron had the Item and brought it (item 10).
    BroughtByPatron,
    /// The Item was given up (item 11).
    Lost,
    /// The claim was a mistake (item 14).
    Withdrawn,
}

impl ClaimOutcome {
    /// Whether the claim counts among those the patron made (item 15).
    #[must_use]
    pub const fn counts(self) -> bool {
        !matches!(self, Self::Withdrawn)
    }
}

/// Whether the record warns about a patron with this many claims (item 15).
///
/// Koha: `patron_messages.inc` (`return_claims.count > ClaimReturnedWarningThreshold`,
/// where a blank preference is 0).
#[must_use]
pub const fn warns(claims: u32, threshold: u32) -> bool {
    claims > threshold
}

/// Whether an open claim made at `made` became lost by itself at `at`: `term` whole
/// calendar days have passed since the day it was made (item 12). Without a term it never
/// does.
#[must_use]
pub fn term_passed(made: &Zoned, at: &Zoned, term: Option<u32>) -> bool {
    term.and_then(|days| made.date().checked_add(i64::from(days).days()).ok())
        .is_some_and(|last| at.with_time_zone(made.time_zone().clone()).date() > last)
}

#[cfg(test)]
#[path = "return_claim_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;

    const LOAN: ClaimedLoan = ClaimedLoan {
        lost: 0,
        claimed: false,
        charged: false,
        processing_fee: Some(Money(300)),
        replacement_price: Some(Money(4_500)),
    };

    #[test]
    fn only_asking_hears_the_staff() {
        let answers = |charge: ClaimCharge| (charge.charges(false), charge.charges(true));
        assert_eq!(answers(ClaimCharge::Ask), (false, true));
        assert_eq!(answers(ClaimCharge::Charge), (true, true));
        assert_eq!(answers(ClaimCharge::NoCharge), (false, false));
    }

    #[test]
    fn a_term_ends_on_its_last_day_and_keeping_the_day_after() {
        let day = |day| jiff::civil::date(2026, 12, day);
        assert!(!term_over(day(1), 10, day(10)));
        assert!(term_over(day(1), 10, day(11)));
        assert!(!past_keeping(day(1), 10, day(11)));
        assert!(past_keeping(day(1), 10, day(12)));
        // Zero is none, and a number past the calendar never comes.
        for days in [0, u32::MAX] {
            assert!(!term_over(day(1), days, day(31)));
            assert!(!past_keeping(day(1), days, day(31)));
        }
    }

    #[test]
    fn a_second_claim_is_refused_even_with_nothing_to_charge() {
        let again = ClaimedLoan {
            claimed: true,
            ..LOAN
        };
        for charge in [false, true] {
            assert_eq!(claim(&again, 4, charge), Err(ClaimRefusal::AlreadyClaimed));
        }
    }

    #[test]
    fn an_item_with_no_price_and_no_fee_is_claimed_and_charges_nothing() {
        let free = ClaimedLoan {
            processing_fee: None,
            replacement_price: Some(Money(0)),
            ..LOAN
        };
        let made = claim(&free, 4, true).unwrap();
        assert_eq!((made.lost, made.charges.len()), (4, 0));
    }

    #[test]
    fn a_claim_becomes_lost_after_the_last_day_of_its_term() {
        let made: Zoned = "2026-12-01T23:50:00-03:00[America/Sao_Paulo]"
            .parse()
            .unwrap();
        let passed = |at: &str, term| term_passed(&made, &at.parse().unwrap(), term);
        let (last, next) = (
            "2026-12-31T23:59:00-03:00[America/Sao_Paulo]",
            "2027-01-01T00:00:00-03:00[America/Sao_Paulo]",
        );
        assert!(!passed(last, Some(30)));
        assert!(passed(next, Some(30)));
        assert!(!passed(next, None));
        // The day is the one of the library where the claim was made.
        assert!(!passed("2027-01-01T02:00:00+00:00[UTC]", Some(30)));
    }

    #[test]
    fn a_warning_comes_above_the_number_and_a_withdrawn_claim_does_not_count() {
        assert!(!warns(0, 0));
        assert!(warns(1, 0));
        assert!(!warns(3, 3));
        assert!(warns(4, 3));
        assert!(!ClaimOutcome::Withdrawn.counts());
        assert!(ClaimOutcome::BroughtByPatron.counts());
    }
}
