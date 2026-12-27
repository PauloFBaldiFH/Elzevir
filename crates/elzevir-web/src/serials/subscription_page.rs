// SPDX-License-Identifier: GPL-3.0-or-later
//! A serial subscription's page: what it holds, its expected issue and its preview
//! (docs/specs/serials/subscriptions.md, item 24).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog::CodeLists;
use elzevir_app::serials::{Frequency, Pattern};
use elzevir_app::staff::Permission;
use elzevir_app::subscription_search::SubscriptionState;
use elzevir_app::subscriptions::{
    Subscription, SubscriptionCommand, SubscriptionId, SubscriptionLanguage, SubscriptionLine,
    SubscriptionRefusal, SubscriptionsError,
};
use elzevir_app::vendors::StoredVendor;
use elzevir_domain::serial::prediction::{ExpectedIssue, IssueDate, Length};
use elzevir_domain::serial::receiving::IssueState;
use elzevir_domain::serial::subscription::{PreviewIssue, PreviewStart, Terms};
use elzevir_web_templates::{I18n, StaffSubscription, SubscriptionFact, SubscriptionIssue};

use super::figures::Opened;
use super::frequencies::{frequency_name, rule_text};
use super::patterns::{pattern_name, today};
use super::subscriptions::{DELETED, LIST, Ports, number_of, open, state_chip};
use super::{history, issues, panel, relations, renewal, titles};
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};
use serde::Deserialize;

/// Issues of the preview the page shows (item 24.3).
const PREVIEW_ROWS: usize = 12;

/// What the page reads.
pub(super) struct Read {
    pub(super) line: SubscriptionLine,
    pub(super) codes: CodeLists,
    pub(super) frequency: Option<Frequency>,
    pub(super) pattern: Option<Pattern>,
    /// The vendor the subscription names, when the registry is there to read it.
    pub(super) vendor: Option<StoredVendor>,
}

/// The subscription `id` with the names it needs; `Ok(None)` when it does not exist.
pub(super) async fn read(
    state: &AppState,
    ports: Ports,
    id: SubscriptionId,
) -> Result<Option<Read>, ()> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let vendors = state.vendors.clone();
    let read = tokio::task::spawn_blocking(move || {
        let Some(line) = ports
            .subscriptions
            .lines(&[id])
            .map_err(drop)?
            .into_iter()
            .next()
        else {
            return Ok(None);
        };
        let draft = &line.subscription.draft;
        let frequency = ports
            .settings
            .frequencies()
            .map_err(drop)?
            .into_iter()
            .find(|frequency| frequency.id == draft.frequency);
        let pattern = ports
            .settings
            .patterns()
            .map_err(drop)?
            .into_iter()
            .find(|pattern| pattern.id == draft.pattern);
        let vendor = match (draft.vendor, vendors) {
            (Some(id), Some(vendors)) => vendors.vendor(id).map_err(drop)?,
            _ => None,
        };
        Ok(Some(Read {
            codes: catalog.codes().map_err(drop)?,
            line,
            frequency,
            pattern,
            vendor,
        }))
    });
    read.await.map_err(drop)?
}

fn fact(t: &I18n, key: &str, value: String) -> SubscriptionFact {
    SubscriptionFact {
        label: t.get(key),
        value,
        href: None,
    }
}

/// The vendor's name, marked when inactive and linked for staff who keep the vendors
/// (docs/specs/acquisitions/vendors.md, item 11).
fn vendor_fact(t: &I18n, vendor: Option<&StoredVendor>, links: bool) -> SubscriptionFact {
    let Some(stored) = vendor else {
        return fact(
            t,
            "subscription-page-vendor",
            t.get("subscription-page-none"),
        );
    };
    let name = &stored.vendor.name;
    let value = if stored.vendor.active {
        name.clone()
    } else {
        t.get_texts("subscription-page-vendor-inactive", &[("name", name)])
    };
    SubscriptionFact {
        href: links.then(|| crate::vendors::page_of(stored.id)),
        ..fact(t, "subscription-page-vendor", value)
    }
}

/// A name, or "none" when the row is not set.
fn or_none(t: &I18n, name: Option<&str>) -> String {
    name.filter(|name| !name.is_empty())
        .map_or_else(|| t.get("subscription-page-none"), str::to_owned)
}

