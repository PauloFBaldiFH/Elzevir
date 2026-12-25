// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a subscription is about to expire or has expired, read from its issues
//! (docs/specs/serials/renewal-and-expiry.md, items 2, 3, 5 and 17), and the renewal
//! of several at once (item 9).

use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::prediction::Length;
use elzevir_domain::serial::renewal::{Expiry, IssuesSoFar, RenewalForm, expiry};
use elzevir_domain::serial::subscription::LengthUnit;
use serde::{Deserialize, Serialize};

use crate::serial_issues::Issue;
use crate::subscriptions::Subscription;

/// What `issues`, every issue of `subscription`, say for its expiry: the latest planned
/// date of any of them, and how many have a published date after its start.
///
/// Koha: `C4::Serials::abouttoexpire` (`max(planneddate)`), `countissuesfrom`
#[must_use]
pub fn issues_so_far(subscription: &Subscription, issues: &[Issue]) -> IssuesSoFar {
    let start = subscription.draft.terms.start;
    let published = issues
        .iter()
        .filter(|issue| issue.published.is_some_and(|day| day > start))
        .count();
    IssuesSoFar {
        latest_planned: issues.iter().filter_map(|issue| issue.planned).max(),
        in_unit: subscription.in_unit,
        published_since_start: u32::try_from(published).unwrap_or(u32::MAX),
    }
}

/// Where `subscription`, whose frequency follows `rule`, stands against its end date;
/// `None` for a closed subscription, which shows no warning (item 5).
#[must_use]
pub fn expiry_of(
    subscription: &Subscription,
    rule: FrequencyRule,
    issues: &[Issue],
) -> Option<Expiry> {
    if subscription.closed {
        return None;
    }
    let terms = &subscription.draft.terms;
    Some(expiry(
        &terms.schedule(rule),
        subscription.end_date,
        terms.length,
        issues_so_far(subscription, issues),
    ))
}

/// Why a renewal of several at once skips a subscription (item 9).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkippedRenewal {
    /// It is closed.
    Closed,
    /// It has no end date to start again on.
    NoEndDate,
    /// It has no length to keep.
    NoLength,
    /// Its frequency is irregular, so its new end date must be typed.
    Irregular,
}

impl SkippedRenewal {
    /// The Fluent key of the reason.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::Closed => "expiry-skipped-closed",
            Self::NoEndDate => "expiry-skipped-no-end",
            Self::NoLength => "expiry-skipped-no-length",
            Self::Irregular => "expiry-skipped-irregular",
        }
    }
}

/// The renewal that the renewal of several at once gives `subscription`, whose frequency
/// follows `rule`: it starts again on its end date and keeps its own length (item 9).
///
/// Koha: `serials/subscription-renew.pl` (`cud-multi_renew`)
///
/// # Errors
///
/// [`SkippedRenewal`] for a subscription that the renewal of several leaves alone.
pub fn renewal_of_several(
    subscription: &Subscription,
    rule: FrequencyRule,
) -> Result<RenewalForm, SkippedRenewal> {
    if subscription.closed {
        return Err(SkippedRenewal::Closed);
    }
    let start = subscription.end_date.ok_or(SkippedRenewal::NoEndDate)?;
    let length = match subscription.draft.terms.length {
        None => return Err(SkippedRenewal::NoLength),
        Some(Length::Issues(count)) => (LengthUnit::Issues, count),
        Some(Length::Weeks(count)) => (LengthUnit::Weeks, count),
        Some(Length::Months(count)) => (LengthUnit::Months, count),
    };
    if rule == FrequencyRule::Irregular {
        return Err(SkippedRenewal::Irregular);
    }
    Ok(RenewalForm {
        start: Some(start),
        length: Some((length.0, i64::from(length.1.get()))),
        end: None,
    })
}

#[cfg(test)]
#[path = "subscription_expiry_tests.rs"]
pub(crate) mod tests;
