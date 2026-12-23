// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the library asks its patrons to accept its privacy policy
//! (docs/specs/opac/privacy-policy-consent.md, item 2), and what follows a refusal (items 14
//! and 15).

use jiff::Span;
use jiff::civil::Date;

/// How the library asks for the consent to its privacy policy.
///
/// Koha: `PrivacyPolicyConsent`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyConsent {
    /// It does not ask.
    NotAsked,
    /// It asks, and a patron who has not accepted uses their account all the same.
    Asked,
    /// It asks, and the account opens only for who accepted.
    Required,
}

impl PolicyConsent {
    /// The name the choice is stored under and the registry declares: Koha's own, where it
    /// has one.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::NotAsked => "not_asked",
            Self::Asked => "Permissive",
            Self::Required => "Enforced",
        }
    }

    /// The value named `name`, if any; `const` so the registry's default resolves at
    /// compile time.
    #[must_use]
    pub const fn from_name(name: &str) -> Option<Self> {
        match name.as_bytes() {
            b"not_asked" => Some(Self::NotAsked),
            b"Permissive" => Some(Self::Asked),
            b"Enforced" => Some(Self::Required),
            _ => None,
        }
    }

    /// The value Koha's preference stands for: `Permissive`, `Enforced`, or empty, which
    /// Koha shows as "disabled".
    #[must_use]
    pub const fn from_koha(value: &str) -> Option<Self> {
        if value.is_empty() {
            return Some(Self::NotAsked);
        }
        match Self::from_name(value) {
            Some(Self::NotAsked) | None => None,
            known => known,
        }
    }

    /// Whether patrons are asked at all.
    #[must_use]
    pub const fn asks(self) -> bool {
        !matches!(self, Self::NotAsked)
    }
}

/// The last day a patron who refused the policy, or asked for their data to be erased, on
/// `asked` may change their mind before the account is closed; `None` when the library never
/// closes one, or the day is beyond the calendar (item 14).
///
/// Koha: `UnsubscribeReflectionDelay`
#[must_use]
pub fn last_day_to_reconsider(asked: Date, days: u32) -> Option<Date> {
    if days == 0 {
        return None;
    }
    asked.checked_add(Span::new().try_days(days).ok()?).ok()
}

/// The first day whose answers may still be changed on `today`: the accounts of earlier ones
/// are closed. `None` as in [`last_day_to_reconsider`].
///
/// Koha: `Koha::Patrons::search_unsubscribed`
#[must_use]
pub fn first_day_still_open(today: Date, days: u32) -> Option<Date> {
    if days == 0 {
        return None;
    }
    today.checked_sub(Span::new().try_days(days).ok()?).ok()
}

/// The last day of the enrolment of an account closed on `today`: the day before, and never
/// later than it was (item 15).
///
/// Koha: `Koha::Patron::lock`, `expire`
#[must_use]
pub fn closed_enrolment_end(expires: Date, today: Date) -> Date {
    today.yesterday().map_or(expires, |day| day.min(expires))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn each_value_reads_back_by_its_name() {
        for value in [
            PolicyConsent::NotAsked,
            PolicyConsent::Asked,
            PolicyConsent::Required,
        ] {
            assert_eq!(PolicyConsent::from_name(value.name()), Some(value));
        }
        assert_eq!(PolicyConsent::from_name("enforced"), None);
    }

    #[test]
    fn kohas_values_have_theirs() {
        assert_eq!(PolicyConsent::from_koha(""), Some(PolicyConsent::NotAsked));
        assert_eq!(
            PolicyConsent::from_koha("Permissive"),
            Some(PolicyConsent::Asked)
        );
        assert_eq!(
            PolicyConsent::from_koha("Enforced"),
            Some(PolicyConsent::Required)
        );
        assert_eq!(PolicyConsent::from_koha("not_asked"), None);
        assert_eq!(PolicyConsent::from_koha("yes"), None);
    }

    #[test]
    fn an_account_is_closed_once_the_days_are_over() {
        let asked = date(2026, 12, 20);
        assert_eq!(last_day_to_reconsider(asked, 0), None);
        assert_eq!(first_day_still_open(asked, 0), None);
        assert_eq!(last_day_to_reconsider(asked, u32::MAX), None);
        assert_eq!(first_day_still_open(asked, u32::MAX), None);
        for days in [1, 7, 30, 365] {
            let last = last_day_to_reconsider(asked, days).unwrap();
            let closes = |today| first_day_still_open(today, days).unwrap() > asked;
            assert!(!closes(last), "{days}");
            assert!(closes(last.tomorrow().unwrap()), "{days}");
        }
    }

    #[test]
    fn closing_never_lengthens_an_enrolment() {
        let today = date(2027, 1, 1);
        assert_eq!(
            closed_enrolment_end(date(2027, 6, 30), today),
            date(2026, 12, 31)
        );
        assert_eq!(
            closed_enrolment_end(date(2026, 3, 1), today),
            date(2026, 3, 1)
        );
    }
}