/// Where issues go (item 24.2), with the vendor they come from; `links` when the staff
/// member keeps the vendors.
fn delivery(t: &I18n, read: &Read, links: bool) -> Vec<SubscriptionFact> {
    let draft = &read.line.subscription.draft;
    vec![
        vendor_fact(t, read.vendor.as_ref(), links),
        fact(
            t,
            "subscription-page-branch",
            read.codes.branch(draft.branch).to_owned(),
        ),
        fact(
            t,
            "subscription-page-sublocation",
            or_none(t, draft.sublocation.map(|id| read.codes.location(id))),
        ),
        fact(
            t,
            "subscription-page-collection",
            or_none(t, draft.collection.map(|id| read.codes.collection(id))),
        ),
        fact(
            t,
            "subscription-page-adds-items",
            t.get(if draft.adds_items {
                "subscription-page-adds-items-yes"
            } else {
                "subscription-page-adds-items-no"
            }),
        ),
        fact(
            t,
            "subscription-page-item-policy",
            or_none(t, draft.item_policy.map(|id| read.codes.policy(id))),
        ),
        fact(
            t,
            "subscription-page-previous-policy",
            draft.previous_policy.map_or_else(
                || t.get("subscription-form-previous-policy-same"),
                |id| read.codes.policy(id).to_owned(),
            ),
        ),
        fact(
            t,
            "subscription-page-call-number",
            or_none(t, draft.terms.call_number.as_deref()),
        ),
    ]
}

fn count(value: impl Into<u64>) -> [(&'static str, u64); 1] {
    [("count", value.into())]
}

pub(super) fn length_text(t: &I18n, length: Option<Length>) -> String {
    match length {
        Some(Length::Issues(issues)) => {
            t.get_numbers("subscription-page-length-issues", &count(issues.get()))
        }
        Some(Length::Weeks(weeks)) => {
            t.get_numbers("subscription-page-length-weeks", &count(weeks.get()))
        }
        Some(Length::Months(months)) => {
            t.get_numbers("subscription-page-length-months", &count(months.get()))
        }
        None => t.get("subscription-page-length-none"),
    }
}

pub(super) fn end_text(t: &I18n, subscription: &Subscription) -> String {
    match (subscription.end_date, subscription.draft.terms.typed_end) {
        (None, _) => t.get("subscriptions-no-end"),
        (Some(end), Some(_)) => shown(t, end),
        (Some(end), None) => t.get_with("subscription-page-end-computed", "date", &shown(t, end)),
    }
}

fn irregular_text(t: &I18n, terms: &Terms) -> String {
    if terms.irregular.is_empty() {
        return t.get("subscription-page-none");
    }
    let positions = terms
        .irregular
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    if terms.skip_numbers {
        t.get_with("subscription-page-irregular-skip", "positions", &positions)
    } else {
        positions
    }
}

fn language_text(t: &I18n, language: Option<SubscriptionLanguage>) -> String {
    t.get(match language {
        None => "subscription-page-language-library",
        Some(SubscriptionLanguage::English) => "subscription-page-language-en",
        Some(SubscriptionLanguage::Portuguese) => "subscription-page-language-pt-BR",
    })
}

/// How issues are predicted (item 24.2).
fn prediction(t: &I18n, read: &Read) -> Vec<SubscriptionFact> {
    let subscription = &read.line.subscription;
    let terms = &subscription.draft.terms;
    // A factory frequency's name already says its rule; a library's own name may not.
    let frequency = read
        .frequency
        .as_ref()
        .map_or_else(String::new, |frequency| {
            let name = frequency_name(t, frequency);
            if frequency.name.is_some() {
                format!("{name} ({})", rule_text(t, frequency.rule))
            } else {
                name
            }
        });
    vec![
        fact(t, "subscription-page-frequency", frequency),
        fact(
            t,
            "subscription-page-pattern",
            read.pattern
                .as_ref()
                .map(|pattern| pattern_name(t, pattern))
                .unwrap_or_default(),
        ),
        fact(
            t,
            "subscription-page-language",
            language_text(t, subscription.draft.language),
        ),
        fact(
            t,
            "subscription-page-first-issue",
            shown(t, terms.first_issue),
        ),
        fact(t, "subscription-page-start", shown(t, terms.start)),
        fact(t, "subscription-page-length", length_text(t, terms.length)),
        fact(t, "subscription-page-end", end_text(t, subscription)),
        fact(
            t,
            "subscription-page-renewed",
            subscription.renewed_on.map_or_else(
                || t.get("subscription-page-never-renewed"),
                |day| shown(t, day),
            ),
        ),
        fact(
            t,
            "subscription-page-grace",
            t.get_numbers("subscription-page-grace-days", &count(terms.grace_days)),
        ),
        fact(t, "subscription-page-irregular", irregular_text(t, terms)),
    ]
}

/// The notes written (item 24.2).
fn notes(t: &I18n, terms: &Terms) -> Vec<SubscriptionFact> {
    [
        ("subscription-page-note", &terms.note),
        ("subscription-page-staff-note", &terms.staff_note),
    ]
    .into_iter()
    .filter_map(|(key, note)| note.clone().map(|note| fact(t, key, note)))
    .collect()
}

/// The preview's first issues from the expected issue on, and how many more there are
/// (item 24.3); `passed` counts the subscription's issues other than the expected one.
fn preview(t: &I18n, read: &Read, passed: usize) -> (Vec<SubscriptionIssue>, Option<String>) {
    let subscription = &read.line.subscription;
    let (Some(frequency), Some(pattern), Some(expected)) =
        (&read.frequency, &read.pattern, subscription.expected)
    else {
        return (Vec::new(), None);
    };
    let draft = &subscription.draft;
    let terms = &draft.terms;
    let from = ExpectedIssue {
        date: IssueDate {
            published: expected.planned.unwrap_or(terms.first_issue),
            in_unit: expected.in_unit,
        },
        values: expected.values,
        inner: terms.inner,
    };
    // An undated expected issue has no position of its own: it follows the ones passed.
    let after_passed = i64::try_from(passed).unwrap_or(i64::MAX).saturating_add(1);
    let start = match expected.planned {
        Some(planned) => PreviewStart::Dated(
            terms
                .schedule(frequency.rule)
                .position(planned, expected.in_unit)
                .unwrap_or(after_passed),
        ),
        None => PreviewStart::Undated(after_passed),
    };
    let issues = terms.preview_from(frequency.rule, &pattern.pattern, from, start);
    let more = issues.len().saturating_sub(PREVIEW_ROWS);
    let shown_issues = issues
        .into_iter()
        .take(PREVIEW_ROWS)
        .map(|issue: PreviewIssue| SubscriptionIssue {
            position: issue.position,
            number: number_of(
                t,
                Some(pattern),
                draft.language,
                issue.values,
                issue.published.unwrap_or(draft.terms.first_issue),
            ),
            date: issue
                .published
                .map_or_else(|| t.get("subscriptions-no-date"), |day| shown(t, day)),
            irregular: issue.irregular,
        })
        .collect();
    let more = (more > 0).then(|| {
        t.get_numbers(
            "subscription-page-more",
            &count(u64::try_from(more).unwrap_or(u64::MAX)),
        )
    });
    (shown_issues, more)
}

/// The page's query string.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    /// What the last change did: renewed, closed or reopened (renewal-and-expiry.md,
    /// item 15).
    feito: Option<String>,
}

