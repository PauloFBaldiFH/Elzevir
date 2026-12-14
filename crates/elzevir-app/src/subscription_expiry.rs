// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a subscription is about to expire or has expired, read from its issues
//! (docs/specs/serials/renewal-and-expiry.md, items 2, 3, 5 and 17).

use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::renewal::{Expiry, IssuesSoFar, expiry};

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

#[cfg(test)]
#[path = "subscription_expiry_tests.rs"]
mod tests;
