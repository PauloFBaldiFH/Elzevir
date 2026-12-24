// SPDX-License-Identifier: GPL-3.0-or-later
//! The plan of linking catalog headings to authority records, and its confirmation
//! (docs/specs/catalog/authority-merge.md, item 33).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_linking::{LinkPlan, MAX_LINKS};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::catalog::CatalogRefusal;
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{AmbiguousView, AuthorityLinkingPage, I18n, LinkView, UnusedNotice};
use serde::Deserialize;

use crate::new_record::refused;
use crate::security::tokens_match;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page's path.
const PATH: &str = "/equipe/acervo/autoridades/ligar";

/// Links shown on the page; the rest are counted.
const SHOWN_LINKS: usize = 200;

/// How many headings the confirmation that led here linked.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    #[serde(default)]
    ligadas: Option<u64>,
}

/// The confirmation.
#[derive(Debug, Deserialize)]
pub(crate) struct ConfirmForm {
    csrf: String,
    /// The stamp of the plan shown.
    stamp: String,
}

const fn icon(authority: LinkedAuthority) -> &'static str {
    match authority {
        LinkedAuthority::Agent(_) => "agent-person",
        LinkedAuthority::Subject(_) => "subject-topic",
    }
}

fn number(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The page for `found`, with `notice` above it.
fn page(t: &I18n, csrf: &str, found: &LinkPlan, notice: Option<UnusedNotice>) -> Response {
    let summary = t.get_numbers(
        "authority-linking-summary",
        &[
            ("records", number(found.records)),
            ("links", number(found.links.len())),
            ("ambiguous", number(found.ambiguous.len())),
            ("unmatched", number(found.unmatched)),
        ],
    );
    let links = found
        .links
        .iter()
        .take(SHOWN_LINKS)
        .map(|planned| LinkView {
            icon: icon(planned.link.from),
            from: planned.from_heading.clone(),
            into: planned.into_heading.clone(),
            works: t.get_numbers("merge-works", &[("count", planned.works)]),
        })
        .collect();
    let ambiguous = found
        .ambiguous
        .iter()
        .map(|heading| AmbiguousView {
            icon: icon(heading.authority),
            heading: heading.heading.clone(),
            records: heading
                .records
                .iter()
                .map(|(_, record)| record.as_str())
                .collect::<Vec<_>>()
                .join(" · "),
        })
        .collect();
    render(&AuthorityLinkingPage {
        t,
        csrf,
        summary,
        links,
        hidden: found.links.len().saturating_sub(SHOWN_LINKS),
        ambiguous,
        stamp: (!found.links.is_empty()).then(|| found.stamp()),
        confirm: t.get_numbers(
            "authority-linking-confirm",
            &[("count", number(found.links.len().min(MAX_LINKS)))],
        ),
        notice,
    })
}

async fn read(state: &AppState) -> Option<LinkPlan> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    match tokio::task::spawn_blocking(move || reader.link_plan()).await {
        Ok(Ok(found)) => Some(found),
        _ => None,
    }
}

/// How many headings the list links as it opens, for the Authorities hub page (interface
/// §22 item 19); `None` when the catalog cannot be read. The ambiguous ones are not
/// counted: no command of this list settles them.
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    read(state).await.map(|found| number(found.links.len()))
}

/// `GET /equipe/acervo/autoridades/ligar` (item 33).
pub(crate) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    let Some(found) = read(&state).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let notice = query.ligadas.filter(|count| *count > 0).map(|count| {
        UnusedNotice::Done(t.get_numbers("authority-linking-done", &[("count", count)]))
    });
    page(t, &session.csrf, &found, notice)
}

/// The plan again with why nothing was linked, and its status.
fn again(t: &I18n, csrf: &str, found: &LinkPlan, status: StatusCode, text: String) -> Response {
    let mut response = page(t, csrf, found, Some(UnusedNotice::Refused(text)));
    *response.status_mut() = status;
    response
}

/// `POST /equipe/acervo/autoridades/ligar`: confirms the plan shown (items 32 and 33).
pub(crate) async fn confirm(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ConfirmForm>,
) -> Response {
    let Some(session) = current_session(&state, &headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) || !session.identity.can(Permission::Cataloguing) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(found) = read(&state).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    let changed = || t.get("authority-linking-changed");
    let Some(linking) = found.command().filter(|_| found.stamp() == form.stamp) else {
        return again(t, &session.csrf, &found, StatusCode::CONFLICT, changed());
    };
    let count = linking.links.len();
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::LinkToRecords(Box::new(linking));
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(_)) => Redirect::to(&format!("{PATH}?ligadas={count}")).into_response(),
        // The plan was read just now, so a refusal means the catalog changed in between.
        Ok(Err(EditFailed::Refused(
            CatalogRefusal::Stale { .. }
            | CatalogRefusal::UnknownAgent(_)
            | CatalogRefusal::UnknownSubject(_)
            | CatalogRefusal::LinkTargetChanged(_),
        ))) => match read(&state).await {
            Some(fresh) => again(t, &session.csrf, &fresh, StatusCode::CONFLICT, changed()),
            None => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        Ok(Err(EditFailed::Refused(other))) => again(
            t,
            &session.csrf,
            &found,
            StatusCode::UNPROCESSABLE_ENTITY,
            other.to_string(),
        ),
        Ok(Err(EditFailed::Busy)) => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(axum::http::header::RETRY_AFTER, "1")],
        )
            .into_response(),
        Ok(Err(EditFailed::Unavailable(_))) | Err(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
