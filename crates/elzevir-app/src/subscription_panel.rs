// SPDX-License-Identifier: GPL-3.0-or-later
//! What a subscription's page says of it at a glance: what came, what did not, what to
//! claim and when it ends, with the same rules as the Serials work lists
//! (docs/specs/serials/subscriptions.md, items 24.5 and 24.8).

use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::Balance;
use elzevir_domain::serial::receiving::{IssueState, is_claimable};
use elzevir_domain::serial::renewal::Expiry;
use jiff::Span;
use jiff::civil::Date;

use crate::serial_issues::Issue;
use crate::subscriptions::Subscription;

/// How many days ahead a subscription counts as about to end, on the staff home and on
/// its own page (docs/specs/serials/renewal-and-expiry.md, item 19).
pub const ENDING_DAYS: i64 = 30;

/// The day before which an end date counts as about to end or past, `today`: the day
/// after the last one counted, as the expiry work list asks for it. `None` past the
/// calendar's end.
#[must_use]
pub fn ending_before(today: Date) -> Option<Date> {
    today.checked_add(Span::new().days(ENDING_DAYS + 1)).ok()
}

/// What asks for attention in a subscription (item 24.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Attention {
    /// It is closed, so the work lists leave it out.
    Closed,
    /// The claims page lists these issues of it.
    ToClaim {
        /// How many issues.
        issues: usize,
    },
    /// It names no vendor, so nothing of it can be claimed.
    NoVendor {
        /// How many issues did not come.
        issues: usize,
    },
    /// It is about to end or has ended: the warning of renewal-and-expiry.md, item 17,
    /// or an end date the staff home counts (item 19 there).
    Ending {
        /// The end date, if it has one.
        on: Option<Date>,
        /// Days from today to it, below zero when it is past; `None` without an end date,
        /// or when its issues went past an end date still ahead.
        days: Option<i32>,
        /// Whether it has ended rather than being about to.
        ended: bool,
    },
    /// It is open and no issue is expected.
    NothingExpected,
}

/// What a subscription's page says at a glance (item 24.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Panel {
    /// What asks for attention, in the order the page shows it.
    pub attention: Vec<Attention>,
    /// How many issues came.
    pub came: usize,
    /// The latest published date of the issues that came.
    pub latest: Option<Date>,
    /// How many issues did not come: late, claimed, missing, or expected by today.
    pub absent: usize,
}

/// Whether an issue in `state` came to the library.
#[must_use]
pub const fn came(state: IssueState) -> bool {
    match state {
        IssueState::Arrived
        | IssueState::Circulating
        | IssueState::OutForBinding
        | IssueState::Bound => true,
        IssueState::Expected
        | IssueState::Late
        | IssueState::Claimed
        | IssueState::Missing(_)
        | IssueState::NotIssued
        | IssueState::Stopped => false,
    }
}

/// What the page of `subscription` says `today`, from `issues`, every issue of it, and
/// `expiry`, where they stand against its end date.
#[must_use]
pub fn panel(
    subscription: &Subscription,
    issues: &[Issue],
    expiry: Option<Expiry>,
    today: Date,
) -> Panel {
    let absent = issues
        .iter()
        .filter(|issue| is_claimable(issue.state, issue.planned, today))
        .count();
    let arrived = issues.iter().filter(|issue| came(issue.state));
    Panel {
        attention: attention(subscription, absent, expiry, today),
        came: arrived.clone().count(),
        latest: arrived.filter_map(|issue| issue.published).max(),
        absent,
    }
}

/// The line about the end of an open subscription ending `on`, if it asks for one.
fn ending(on: Option<Date>, expiry: Option<Expiry>, today: Date) -> Option<Attention> {
    let days = on.map(|on| today.until(on).map_or(0, |span| span.get_days()));
    let near = on.is_some_and(|on| ending_before(today).is_some_and(|before| on < before));
    let past = days.is_some_and(|days| days < 0);
    let by_issues = expiry.unwrap_or(Expiry::Running);
    (near || by_issues != Expiry::Running).then_some(Attention::Ending {
        on,
        days: days.filter(|_| past || by_issues != Expiry::Expired),
        ended: past || by_issues == Expiry::Expired,
    })
}

fn attention(
    subscription: &Subscription,
    absent: usize,
    expiry: Option<Expiry>,
    today: Date,
) -> Vec<Attention> {
    if subscription.closed {
        return vec![Attention::Closed];
    }
    let mut attention = Vec::new();
    if subscription.draft.vendor.is_none() {
        attention.push(Attention::NoVendor { issues: absent });
    } else if absent > 0 {
        attention.push(Attention::ToClaim { issues: absent });
    }
    attention.extend(ending(subscription.end_date, expiry, today));
    if subscription.expected.is_none() {
        attention.push(Attention::NothingExpected);
    }
    attention
}

/// What order lines cost by year, newest first, leaving cancelled ones out; each line is
/// its day, its status and its cost (item 24.8).
#[must_use]
pub fn cost_by_year(
    lines: impl IntoIterator<Item = (Date, LineStatus, Balance)>,
) -> Vec<(i16, Balance)> {
    let mut years = std::collections::BTreeMap::new();
    for (day, status, cost) in lines {
        if status != LineStatus::Cancelled {
            let sum = years.entry(day.year()).or_insert(Balance::default());
            *sum = *sum + cost;
        }
    }
    years.into_iter().rev().collect()
}

#[cfg(test)]
#[path = "subscription_panel_tests.rs"]
mod tests;
