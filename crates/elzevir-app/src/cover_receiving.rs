// SPDX-License-Identifier: GPL-3.0-or-later
//! Which issue a serial's cover is for, among the subscriptions of its title
//! (docs/specs/serials/receiving.md, items 36 to 38).

use elzevir_domain::catalog::BranchId;
use elzevir_domain::serial::cover_code::{AddOn, CoverIssue, Naming};
use elzevir_domain::serial::frequency::FrequencyRule;
use elzevir_domain::serial::numbering::NumberingPattern;
use elzevir_domain::serial::receiving::IssueState;
use jiff::civil::Date;

use crate::serial_issues::{Issue, IssueId};
use crate::subscriptions::SubscriptionId;

/// How far from today, either way, the date of an issue may be for two digits to name it:
/// they repeat every year, so half a year (item 37.1).
const NAMED_WITHIN_DAYS: i32 = 183;

/// One subscription of the title on the cover, with its issues, newest first.
#[derive(Debug, Clone, Copy)]
pub struct TitleSubscription<'a> {
    /// The subscription.
    pub id: SubscriptionId,
    /// The branch its issues go to.
    pub branch: BranchId,
    /// Whether it is closed, which receives nothing (item 17).
    pub closed: bool,
    /// Its numbering pattern, when it is known.
    pub pattern: Option<&'a NumberingPattern>,
    /// Its frequency, when it is known.
    pub frequency: Option<FrequencyRule>,
    /// Its issues.
    pub issues: &'a [Issue],
}

/// An issue of a subscription.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Offer {
    /// The subscription.
    pub subscription: SubscriptionId,
    /// The issue.
    pub issue: IssueId,
}

/// What reading a cover comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoverReading {
    /// The add-on names one issue that may arrive, and no other: it is received.
    Receive(Offer),
    /// A person says which issue it is.
    Choose {
        /// The issues that may arrive, the session's branch first.
        offers: Vec<Offer>,
        /// The place in `offers` of the likely one; none when the add-on names none of
        /// them, so nobody receives the wrong issue with one key.
        likely: Option<usize>,
    },
    /// The issue the add-on names is already here.
    Already(Offer),
    /// The subscription waits for no issue.
    NothingExpected(SubscriptionId),
    /// Every subscription of the title is closed.
    Closed(SubscriptionId),
    /// The title has no subscription.
    NoSubscription,
}

/// Whether an issue in `state` may still arrive without anything naming it (item 36.2).
const fn awaited(state: IssueState) -> bool {
    matches!(
        state,
        IssueState::Expected | IssueState::Late | IssueState::Claimed
    )
}

/// Whether an issue in `state` is in the library.
const fn here(state: IssueState) -> bool {
    matches!(
        state,
        IssueState::Arrived
            | IssueState::Circulating
            | IssueState::OutForBinding
            | IssueState::Bound
    )
}

/// How far `add_on` names `issue`, on `today`.
fn named(
    subscription: &TitleSubscription<'_>,
    issue: &Issue,
    add_on: Option<AddOn>,
    today: Date,
) -> Naming {
    let Some(add_on) = add_on else {
        return Naming::No;
    };
    // Receiving writes the day it was done over the planned date (item 29).
    let date = issue
        .published
        .or(issue.planned.filter(|_| !here(issue.state)));
    let near = date.is_none_or(|date| {
        // Two valid dates are always days apart.
        date.since(today)
            .is_ok_and(|span| span.get_days().abs() <= NAMED_WITHIN_DAYS)
    });
    if matches!(add_on, AddOn::Two(_)) && !near {
        return Naming::No;
    }
    CoverIssue {
        pattern: subscription.pattern,
        frequency: subscription.frequency,
        values: issue.values,
        typed: issue.number.as_deref(),
        date,
    }
    .named_by(add_on)
}

/// Which issue a cover with `add_on` is for, read at `branch` on `today`, among the
/// `subscriptions` of its title (items 36 to 38).
#[must_use]
pub fn read_cover(
    add_on: Option<AddOn>,
    branch: Option<BranchId>,
    today: Date,
    subscriptions: &[TitleSubscription<'_>],
) -> CoverReading {
    let Some(first) = subscriptions.first() else {
        return CoverReading::NoSubscription;
    };
    let mut open: Vec<&TitleSubscription<'_>> = subscriptions
        .iter()
        .filter(|subscription| !subscription.closed)
        .collect();
    // A stable sort: the others keep their order.
    open.sort_by_key(|subscription| Some(subscription.branch) != branch);
    let Some(waiting) = open.first() else {
        return CoverReading::Closed(first.id);
    };
    let mut offers = Vec::new();
    let mut already = None;
    for subscription in &open {
        for issue in subscription.issues {
            let naming = named(subscription, issue, add_on, today);
            let offer = Offer {
                subscription: subscription.id,
                issue: issue.id,
            };
            if here(issue.state) {
                if naming == Naming::Names {
                    already = already.or(Some(offer));
                }
            } else if awaited(issue.state)
                || (matches!(issue.state, IssueState::Missing(_)) && naming != Naming::No)
            {
                offers.push((offer, naming, issue.state));
            }
        }
    }
    let mut names = offers
        .iter()
        .filter(|(_, naming, _)| *naming == Naming::Names);
    match (names.next(), names.next(), already) {
        (Some((offer, ..)), None, None) => return CoverReading::Receive(*offer),
        (None, _, Some(offer)) => return CoverReading::Already(offer),
        _ => {}
    }
    if offers.is_empty() {
        return CoverReading::NothingExpected(waiting.id);
    }
    let first_with = |wanted: Naming| offers.iter().position(|(_, naming, _)| *naming == wanted);
    let likely = if add_on.is_some() {
        first_with(Naming::Names).or_else(|| first_with(Naming::Perhaps))
    } else {
        offers
            .iter()
            .position(|(_, _, state)| *state == IssueState::Expected)
    };
    CoverReading::Choose {
        offers: offers.into_iter().map(|(offer, ..)| offer).collect(),
        likely,
    }
}

#[cfg(test)]
#[path = "cover_receiving_tests.rs"]
mod tests;
