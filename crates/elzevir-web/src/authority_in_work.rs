// SPDX-License-Identifier: GPL-3.0-or-later
//! Correcting a name in one Work only, from the authority's block
//! (docs/specs/catalog/authorities.md, items 49 to 54).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_in_work::name_in_work;
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedWork, UnlinkingKind, work_list};
use elzevir_app::editing::Edit;
use elzevir_domain::catalog::{AgentId, SubjectId, WorkId};
use elzevir_web_templates::NameInWorkDialog;
use serde::Deserialize;

use crate::authority_unlink::view;
use crate::editing::{apply, authorize, invalid};
use crate::icons::{agent_icon, subject_icon};
use crate::new_record::refused;
use crate::{AppState, render};

/// The family's Works, `?obras=1,2,3`, and the name typed in the block, if any.
#[derive(Debug, Deserialize)]
pub(crate) struct Asked {
    #[serde(default)]
    obras: String,
    #[serde(default)]
    nome: String,
}

/// The command, as the dialog sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct NameBody {
    work: i64,
    version: i64,
    heading: String,
}

/// `GET /equipe/acervo/autoridade/{id}/so-esta-obra?obras=…&nome=…` (item 49).
pub(crate) async fn agent_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    dialog(state, &headers, LinkedAuthority::Agent(AgentId(id)), &asked).await
}

/// `GET /equipe/acervo/assunto/{id}/so-esta-obra?obras=…&nome=…` (item 49).
pub(crate) async fn subject_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    dialog(
        state,
        &headers,
        LinkedAuthority::Subject(SubjectId(id)),
        &asked,
    )
    .await
}

/// `POST /equipe/acervo/autoridade/{id}/so-esta-obra` (item 51).
pub(crate) async fn name_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<NameBody>,
) -> Response {
    name(state, &headers, LinkedAuthority::Agent(AgentId(id)), &body).await
}

/// `POST /equipe/acervo/assunto/{id}/so-esta-obra` (item 51).
pub(crate) async fn name_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<NameBody>,
) -> Response {
    name(
        state,
        &headers,
        LinkedAuthority::Subject(SubjectId(id)),
        &body,
    )
    .await
}

async fn dialog(
    state: AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    asked: &Asked,
) -> Response {
    if let Some(refused) = refused(&state, headers) {
        return refused;
    }
    let works = work_list(&asked.obras);
    let reader = Arc::clone(&state.inner.staff_ports.authorities);
    let read = tokio::task::spawn_blocking(move || reader.unlinking(authority, &works)).await;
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
    let (path, id, subject) = match authority {
        LinkedAuthority::Agent(id) => ("autoridade", id.0, false),
        LinkedAuthority::Subject(id) => ("assunto", id.0, true),
    };
    let typed = asked.nome.trim();
    render(&NameInWorkDialog {
        t,
        endpoint: format!("/equipe/acervo/{path}/{id}/so-esta-obra"),
        icon,
        kind_key,
        typed: if typed.is_empty() {
            read.heading.clone()
        } else {
            typed.to_owned()
        },
        heading: read.heading,
        works: read
            .works
            .into_iter()
            // An edition's own link is not one of the Work (item 94).
            .filter(|work| work.named)
            .map(|work| view(t, subject, work))
            .collect(),
    })
}

async fn name(
    state: AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    body: &NameBody,
) -> Response {
    let session = match authorize(&state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let work = UnlinkedWork {
        work: WorkId(body.work),
        version: body.version,
    };
    match name_in_work(authority, work, &body.heading) {
        Ok(change) => apply(&state, &session, Edit::NameInWork(Box::new(change))).await,
        Err(error) => invalid(&state, &[error]),
    }
}
