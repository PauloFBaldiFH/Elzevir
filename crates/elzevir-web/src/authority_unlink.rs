// SPDX-License-Identifier: GPL-3.0-or-later
//! Unlinking an agent or a subject from Works of a family on the canvas
//! (docs/specs/catalog/authorities.md, items 17 to 27).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::authority_unlink::{
    AuthorityUnlink, LinkedAuthority, MAX_UNLINK_WORKS, UnlinkedEdition, UnlinkedWork,
    UnlinkingEdition, UnlinkingKind, UnlinkingWork, work_list,
};
use elzevir_app::editing::Edit;
use elzevir_domain::catalog::{AgentId, InstanceId, SubjectId, WorkId};
use elzevir_web_templates::{AuthorityUnlinkDialog, UnlinkEditionView, UnlinkWorkView};
use serde::Deserialize;

use crate::editing::{apply, authorize};
use crate::icons::{agent_icon, subject_icon};
use crate::new_record::refused;
use crate::{AppState, I18n, concepts, render};

/// The family's Works, as the screen sends them: `?obras=1,2,3`.
#[derive(Debug, Deserialize)]
pub(crate) struct FamilyWorks {
    #[serde(default)]
    obras: String,
}

/// A Work as the dialog sends it back, with the version it read.
#[derive(Debug, Deserialize)]
pub(crate) struct WorkBody {
    work: i64,
    version: i64,
}

/// The unlink command, as the dialog sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct UnlinkBody {
    works: Vec<WorkBody>,
    #[serde(default)]
    editions: Vec<EditionBody>,
}

/// An Instance as the dialog sends it back, the same way (item 95).
#[derive(Debug, Deserialize)]
pub(crate) struct EditionBody {
    instance: i64,
    version: i64,
}

/// `GET /equipe/acervo/autoridade/{id}/desvincular?obras=…` (item 17).
pub(crate) async fn agent_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(works): Query<FamilyWorks>,
) -> Response {
    dialog(state, &headers, LinkedAuthority::Agent(AgentId(id)), &works).await
}

/// `GET /equipe/acervo/assunto/{id}/desvincular?obras=…` (item 17).
pub(crate) async fn subject_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(works): Query<FamilyWorks>,
) -> Response {
    dialog(
        state,
        &headers,
        LinkedAuthority::Subject(SubjectId(id)),
        &works,
    )
    .await
}

/// `POST /equipe/acervo/autoridade/{id}/desvincular` (item 20).
pub(crate) async fn unlink_agent(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<UnlinkBody>,
) -> Response {
    unlink(state, &headers, LinkedAuthority::Agent(AgentId(id)), body).await
}

/// `POST /equipe/acervo/assunto/{id}/desvincular` (item 20).
pub(crate) async fn unlink_subject(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<UnlinkBody>,
) -> Response {
    unlink(
        state,
        &headers,
        LinkedAuthority::Subject(SubjectId(id)),
        body,
    )
    .await
}

fn endpoint(authority: LinkedAuthority) -> String {
    match authority {
        LinkedAuthority::Agent(id) => format!("/equipe/acervo/autoridade/{}/desvincular", id.0),
        LinkedAuthority::Subject(id) => format!("/equipe/acervo/assunto/{}/desvincular", id.0),
    }
}

async fn dialog(
    state: AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    works: &FamilyWorks,
) -> Response {
    if let Some(refused) = refused(&state, headers) {
        return refused;
    }
    let works: Vec<WorkId> = work_list(&works.obras);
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
    let subject = matches!(authority, LinkedAuthority::Subject(_));
    render(&AuthorityUnlinkDialog {
        t,
        endpoint: endpoint(authority),
        icon,
        kind_key,
        heading: read.heading,
        works: read
            .works
            .into_iter()
            .map(|work| view(t, subject, work))
            .collect(),
    })
}

/// How the Work names the authority: "subject", or its roles as catalogued, with "main
/// entry" first when it is (item 18).
pub(crate) fn view(t: &I18n, subject: bool, work: UnlinkingWork) -> UnlinkWorkView {
    UnlinkWorkView {
        how: how(t, subject, &work),
        id: work.work.0,
        version: work.version,
        title: work.title,
        main: work.main,
        instances: u64::try_from(work.instances).unwrap_or(u64::MAX),
        named: work.named,
        editions: work
            .editions
            .into_iter()
            .map(|it| edition(t, subject, it))
            .collect(),
    }
}

/// An edition that names the authority: what tells it apart, and the roles; a subject is
/// its place of publication (items 95 and 101).
pub(crate) fn edition(t: &I18n, subject: bool, edition: UnlinkingEdition) -> UnlinkEditionView {
    let told: Vec<String> = [edition.edition, edition.date]
        .into_iter()
        .flatten()
        .collect();
    let roles = if subject {
        t.get("link-role-place")
    } else if edition.roles.is_empty() {
        t.get("unlink-as-contributor")
    } else {
        let roles = edition.roles.iter().map(|role| concepts::relator(t, role));
        roles.collect::<Vec<_>>().join(", ")
    };
    UnlinkEditionView {
        id: edition.instance.0,
        version: edition.version,
        name: if told.is_empty() {
            edition.title
        } else {
            told.join(", ")
        },
        how: roles,
    }
}

/// How a Work names the authority: its roles and main entry, or "subject" (item 18).
pub(crate) fn how(t: &I18n, subject: bool, work: &UnlinkingWork) -> String {
    if subject {
        return t.get("unlink-as-subject");
    }
    let mut parts = Vec::new();
    if work.main {
        parts.push(t.get("unlink-main-entry"));
    }
    if work.roles.is_empty() && !work.main {
        parts.push(t.get("unlink-as-contributor"));
    }
    parts.extend(work.roles.iter().map(|role| concepts::relator(t, role)));
    parts.join(", ")
}

async fn unlink(
    state: AppState,
    headers: &HeaderMap,
    authority: LinkedAuthority,
    body: UnlinkBody,
) -> Response {
    let session = match authorize(&state, headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    if body.works.len().max(body.editions.len()) > MAX_UNLINK_WORKS {
        return (StatusCode::PAYLOAD_TOO_LARGE, "too many works").into_response();
    }
    let works = body
        .works
        .into_iter()
        .map(|work| UnlinkedWork {
            work: WorkId(work.work),
            version: work.version,
        })
        .collect();
    let editions = body
        .editions
        .into_iter()
        .map(|edition| UnlinkedEdition {
            instance: InstanceId(edition.instance),
            version: edition.version,
        })
        .collect();
    apply(
        &state,
        &session,
        Edit::Unlink(Box::new(AuthorityUnlink {
            authority,
            works,
            editions,
        })),
    )
    .await
}
