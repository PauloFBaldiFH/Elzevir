// SPDX-License-Identifier: GPL-3.0-or-later
//! The routing slip of one issue (docs/specs/serials/routing-lists.md, items 11 to 13): a
//! page made for printing, with the patrons of the list in order, an empty "Date due"
//! column, the library's routing slip blocks and the list's note.

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::routing_lists::{
    RoutingChange, RoutingListCommand, RoutingListRefusal, RoutingListsError,
};
use elzevir_app::serial_issues::Issue;
use elzevir_domain::serial::receiving::IssueState;
use elzevir_web_templates::{I18n, SlipIssue, StaffRoutingSlip};
use serde::Deserialize;

use super::issues::{day, issue_number, read_issues};
use super::routing::{opened, refused_page, routing_url};
use super::subscription_page::Read;
use crate::circulation::now;
use crate::patron_sight::Elsewhere;
use crate::security::tokens_match;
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

/// The issue the slip is asked for, and what printing it did to the holds.
#[derive(Deserialize)]
pub(crate) struct SlipParams {
    fasciculo: Option<String>,
    /// Holds placed.
    reservas: Option<usize>,
    /// Holds moved.
    movidas: Option<usize>,
    /// Holds left as they were.
    mantidas: Option<usize>,
}

/// The issue of `fasciculo` among those a slip may be printed for, or the answer that
/// ends the request (item 11).
async fn chosen_issue(
    state: &AppState,
    found: &Read,
    fasciculo: Option<&str>,
) -> Result<Issue, Box<Response>> {
    let not_found = || Box::new(StatusCode::NOT_FOUND.into_response());
    let wanted = fasciculo
        .and_then(|text| text.trim().parse::<i64>().ok())
        .ok_or_else(not_found)?;
    let port = state.serial_issues.clone().ok_or_else(not_found)?;
    let Ok((issues, _)) = read_issues(&port, found.line.subscription.id).await else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    slip_issues(&issues)
        .into_iter()
        .find(|issue| issue.id.0 == wanted)
        .cloned()
        .ok_or_else(not_found)
}

/// The slip's form when printing places holds (item 15).
#[derive(Deserialize)]
pub(crate) struct PrintFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    fasciculo: String,
}

/// `POST /equipe/periodicos/assinaturas/{id}/circulacao/guia`, while
/// `[serials] routing_adds_holds` is on: places the holds in the list's order, then shows
/// the slip with what it did (items 14 to 16).
pub(crate) async fn print_with_holds(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Form(fields): Form<PrintFields>,
) -> Response {
    let (session, found, lists) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !state.inner.config.routing_adds_holds {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let issue = match chosen_issue(&state, &found, Some(&fields.fasciculo)).await {
        Ok(issue) => issue,
        Err(response) => return *response,
    };
    let subscription = found.line.subscription.id;
    let command = RoutingListCommand {
        subscription,
        row_version: fields.row_version,
        change: RoutingChange::PlaceHolds { at: now(&state) },
    };
    let actor = session.identity.id;
    let port = Arc::clone(&lists);
    match tokio::task::spawn_blocking(move || port.change_routing_list(actor, command)).await {
        Ok(Ok(output)) => {
            let done = output.holds;
            let page = format!(
                "{}?fasciculo={}&reservas={}&movidas={}&mantidas={}",
                slip_url(&routing_url(subscription)),
                issue.id.0,
                done.placed,
                done.moved,
                done.left
            );
            Redirect::to(&page).into_response()
        }
        Ok(Err(RoutingListsError::Refused(RoutingListRefusal::UnknownSubscription(_)))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        // The list changed since the page was read: the page shows it as it is now.
        Ok(Err(RoutingListsError::Refused(refusal))) => {
            refused_page(&state, &session, &found, &lists, refusal).await
        }
        Ok(Err(RoutingListsError::Busy)) => {
            (StatusCode::SERVICE_UNAVAILABLE, "busy").into_response()
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What printing did to the holds, from the slip's address.
fn holds_done(t: &I18n, params: &SlipParams) -> Option<String> {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    Some(t.get_numbers(
        "routing-slip-holds-done",
        &[
            ("placed", number(params.reservas?)),
            ("moved", number(params.movidas.unwrap_or(0))),
            ("left", number(params.mantidas.unwrap_or(0))),
        ],
    ))
}

/// `GET /equipe/periodicos/assinaturas/{id}/circulacao/guia?fasciculo={issue}` (item 12):
/// 404 for an issue that is not among those of item 11.
pub(crate) async fn slip(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(params): Query<SlipParams>,
) -> Response {
    let (session, found, lists) = match opened(&state, &headers, &id).await {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let subscription = found.line.subscription.id;
    let issue = match chosen_issue(&state, &found, params.fasciculo.as_deref()).await {
        Ok(issue) => issue,
        Err(response) => return *response,
    };
    let read = Arc::clone(&lists);
    let Ok(Ok((list, Some(branch)))) = tokio::task::spawn_blocking(move || {
        Ok::<_, RoutingListsError>((
            read.routing_list(subscription)?,
            read.slip_branch(subscription)?,
        ))
    })
    .await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let named = list.patrons.iter().map(|patron| patron.patron).collect();
    let elsewhere = match Elsewhere::among(&state, &session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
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
        issue: issue_label(t, &found, &issue),
        names: list
            .patrons
            .iter()
            .map(|patron| {
                let name = format!("{} {}", patron.given_names, patron.surname);
                (elsewhere.words(patron.patron))
                    .map_or_else(|| name.trim().to_owned(), str::to_owned)
            })
            .collect(),
        blocks,
        note: list.note,
        done: holds_done(t, &params),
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
