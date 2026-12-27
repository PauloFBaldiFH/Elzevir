// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Subscriptions" section of an OPAC record (docs/specs/serials/history-and-alerts.md,
//! item 10), read for each request like the copies, so a received issue shows without
//! changing the record's cached body.

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::serial_issues::Issue;
use elzevir_app::subscription_views::{issues_by_year, latest_issues};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_web_templates::{
    I18n, OpacIssueRow, OpacIssueSummary, OpacIssueYear, OpacSerialIssues, OpacSubscriptionView,
    SubscriptionFact,
};

use super::history::period;
use super::instance_subscriptions::{Found, Ports, Read, read};
use super::issues::{issue_number, issue_row, list_text, state_class, state_label};
use super::opac_alerts::{Offers, Reader};
use crate::opac::{missing, not_found, unavailable};
use crate::patron_login::no_store;
use crate::patrons::shown;
use crate::{AppState, render};

/// The subscriptions of `id` as the OPAC shows them to `reader`, oldest first; none when
/// the server keeps no subscriptions or they cannot be read, so the record still draws, as
/// with unreadable covers. The caller shows only a record the OPAC shows (item 13).
pub(crate) fn record_subscriptions(
    state: &AppState,
    id: InstanceId,
    reader: Reader,
) -> Vec<OpacSubscriptionView> {
    let Some(ports) = Ports::of(state) else {
        return Vec::new();
    };
    // Unreadable subscriptions leave the record without the section.
    let Ok(Some(found)) = read(state, &ports, id) else {
        return Vec::new();
    };
    let offers = Offers::read(state, reader, subscriptions_of(&found));
    let back = format!("/record/{}", id.0);
    found
        .subscriptions
        .iter()
        .map(|subscription| {
            view(
                state,
                &found,
                subscription,
                offers.offer(&subscription.subscription, &back),
            )
        })
        .collect()
}

/// The subscriptions `found` holds.
fn subscriptions_of(
    found: &Found,
) -> impl Iterator<Item = &elzevir_app::subscriptions::Subscription> {
    found.subscriptions.iter().map(|read| &read.subscription)
}

/// One subscription: what Koha's `opac-detail.pl` tab shows, without the staff note, the
/// history's staff note and the received list, and its alert button (item 20).
fn view(
    state: &AppState,
    found: &Found,
    read: &Read,
    alert: Option<elzevir_web_templates::AlertOffer>,
) -> OpacSubscriptionView {
    let t = &state.inner.i18n;
    let subscription = &read.subscription;
    let draft = &subscription.draft;
    // The subscription's own count, else the library's (`technical.serials.opac_issue_count`) (item 5).
    let count = state
        .technical()
        .opac_issue_count()
        .value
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
        alert,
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
    if listed(&read.history.lists.missing) {
        facts.push(fact(
            "subscription-issues-missing",
            list_text(t, &read.history.lists.missing),
        ));
    }
    facts
}

/// Whether the list has an entry, as Koha's tab leaves an empty list out.
fn listed(list: &str) -> bool {
    list.split(';').any(|entry| !entry.trim().is_empty())
}

/// What the issues page reads: the record's title and its subscriptions, or `None` when
/// the OPAC does not show the record or it has no subscription (item 13).
fn read_issues(state: &AppState, id: InstanceId) -> Result<Option<Found>, ()> {
    let shown = state
        .inner
        .opac
        .catalog
        .instance(id)
        .map_err(drop)?
        .is_some_and(|instance| instance.is_public());
    let Some(ports) = Ports::of(state).filter(|_| shown) else {
        return Ok(None);
    };
    Ok(read(state, &ports, id)?.filter(|found| !found.subscriptions.is_empty()))
}

