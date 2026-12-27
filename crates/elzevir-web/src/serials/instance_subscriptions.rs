// SPDX-License-Identifier: GPL-3.0-or-later
//! The subscriptions of an Instance block: the count on the catalog screen and the dialog
//! it opens (docs/specs/serials/history-and-alerts.md, item 9).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::serial_issues::{Issue, SerialIssues};
use elzevir_app::serials::{Pattern, SerialSettings};
use elzevir_app::subscription_search::SubscriptionState;
use elzevir_app::subscription_views::latest_issues;
use elzevir_app::subscriptions::{Subscription, Subscriptions};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::serial::history::{History, IssueCount};
use elzevir_web_templates::{
    FamilyLine, I18n, InstanceSubscriptionView, InstanceSubscriptionsDialog, SubscriptionFact,
};

use super::issues::{issue_row, list_text};
use super::patterns::today;
use super::subscriptions::{LIST, sees_subscriptions, state_chip};
use crate::staff::current_session;
use crate::{AppState, render};

/// How many subscriptions each of `instances` has; none when the server keeps no
/// subscriptions or they cannot be read, so the page still draws.
pub(crate) fn page_counts(
    state: &AppState,
    instances: &[InstanceId],
) -> BTreeMap<InstanceId, usize> {
    let Some(subscriptions) = &state.subscriptions else {
        return BTreeMap::new();
    };
    // Unreadable subscriptions leave the blocks without their count, as unreadable hosts
    // leave them without "In:".
    subscriptions
        .subscription_counts(instances)
        .unwrap_or_default()
}

/// `line` with each Instance's subscription count.
pub(crate) fn with_counts(
    mut line: FamilyLine,
    counts: &BTreeMap<InstanceId, usize>,
) -> FamilyLine {
    for instance in line
        .works
        .iter_mut()
        .flat_map(|work| work.instances.iter_mut())
    {
        instance.subscriptions = counts
            .get(&InstanceId(instance.id))
            .copied()
            .unwrap_or_default();
    }
    line
}

/// A subscription with what the record views show of it.
pub(super) struct Read {
    pub(super) subscription: Subscription,
    pub(super) history: History,
    pub(super) issues: Vec<Issue>,
}

/// What the record views read of an Instance's subscriptions.
pub(super) struct Found {
    pub(super) title: String,
    pub(super) codes: CodeLists,
    pub(super) patterns: Vec<Pattern>,
    /// Oldest first.
    pub(super) subscriptions: Vec<Read>,
}

impl Found {
    /// The numbering pattern of `subscription`.
    pub(super) fn pattern_of(&self, subscription: &Subscription) -> Option<&Pattern> {
        self.patterns
            .iter()
            .find(|pattern| pattern.id == subscription.draft.pattern)
    }
}

/// The ports the record views read.
pub(super) struct Ports {
    subscriptions: Arc<dyn Subscriptions>,
    settings: Arc<dyn SerialSettings>,
    issues: Arc<dyn SerialIssues>,
}

impl Ports {
    /// The ports, when the server keeps subscriptions.
    pub(super) fn of(state: &AppState) -> Option<Self> {
        Some(Self {
            subscriptions: state.subscriptions.clone()?,
            settings: state.serials.clone()?,
            issues: state.serial_issues.clone()?,
        })
    }
}

/// The subscriptions of `instance` with their histories and issues; `Ok(None)` when the
/// Instance does not exist.
pub(super) fn read(
    state: &AppState,
    ports: &Ports,
    instance: InstanceId,
) -> Result<Option<Found>, ()> {
    let Some(heading) = ports.subscriptions.heading(instance).map_err(drop)? else {
        return Ok(None);
    };
    let mut subscriptions = Vec::new();
    for subscription in ports
        .subscriptions
        .subscriptions_of(instance)
        .map_err(drop)?
    {
        let Some(history) = ports
            .subscriptions
            .subscription_history(subscription.id)
            .map_err(drop)?
        else {
            // Deleted between the two reads.
            continue;
        };
        let issues = ports.issues.issues(subscription.id).map_err(drop)?;
        subscriptions.push(Read {
            subscription,
            history,
            issues,
        });
    }
    Ok(Some(Found {
        title: heading.title,
        codes: state.inner.opac.catalog.codes().map_err(drop)?,
        patterns: ports.settings.patterns().map_err(drop)?,
        subscriptions,
    }))
}