/// `GET /equipe/periodicos/assinaturas/{id}` (item 24).
pub(crate) async fn page(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let done = renewal::done_text(&state.inner.i18n, params.feito.as_deref());
    shown_page(&state, &session, ports, id, (None, done)).await
}

/// The page of subscription `id` with why a change was refused, for staff who may see
/// it (renewal-and-expiry.md, item 15).
pub(super) async fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    id: SubscriptionId,
    message: String,
) -> Response {
    let Some(ports) = super::subscriptions::ports(state) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    shown_page(state, session, ports, id, (Some(message), None)).await
}

/// How many issues the page calls its latest: the subscription's `own` count, else
/// the library's (`technical.serials.staff_issue_count`) (receiving.md, item 27; history-and-alerts.md, item 5).
fn latest_count(state: &AppState, own: Option<u8>) -> usize {
    usize::from(
        state
            .technical()
            .staff_issue_count()
            .value
            .or_own(own)
            .get(),
    )
}

/// The page of subscription `id`, with why a change was refused and what the last one
/// did, if anything.
async fn shown_page(
    state: &AppState,
    session: &ActiveSession,
    ports: Ports,
    id: SubscriptionId,
    (refused, done): (Option<String>, Option<String>),
) -> Response {
    let issues_port = Arc::clone(&ports.issues);
    let subscriptions = Arc::clone(&ports.subscriptions);
    let found = match read(state, ports, id).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(()) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let Ok((all_issues, _)) = issues::read_issues(&issues_port, id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Ok(Some(history)) = history::read_history(&subscriptions, id).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let settings = found.line.subscription.draft.history;
    let latest_count = latest_count(state, settings.staff_count);
    let latest = all_issues.get(..latest_count).unwrap_or(&all_issues);
    let issue_count = u64::try_from(all_issues.len()).unwrap_or(u64::MAX);
    let subscription = &found.line.subscription;
    let titles = titles::read(state, session, subscription).await;
    let shown = (all_issues.as_slice(), latest_count);
    let Ok(relations) = relations::drawn(state, &issues_port, &found, shown, today(state)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let status = SubscriptionState::of(subscription.closed, subscription.end_date, today(state));
    let passed = all_issues
        .iter()
        .filter(|issue| issue.state != IssueState::Expected)
        .count();
    let (issues, more) = preview(t, &found, passed);
    let alerts = super::staff_alerts::subscription_block(state, session, subscription).await;
    let routing = super::routing::subscription_link(state, session, id).await;
    let opened = Opened::read(state, session, subscription, &found.line.title).await;
    let cost = crate::subscription_order_lines::cost(state, session, id, &opened).await;
    let panel = panel::drawn(state, session, &found, &all_issues, &opened, today(state));
    let code = if refused.is_some() {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let body = render(&StaffSubscription {
        t,
        csrf: &session.csrf,
        delete: session
            .identity
            .can(Permission::DeleteSubscriptions)
            .then(|| {
                (
                    format!("{LIST}/{}/apagar", subscription.id.0),
                    subscription.row_version,
                )
            }),
        refused,
        trail: format!("{LIST}/{}/alteracoes", subscription.id.0),
        edit_url: session
            .identity
            .can(Permission::EditSubscriptions)
            .then(|| format!("{LIST}/{}/editar", subscription.id.0)),
        copy_url: session
            .identity
            .can(Permission::CreateSubscriptions)
            .then(|| format!("{LIST}/nova?copiar={}", subscription.id.0)),
        title: found.line.title.clone(),
        issn: found.line.issns.join(", "),
        successor: titles.successor,
        title_history: titles.history,
        state: t.get(&format!("subscriptions-state-{}", status.name())),
        state_class: state_chip(status),
        panel,
        delivery: delivery(t, &found, session.identity.can(Permission::Vendors)),
        prediction: prediction(t, &found),
        notes: notes(t, &subscription.draft.terms),
        issues,
        more,
        latest: issues::rows(t, &found, latest),
        issues_url: issues::issues_url(id),
        relations,
        receive_url: issues::receive_link(session, &found, id),
        all_issues: t.get_numbers("subscription-page-all-issues", &count(issue_count)),
        history: history::facts(t, &history, settings.manual),
        history_url: session
            .identity
            .can(Permission::EditSubscriptions)
            .then(|| history::history_url(id)),
        alerts,
        done,
        renew_url: renewal::renew_link(session, subscription),
        close: renewal::close_button(session, subscription),
        routing,
        cost,
    });
    (code, body).into_response()
}

/// The fields of the delete button.
#[derive(Deserialize)]
pub(crate) struct DeleteFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
}

/// The message of a refused delete, with the count of issues it is about.
fn refusal_text(t: &I18n, refusal: SubscriptionRefusal) -> String {
    match refusal {
        SubscriptionRefusal::HasIssues { issues } => t.get_numbers(
            refusal.message_key(),
            &[("issues", u64::try_from(issues).unwrap_or(u64::MAX))],
        ),
        other => t.get(other.message_key()),
    }
}

/// `POST /equipe/periodicos/assinaturas/{id}/apagar`: deletes a subscription with only
/// its expected issue, or tells why not (items 16 and 24).
pub(crate) async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<DeleteFields>,
) -> Response {
    let (session, ports) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !session.identity.can(Permission::DeleteSubscriptions)
        || !tokens_match(&session.csrf, &fields.csrf)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Ok(id) = id.parse().map(SubscriptionId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let subscriptions = Arc::clone(&ports.subscriptions);
    let actor = session.identity.id;
    let command = SubscriptionCommand::Delete {
        id,
        row_version: fields.row_version,
    };
    match tokio::task::spawn_blocking(move || subscriptions.change(actor, command)).await {
        Ok(Ok(_)) => Redirect::to(&format!("{LIST}?feito={DELETED}")).into_response(),
        Ok(Err(SubscriptionsError::Refused(SubscriptionRefusal::Unknown))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(SubscriptionsError::Refused(refusal))) => {
            let message = refusal_text(&state.inner.i18n, refusal);
            shown_page(&state, &session, ports, id, (Some(message), None)).await
        }
        Ok(Err(SubscriptionsError::Busy)) => {
            (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
