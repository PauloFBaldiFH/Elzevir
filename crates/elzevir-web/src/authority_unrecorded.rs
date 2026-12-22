// SPDX-License-Identifier: GPL-3.0-or-later
//! The list of headings that no authority record names, with their Works and the merge
//! (docs/specs/catalog/authority-merge.md, items 50 to 54).

use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unrecorded::UnrecordedHeading;
use elzevir_domain::catalog::{AgentKind, SubjectKind};
use elzevir_web_templates::{I18n, UnrecordedHeadingView, UnrecordedHeadingsPage};
use serde::Deserialize;

use crate::icons::{agent_icon, subject_icon};
use crate::new_record::refused;
use crate::staff::current_session;
use crate::{AppState, render};

/// The page asked for.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
}

/// How many headings the list holds, for the Authorities hub page (interface §22 item 19);
/// `None` when the catalog cannot be read.
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    tokio::task::spawn_blocking(move || reader.unrecorded_count())
        .await
        .ok()?
        .ok()
        .map(|count| count.headings)
}

fn view(t: &I18n, row: UnrecordedHeading) -> UnrecordedHeadingView {
    let (icon, class) = match row.authority {
        LinkedAuthority::Agent(_) => (
            AgentKind::from_code(row.kind).map_or("agent-person", agent_icon),
            t.get("staff-badge-agent"),
        ),
        LinkedAuthority::Subject(_) => (
            SubjectKind::from_code(row.kind).map_or("subject-topic", subject_icon),
            t.get("staff-badge-subject"),
        ),
    };
    UnrecordedHeadingView {
        icon,
        heading: row.heading,
        detail: [Some(class), row.source]
            .into_iter()
            .flatten()
            .chain([t.get_numbers("merge-works", &[("count", row.works)])])
            .collect::<Vec<_>>()
            .join(" · "),
        works: crate::authority_works::works_endpoint(row.authority),
        merge: crate::authority_merge::endpoint(row.authority),
    }
}

/// `GET /equipe/acervo/autoridades/sem-registro?pagina=N` (item 51).
pub(crate) async fn list(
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
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    let read = tokio::task::spawn_blocking(move || {
        let count = reader.unrecorded_count()?;
        // A page past the end shows the last one that has rows.
        let page = query.pagina.unwrap_or(1).clamp(1, count.pages());
        let rows = if count.headings == 0 {
            Vec::new()
        } else {
            reader.unrecorded(page)?
        };
        Ok::<_, elzevir_app::catalog::CatalogReadError>((count, page, rows))
    });
    let Ok(Ok((count, page, rows))) = read.await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    render(&UnrecordedHeadingsPage {
        t,
        csrf: &session.csrf,
        has_records: count.records > 0,
        rows: rows.into_iter().map(|row| view(t, row)).collect(),
        page,
        pages: count.pages(),
        total: count.headings,
    })
}
