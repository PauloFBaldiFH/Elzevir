// SPDX-License-Identifier: GPL-3.0-or-later
//! The form of a Hub or an Item: every property the ontology gives it, as rows of its
//! statements (docs/specs/catalog/complete-bibframe.md, items 24 to 26, step 6c).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_web_templates::RecordForm;

use crate::form_sections::described_sections;
use crate::form_templates::copies::Copies;
use crate::staff::current_session;
use crate::{AppState, render};

/// `GET /equipe/acervo/matriz/{id}/campos`.
pub(crate) async fn hub_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let subject = EntityRef {
        entity: EntityKind::Hub,
        id,
    };
    let endpoint = format!("/equipe/acervo/matriz/{id}");
    form(&state, &headers, subject, endpoint).await
}

/// `GET /equipe/acervo/exemplar/{id}/campos`.
pub(crate) async fn item_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let subject = EntityRef {
        entity: EntityKind::Item,
        id,
    };
    let endpoint = format!("/equipe/acervo/exemplar/{id}");
    form(&state, &headers, subject, endpoint).await
}

async fn form(
    state: &AppState,
    headers: &HeaderMap,
    subject: EntityRef,
    endpoint: String,
) -> Response {
    let Some(session) = current_session(state, headers) else {
        return Redirect::to("/equipe/login").into_response();
    };
    if !session.identity.can(Permission::Cataloguing) {
        return crate::refusal::lacks(&[Permission::Cataloguing]);
    }
    let statements = Arc::clone(&state.inner.staff_ports.statements);
    let drawing = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let version = statements.version(subject)?;
        let statements = statements.statements(subject)?;
        let copy = match subject.entity {
            EntityKind::Item => Copies::of_item(&drawing, ItemId(subject.id))?,
            _ => None,
        };
        Ok::<_, elzevir_app::catalog::CatalogReadError>(
            version.map(|version| (version, statements, copy)),
        )
    })
    .await;
    let (version, statements, copy) = match read {
        Ok(Ok(Some(read))) => read,
        Ok(Ok(None)) => return (StatusCode::NOT_FOUND, "no such entity").into_response(),
        Ok(Err(_)) | Err(_) => {
            return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
        }
    };
    let t = &state.inner.i18n;
    let sections = described_sections(t, subject.entity.bibframe(), &statements);
    // A copy follows the template of its record (record-templates.md, item 31).
    let (sections, lens) = match copy {
        Some(copy) => copy.form(t, sections),
        None => (sections, None),
    };
    render(&RecordForm {
        borrowed: None,
        t,
        endpoint,
        version,
        sections,
        history: None,
        authority: None,
        missing: None,
        lens,
    })
}