/// `GET /record/{id}/issues`: the summary of each subscription with its alert button,
/// then every issue by year (items 11 and 20). Koha: `opac-serial-issues.pl`, both views
/// on one page.
pub(crate) async fn issues_page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return not_found(&state);
    };
    let reader = Reader::of(&state, &headers);
    let signed_in = reader.signed_in();
    let reading = state.clone();
    let found = tokio::task::spawn_blocking(move || {
        let found = read_issues(&reading, id)?;
        Ok::<_, ()>(found.map(|found| {
            let offers = Offers::read(&reading, reader, subscriptions_of(&found));
            (found, offers)
        }))
    })
    .await;
    let (found, offers) = match found {
        Ok(Ok(Some(found))) => found,
        Ok(Ok(None)) => {
            return missing(&state, id, crate::opac_rules::Viewer::default(), |kept| {
                format!("/record/{kept}/issues")
            })
            .await;
        }
        _ => return unavailable(),
    };
    let t = &state.inner.i18n;
    let several = found.subscriptions.len() > 1;
    let back = format!("/record/{}/issues", id.0);
    let page = render(&OpacSerialIssues {
        t,
        title: found.title.clone(),
        record_url: format!("/record/{}", id.0),
        summaries: found
            .subscriptions
            .iter()
            .map(|read| summary(t, &found, read, offers.offer(&read.subscription, &back)))
            .collect(),
        years: years(t, &found, several),
        several,
    });
    // A patron's own buttons are never kept by a cache.
    if signed_in { no_store(page) } else { page }
}

/// "Subscription 3".
fn heading(t: &I18n, id: SubscriptionId) -> String {
    t.get_numbers(
        "instance-subscriptions-heading",
        &[("number", u64::try_from(id.0).unwrap_or(0))],
    )
}

/// A subscription in short: Koha's simplified view, which leaves out what is empty, and
/// its alert button.
fn summary(
    t: &I18n,
    found: &Found,
    read: &Read,
    alert: Option<elzevir_web_templates::AlertOffer>,
) -> OpacIssueSummary {
    let draft = &read.subscription.draft;
    let history = &read.history;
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
    if let Some(note) = &draft.terms.note {
        facts.push(fact("opac-serial-issues-note", note.clone()));
    }
    if let Some(start) = history.start {
        facts.push(fact("opac-serial-issues-started", shown(t, start)));
    }
    if let Some(end) = history.end {
        facts.push(fact("opac-serial-issues-ended", shown(t, end)));
    }
    for (key, list) in [
        ("opac-serial-issues-available", &history.lists.received),
        ("opac-serial-issues-unavailable", &history.lists.missing),
    ] {
        if listed(list) {
            facts.push(fact(key, list_text(t, list)));
        }
    }
    if let Some(note) = &history.public_note {
        facts.push(fact("opac-serial-issues-history-note", note.clone()));
    }
    OpacIssueSummary {
        heading: heading(t, read.subscription.id),
        library: found.codes.branch(draft.branch).to_owned(),
        facts,
        alert,
    }
}

/// Every dated issue by year, newest year first; `several` names each row's subscription.
fn years(t: &I18n, found: &Found, several: bool) -> Vec<OpacIssueYear> {
    let lists: Vec<(SubscriptionId, &[Issue])> = found
        .subscriptions
        .iter()
        .map(|read| (read.subscription.id, read.issues.as_slice()))
        .collect();
    issues_by_year(&lists)
        .into_iter()
        .map(|year| OpacIssueYear {
            year: year.year,
            rows: year
                .issues
                .into_iter()
                .filter_map(|(subscription, issue)| {
                    let read = found
                        .subscriptions
                        .iter()
                        .find(|read| read.subscription.id == subscription)?;
                    Some(row(t, found, read, issue, several))
                })
                .collect(),
        })
        .collect()
}

/// An issue of the full view, with what Koha's table shows of it.
fn row(t: &I18n, found: &Found, read: &Read, issue: &Issue, several: bool) -> OpacIssueRow {
    let subscription = &read.subscription;
    let draft = &subscription.draft;
    OpacIssueRow {
        date: issue
            .published_on
            .clone()
            .or_else(|| issue.published.map(|day| shown(t, day)))
            .unwrap_or_default(),
        library: found.codes.branch(draft.branch).to_owned(),
        place: draft
            .sublocation
            .map(|place| found.codes.location(place).to_owned())
            .unwrap_or_default(),
        note: issue.note.clone().unwrap_or_default(),
        // Koha shows the planned date as the date received of an arrived issue only.
        received: issue
            .planned
            .filter(|_| issue.state == IssueState::Arrived)
            .map(|day| shown(t, day))
            .unwrap_or_default(),
        number: issue_number(t, found.pattern_of(subscription), draft, issue),
        state: state_label(t, issue.state),
        state_class: state_class(issue.state),
        subscription: if several {
            heading(t, subscription.id)
        } else {
            String::new()
        },
    }
}
