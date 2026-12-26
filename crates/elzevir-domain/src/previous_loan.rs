// SPDX-License-Identifier: GPL-3.0-or-later
//! The question of a title the patron had before, only for who keeps a reading history
//! (docs/specs/circulation/checkout.md, items 23g to 23i).

use elzevir_data::policy_choice::{ChoiceKey, ChoiceType};
use jiff::civil::DateTime;
use jiff::{Span, Zoned};

/// Whether the desk is asked about a title the patron had before (`CheckPrevCheckout`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskPreviousLoan {
    /// Never (`hardno`).
    Never,
    /// Of every patron who keeps a reading history (`hardyes`).
    Always,
}

impl AskPreviousLoan {
    /// Koha's name of the value, which the registry and the institution row use.
    #[must_use]
    pub const fn koha_name(self) -> &'static str {
        match self {
            Self::Never => "hardno",
            Self::Always => "hardyes",
        }
    }

    /// The value of that name, if any.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"hardno" => Some(Self::Never),
            b"hardyes" => Some(Self::Always),
            _ => None,
        }
    }

    /// The value of Koha's preference: `softyes` asks of whoever no exception leaves out,
    /// so it is brought as `hardyes`. `softno` asks only of the exceptions, of Item types,
    /// categories and patrons, which here are each patron's own agreement: `None`, for the
    /// library to choose.
    ///
    /// Koha: `Koha::Patron::wants_check_for_previous_checkout`.
    #[must_use]
    pub fn from_koha(text: &str) -> Option<Self> {
        match text {
            "softyes" => Some(Self::Always),
            other => Self::from_name(other),
        }
    }

    /// Koha's default, as the registry declares it.
    #[must_use]
    pub const fn koha_default() -> Self {
        if let ChoiceType::Options { koha_default, .. } = ChoiceKey::AskPreviousLoan.info().value
            && let Some(value) = Self::from_name(koha_default)
        {
            return value;
        }
        Self::Never
    }
}

/// The loan of the same title the patron has or had.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviousLoan {
    /// Another copy is with the patron now (`CURRENTISSUE`).
    OnLoan,
    /// It came back (`PREVISSUE`).
    Returned,
}

/// The moment a return has to be after to count, `days` before `at`; `None` when every
/// return kept counts, as with no days.
///
/// Koha: `Koha::Patron::do_check_for_previous_checkout` (`CheckPrevCheckoutDelay`).
#[must_use]
pub fn returned_after(at: &Zoned, days: u32) -> Option<DateTime> {
    if days == 0 {
        return None;
    }
    let span = Span::new().try_days(i64::from(days)).ok()?;
    at.datetime().checked_sub(span).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn koha_s_exceptions_are_not_guessed() {
        for (koha, expected) in [
            ("hardno", Some(AskPreviousLoan::Never)),
            ("softno", None),
            ("softyes", Some(AskPreviousLoan::Always)),
            ("hardyes", Some(AskPreviousLoan::Always)),
            ("other", None),
        ] {
            assert_eq!(AskPreviousLoan::from_koha(koha), expected, "{koha}");
        }
        assert_eq!(AskPreviousLoan::koha_default(), AskPreviousLoan::Never);
    }

    #[test]
    fn no_days_and_days_past_the_calendar_count_every_return() {
        let at: Zoned = "2026-11-12T10:00:00[America/Sao_Paulo]".parse().unwrap();
        assert_eq!(returned_after(&at, 0), None);
        assert_eq!(returned_after(&at, u32::MAX), None);
        assert_eq!(
            returned_after(&at, 30).unwrap().to_string(),
            "2026-10-13T10:00:00"
        );
    }
}
