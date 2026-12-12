// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Subscriptions" section of an OPAC record (docs/specs/serials/history-and-alerts.md,
//! item 10), read for each request like the copies, so a received issue shows without
//! changing the record's cached body.

use elzevir_app::subscription_views::latest_issues;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{I18n, OpacSubscriptionView, SubscriptionFact};

use super::history::period;
use super::instance_subscriptions::{Found, Ports, Read, read};
use super::issues::{issue_row, list_text};
use crate::AppState;

/// The subscriptions of `id` as the OPAC shows them, oldest first; none when the server
/// keeps no subscriptions or they cannot be read, so the record still draws, as with
/// unreadable covers. The caller shows only a record the OPAC shows (item 13).
pub(crate) fn record_subscriptions(state: &AppState, id: InstanceId) -> Vec<OpacSubscriptionView> {
    let Some(ports) = Ports::of(state) else {
        return Vec::new();
    };
    // Unreadable subscriptions leave the record without the section.
    let Ok(Some(found)) = read(state, &ports, id) else {
        return Vec::new();
    };
    found
        .subscriptions
        .iter()
        .map(|subscription| view(state, &found, subscription))
        .collect()
}

/// One subscription: what Koha's `opac-detail.pl` tab shows, without the staff note, the
/// history's staff note and the received list.
fn view(state: &AppState, found: &Found, read: &Read) -> OpacSubscriptionView {
    let t = &state.inner.i18n;
    let subscription = &read.subscription;
    let draft = &subscription.draft;
    // The subscription's own count, else `[opac] serial_issue_count` (item 5).
    let count = state
        .inner
        .config
        .issue_counts
        .opac
        .or_own(draft.history.opac_count);
    let latest: Vec<_> = latest_issues(&read.issues, count)
        .into_iter()
        .map(|issue| issue_row(t, found.pattern_of(subscription), draft, issue))
        .collect();
    OpacSubscriptionView {
        library: found.codes.branch(draft.branch).to_owned(),
        closed: subscription.closed,
        facts: facts(t, found, read),
        notes: [&draft.terms.note, &read.history.public_note]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        latest_text: t.get_numbers(
            "opac-subscription-latest",
            &[("count", u64::try_from(latest.len()).unwrap_or(u64::MAX))],
        ),
        latest,
    }
}

/// Shelving place and call number when it has them, its period, and the missing list when
/// it has one, as Koha's tab leaves out what is empty.
fn facts(t: &I18n, found: &Found, read: &Read) -> Vec<SubscriptionFact> {
    let draft = &read.subscription.draft;
    let fact = |key: &str, value: String| SubscriptionFact {
        label: t.get(key),
        value,
        href: None,
    };
    let mut facts = Vec::new();
    if let Some(place) = draft.sublocation {
        facts.push(fact(
            "subscription-page-sublocation",
            found.codes.location(place).to_owned(),
        ));
    }
    if let Some(call_number) = &draft.terms.call_number {
        facts.push(fact("subscription-page-call-number", call_number.clone()));
    }
    facts.push(fact("opac-subscription-period", period(t, &read.history)));
    if read
        .history
        .lists
        .missing
        .split(';')
        .any(|entry| !entry.trim().is_empty())
    {
        facts.push(fact(
            "subscription-issues-missing",
            list_text(t, &read.history.lists.missing),
        ));
    }
    facts
}
