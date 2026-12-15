// SPDX-License-Identifier: GPL-3.0-or-later
//! The routing slip of one issue (docs/specs/serials/routing-lists.md, items 11 to 13): a
//! page made for printing, with the patrons of the list in order, an empty "Date due"
//! column, the library's routing slip blocks and the list's note.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::serial_issues::Issue;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_web_templates::{I18n, SlipIssue, StaffRoutingSlip};
use serde::Deserialize;

use super::issues::{day, issue_number, read_issues};
use super::routing::{opened, routing_url};
use super::subscription_page::Read;
use crate::{AppState, render};

/// The slip's address of the subscription whose routing list page is `list`.
pub(super) fn slip_url(list: &str) -> String {
    format!("{list}/guia")
}

/// The issues a slip may be printed for: those arrived or missing, newest published first,
/// with those without a published date last (item 11).
///
/// Koha: `C4::Serials::GetLatestSerials` (`status IN (ARRIVED, MISSING_STATUSES)`,
/// `ORDER BY publisheddate DESC`).
fn slip_issues(issues: &[Issue]) -> Vec<&Issue> {
    let mut shown: Vec<&Issue> = issues
        .iter()
        .filter(|issue| matches!(issue.state, IssueState::Arrived | IssueState::Missing(_)))
        .collect();
    // `Option`'s order puts `None` first, so reversing it puts the undated last.
    shown.sort_by_key(|issue| std::cmp::Reverse(issue.published));
    shown
}

/// "number (published date)", as Koha's page names the issue.
fn issue_label(t: &I18n, found: &Read, issue: &Issue) -> String {
    let draft = &found.line.subscription.draft;
    let number = issue_number(t, found.pattern.as_ref(), draft, issue);
    format!("{number} ({})", day(t, issue.published))
}

/// The subscription's issues a slip may be printed for, or none when they cannot be
/// read, so the routing list page still shows.
pub(super) async fn slip_choices(state: &AppState, found: &Read) -> Vec<SlipIssue> {
    let Some(port) = state.serial_issues.clone() else {
        return Vec::new();
    };
    let Ok((issues, _)) = read_issues(&port, found.line.subscription.id).await else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    slip_issues(&issues)
        .into_iter()
        .map(|issue| SlipIssue {
            id: issue.id.0,
            label: issue_label(t, found, issue),
        })
        .collect()
}

/// The issue the slip is asked for.
#[derive(Deserialize)]
pub(crate) struct SlipParams {
    fasciculo: Option<String>,
}

/// `GET /equipe/periodicos/assinaturas/{id}/circulacao/guia?fasciculo={issue}` (item 12):
/// 404 for an issue that is not among those of item 11.
pub(crate) async fn slip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<SlipParams>,
) -> Response {
    let (_session, found, lists) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let subscription = found.line.subscription.id;
    let Some(wanted) = params
        .fasciculo
        .and_then(|text| text.trim().parse::<i64>().ok())
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(port) = state.serial_issues.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok((issues, _)) = read_issues(&port, subscription).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(issue) = slip_issues(&issues)
        .into_iter()
        .find(|issue| issue.id.0 == wanted)
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let read = Arc::clone(&lists);
    let Ok(Ok((list, Some(branch)))) = tokio::task::spawn_blocking(move || {
        Ok::<_, elzevir_app::routing_lists::RoutingListsError>((
            read.routing_list(subscription)?,
            read.slip_branch(subscription)?,
        ))
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let branch_name = found
        .codes
        .branches
        .iter()
        .find(|named| named.id == branch)
        .map(|named| named.name.clone())
        .unwrap_or_default();
    let blocks = crate::contents_shown::routing_slip_blocks(&state, branch).await;
    let body = render(&StaffRoutingSlip {
        t,
        heading: t.get_with("routing-slip-heading", "title", &found.line.title),
        back: routing_url(subscription),
        branch: branch_name,
        title: found.line.title.clone(),
        issue: issue_label(t, &found, issue),
        names: list
            .patrons
            .iter()
            .map(|patron| {
                format!("{} {}", patron.given_names, patron.surname)
                    .trim()
                    .to_owned()
            })
            .collect(),
        blocks,
        note: list.note,
    });
    (StatusCode::OK, body).into_response()
}

#[cfg(test)]
mod tests {
    use elzevir_app::serial_issues::IssueId;
    use elzevir_domain::serial::receiving::Missing;
    use jiff::civil::date;

    use super::*;

    fn issue(id: i64, state: IssueState, published: Option<jiff::civil::Date>) -> Issue {
        Issue {
            id: IssueId(id),
            state,
            planned: None,
            published,
            in_unit: elzevir_domain::serial::frequency::Count::ONE,
            values: [id, 0, 0],
            number: None,
            published_on: None,
            note: None,
            row_version: 1,
            items: 0,
        }
    }

    #[test]
    fn only_arrived_and_missing_issues_newest_published_first() {
        let issues = [
            issue(1, IssueState::Arrived, Some(date(2026, 1, 15))),
            issue(2, IssueState::Expected, Some(date(2026, 4, 15))),
            issue(
                3,
                IssueState::Missing(Missing::Lost),
                Some(date(2026, 3, 15)),
            ),
            issue(4, IssueState::Arrived, None),
            issue(5, IssueState::Late, Some(date(2026, 2, 15))),
            issue(6, IssueState::Arrived, Some(date(2026, 2, 1))),
        ];
        let ids: Vec<i64> = slip_issues(&issues).iter().map(|it| it.id.0).collect();
        assert_eq!(ids, [3, 6, 1, 4]);
    }
}