/// `GET /equipe/acervo/instancia/{id}/assinaturas`: the subscriptions dialog (item 9).
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    // The dialog reads the catalog, which every staff member may see, as Koha's
    // subscriptions tab of the record does.
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(ports) = Ports::of(&state) else {
        return (StatusCode::NOT_FOUND, "no subscriptions").into_response();
    };
    let reading = state.clone();
    let found = tokio::task::spawn_blocking(move || read(&reading, &ports, InstanceId(id))).await;
    let Ok(Ok(found)) = found else {
        return (StatusCode::SERVICE_UNAVAILABLE, "subscriptions unavailable").into_response();
    };
    let Some(found) = found else {
        return (StatusCode::NOT_FOUND, "no such record").into_response();
    };
    let t = &state.inner.i18n;
    let links = sees_subscriptions(&state, &session);
    let views = found
        .subscriptions
        .iter()
        .map(|read| view(&state, &found, read, links))
        .collect();
    render(&InstanceSubscriptionsDialog {
        t,
        title: found.title.clone(),
        subscriptions: views,
    })
}

/// One subscription of the dialog; `links` when the staff member may open its page.
fn view(state: &AppState, found: &Found, read: &Read, links: bool) -> InstanceSubscriptionView {
    let t = &state.inner.i18n;
    let subscription = &read.subscription;
    let draft = &subscription.draft;
    let pattern = found.pattern_of(subscription);
    // The subscription's own count, else the library's (`technical.serials.staff_issue_count`) (item 5).
    let count: IssueCount = state
        .technical()
        .staff_issue_count()
        .value
        .or_own(draft.history.staff_count);
    let status = SubscriptionState::of(subscription.closed, subscription.end_date, today(state));
    InstanceSubscriptionView {
        heading: t.get_numbers(
            "instance-subscriptions-heading",
            &[("number", u64::try_from(subscription.id.0).unwrap_or(0))],
        ),
        href: links.then(|| format!("{LIST}/{}", subscription.id.0)),
        state: t.get(&format!("subscriptions-state-{}", status.name())),
        state_class: state_chip(status),
        facts: facts(t, &found.codes, subscription, &read.history),
        latest: latest_issues(&read.issues, count)
            .into_iter()
            .map(|issue| issue_row(t, pattern, draft, issue))
            .collect(),
    }
}

/// Where its issues go, its notes and its missing list.
fn facts(
    t: &I18n,
    codes: &CodeLists,
    subscription: &Subscription,
    history: &History,
) -> Vec<SubscriptionFact> {
    let draft = &subscription.draft;
    let fact = |key: &str, value: String| SubscriptionFact {
        label: t.get(key),
        value,
        href: None,
    };
    let none = || t.get("subscription-page-none");
    let mut facts = vec![
        fact(
            "subscription-page-branch",
            codes.branch(draft.branch).to_owned(),
        ),
        fact(
            "subscription-page-sublocation",
            draft
                .sublocation
                .map_or_else(none, |id| codes.location(id).to_owned()),
        ),
        fact(
            "subscription-page-call-number",
            draft.terms.call_number.clone().unwrap_or_else(none),
        ),
    ];
    for (key, note) in [
        ("subscription-page-staff-note", &draft.terms.staff_note),
        ("subscription-history-staff-note", &history.staff_note),
    ] {
        if let Some(note) = note {
            facts.push(fact(key, note.clone()));
        }
    }
    facts.push(fact(
        "subscription-issues-missing",
        list_text(t, &history.lists.missing),
    ));
    facts
}
