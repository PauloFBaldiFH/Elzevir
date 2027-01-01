// SPDX-License-Identifier: GPL-3.0-or-later
//! The Works dialog of an agent or a subject (docs/specs/catalog/authorities.md, items 28
//! to 32): which Works name it, each a link to its family, and a catalog search for the
//! rest.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkingKind};
use elzevir_app::authority_works::AuthorityWork;
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::{AgentId, SubjectId};
use elzevir_web_templates::{AuthorityWorkView, AuthorityWorksDialog};

use crate::authority_unlink::{edition, how};
use crate::editing::family_page;
use crate::icons::{agent_icon, subject_icon};
use crate::staff::current_session;
use crate::{AppState, I18n, render};

/// `GET /equipe/acervo/autoridade/{id}/obras` (item 28).
pub(crate) async fn agent_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    dialog(state, &headers, LinkedAuthority::Agent(AgentId(id))).await
}

/// `GET /equipe/acervo/assunto/{id}/obras` (item 28).
pub(crate) async fn subject_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    dialog(state, &headers, LinkedAuthority::Subject(SubjectId(id))).await
}

/// Where an authority's Works dialog is read.
pub(crate) fn works_endpoint(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/obras", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/obras", id.0),
    }
}

async fn dialog(state: AppState, headers: &HeaderMap, authority: LinkedAuthority) -> Response {
    // The dialog only reads the catalog, which every staff member may see.
    if current_session(&state, headers).is_none() {
        return Redirect::to("/equipe/login").into_response();
    }
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    let read = tokio::task::spawn_blocking(move || reader.works_of(authority)).await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(read) = read else {
        return (StatusCode::NOT_FOUND, "no such authority").into_response();
    };
    let t = &state.inner.i18n;
    let (icon, kind_key) = match read.kind {
        UnlinkingKind::Agent(kind) => (agent_icon(kind), "staff-badge-agent"),
        UnlinkingKind::Subject(kind) => (subject_icon(kind), "staff-badge-subject"),
    };
    let subject = matches!(authority, LinkedAuthority::Subject(_));
    let search = crate::authority_impact::catalog_of(authority, &read.heading);
    render(&AuthorityWorksDialog {
        t,
        icon,
        kind_key,
        total: u64::try_from(read.total).unwrap_or(u64::MAX),
        works: read
            .works
            .into_iter()
            .map(|work| view(t, subject, work))
            .collect(),
        heading: read.heading,
        search,
    })
}

fn view(t: &I18n, subject: bool, work: AuthorityWork) -> AuthorityWorkView {
    let family = family_page(
        work.hub
            .map_or(FamilyHead::Work(work.work.work), FamilyHead::Hub),
    );
    AuthorityWorkView {
        how: (subject || work.work.named).then(|| how(t, subject, &work.work)),
        editions: work
            .work
            .editions
            .into_iter()
            .map(|it| edition(t, it))
            .collect(),
        family,
        date: work.date,
        instances: u64::try_from(work.work.instances).unwrap_or(u64::MAX),
        title: work.work.title,
    }
}
