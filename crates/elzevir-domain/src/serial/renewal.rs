// SPDX-License-Identifier: GPL-3.0-or-later
//! When a subscription expires, and its renewal (docs/specs/serials/renewal-and-expiry.md,
//! items 1 to 7).

use std::num::NonZeroU16;

use jiff::civil::Date;

use super::frequency::{Count, FrequencyRule};
use super::prediction::{IssueDate, Length, Schedule, has_expired};
use super::subscription::{LengthUnit, MAX_LENGTH};

/// Where a subscription stands against its end date (items 2 and 3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Expiry {
    /// Neither about to expire nor expired.
    Running,
    /// The next issue comes on or after the end date (item 3).
    AboutToExpire,
    /// The latest issue is on or after the end date (item 2).
    Expired,
}

/// What a subscription's issues say for its expiry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssuesSoFar {
    /// The latest planned date of any of its issues, none without issues.
    pub latest_planned: Option<Date>,
    /// Which issue of its unit the next one is (Koha: `countissuesperunit`).
    pub in_unit: Count,
    /// How many issues have a published date after the start (Koha: `countissuesfrom`).
    pub published_since_start: u32,
}

/// Where a subscription of `schedule`, ending on `end` and of `length`, stands (items 2
/// and 3). An expired subscription is reported as expired, though it is also about to
/// expire. An irregular frequency counts the issues published since the start against a
/// length in issues.
///
/// Koha: `C4::Serials::HasSubscriptionExpired` and `abouttoexpire`
#[must_use]
pub fn expiry(
    schedule: &Schedule,
    end: Option<Date>,
    length: Option<Length>,
    issues: IssuesSoFar,
) -> Expiry {
    if schedule.rule == FrequencyRule::Irregular {
        let Some(Length::Issues(count)) = length else {
            return Expiry::Running;
        };
        let count = u32::from(count.get());
        return if issues.published_since_start > count {
            Expiry::Expired
        } else if issues.published_since_start.saturating_add(1) >= count {
            Expiry::AboutToExpire
        } else {
            Expiry::Running
        };
    }
    let (Some(end), Some(latest)) = (end, issues.latest_planned) else {
        return Expiry::Running;
    };
    if has_expired(Some(latest), end) {
        return Expiry::Expired;
    }
    let latest = IssueDate {
        published: latest,
        in_unit: issues.in_unit,
    };
    if schedule.about_to_expire(latest, end) {
        Expiry::AboutToExpire
    } else {
        Expiry::Running
    }
}

/// A renewal as the form sends it, before its rules (item 6).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RenewalForm {
    /// The new start date.
    pub start: Option<Date>,
    /// The new length: what it counts and how many.
    pub length: Option<(LengthUnit, i64)>,
    /// The new end date, which only an irregular frequency takes.
    pub end: Option<Date>,
}

/// Why a renewal is refused (item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, thiserror::Error)]
pub enum RenewalRefusal {
    /// The start date is missing.
    #[error("the start date is required")]
    NoStart,
    /// A regular frequency was given no length.
    #[error("a length is required")]
    NoLength,
    /// An irregular frequency was given neither a length nor an end date.
    #[error("a length or an end date is required")]
    NoLengthOrEnd,
    /// The length is below 1 or above [`MAX_LENGTH`].
    #[error("the length must be 1 to {MAX_LENGTH}")]
    BadLength,
    /// An irregular frequency counts its length in issues only.
    #[error("an irregular frequency is counted in issues")]
    IrregularNeedsIssues,
    /// The end date is before the start date.
    #[error("the end date is before the start date")]
    EndBeforeStart,
}

impl RenewalRefusal {
    /// The Fluent key of the message.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::NoStart => "renewal-error-no-start",
            Self::NoLength => "renewal-error-no-length",
            Self::NoLengthOrEnd => "renewal-error-no-length-or-end",
            Self::BadLength => "renewal-error-bad-length",
            Self::IrregularNeedsIssues => "renewal-error-irregular-needs-issues",
            Self::EndBeforeStart => "renewal-error-end-before-start",
        }
    }
}

/// A renewal that passed its rules: the new start, length and end date (item 7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Renewal {
    /// The new start date.
    pub start: Date,
    /// The new length.
    pub length: Option<Length>,
    /// The new end date: from the length for a regular frequency, as typed for an
    /// irregular one.
    pub end: Option<Date>,
}

impl RenewalForm {
    /// The renewal of a subscription of `schedule` whose next issue is `in_unit` of its
    /// unit, or every reason to refuse it (items 6 and 7). A regular frequency takes a
    /// length and ignores a typed end date, which the length gives; an irregular one
    /// takes a length in issues, an end date, or both.
    ///
    /// Koha: `C4::Serials::ReNewSubscription` (the end date by `GetExpirationDate`)
    ///
    /// # Errors
    /// Every [`RenewalRefusal`] that applies, in the order of the form.
    pub fn checked(
        self,
        schedule: &Schedule,
        in_unit: Count,
    ) -> Result<Renewal, Vec<RenewalRefusal>> {
        let irregular = schedule.rule == FrequencyRule::Irregular;
        let mut refusals = Vec::new();
        if self.start.is_none() {
            refusals.push(RenewalRefusal::NoStart);
        }
        let end = self.end.filter(|_| irregular);
        match (self.length, irregular) {
            (None, false) => refusals.push(RenewalRefusal::NoLength),
            (None, true) if end.is_none() => refusals.push(RenewalRefusal::NoLengthOrEnd),
            _ => {}
        }
        let length = self.length.and_then(|(unit, count)| {
            let checked = length_of(unit, count);
            if checked.is_none() {
                refusals.push(RenewalRefusal::BadLength);
            }
            checked
        });
        if irregular && matches!(length, Some(Length::Weeks(_) | Length::Months(_))) {
            refusals.push(RenewalRefusal::IrregularNeedsIssues);
        }
        if let (Some(start), Some(end)) = (self.start, end)
            && end < start
        {
            refusals.push(RenewalRefusal::EndBeforeStart);
        }
        let Some(start) = self.start.filter(|_| refusals.is_empty()) else {
            return Err(refusals);
        };
        let end = if irregular {
            end
        } else {
            length.and_then(|length| {
                schedule.end_date(
                    IssueDate {
                        published: start,
                        in_unit,
                    },
                    length,
                )
            })
        };
        Ok(Renewal { start, length, end })
    }
}

/// `count` of `unit` as a length, when it is 1 to [`MAX_LENGTH`].
fn length_of(unit: LengthUnit, count: i64) -> Option<Length> {
    u16::try_from(count)
        .ok()
        .filter(|count| *count <= MAX_LENGTH)
        .and_then(NonZeroU16::new)
        .map(|count| match unit {
            LengthUnit::Issues => Length::Issues(count),
            LengthUnit::Weeks => Length::Weeks(count),
            LengthUnit::Months => Length::Months(count),
        })
}

#[cfg(test)]
#[path = "renewal_tests.rs"]
mod tests;
