// SPDX-License-Identifier: GPL-3.0-or-later
//! Single-class imports use only the corresponding native permission.
use super::{AppState, ImportSession, Page, dump_tables, registration, source_sets, tokens_match};
use axum::{
    extract::{Form, Multipart, Path, Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect, Response},
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchReply},
    independent::Class,
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

pub(super) fn root(class: Class) -> &'static str {
    match class {
        Class::Patrons => "/equipe/importar/leitores",
        Class::Authorities => "/equipe/importar/autoridades",
    }
}
pub(super) fn select(name: &str, session: &ImportSession) -> Option<Class> {
    let class = match name {
        "leitores" => Class::Patrons,
        "autoridades" => Class::Authorities,
        _ => return None,
    };
    session
        .active
        .identity
        .can(class.permission())
        .then_some(class)
}

pub(super) async fn home(
    State(state): State<AppState>,
    session: ImportSession,
    Path(name): Path<String>,
) -> Response {
    let Some(class) = select(&name, &session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match session.run(BatchCommand::ClassList(class)).await {
        Ok(BatchReply::List(batches)) => session.page(
            &state,
            ImportView::ClassHome(
                root(class).into(),
                batches.into_iter().map(|b| b.id).collect(),
            ),
            StatusCode::OK,
            None,
            None,
        ),
        Err(e) => session.failure(&state, e),
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(super) async fn upload(
    State(state): State<AppState>,
    session: ImportSession,
    Path(name): Path<String>,
    form: Multipart,
) -> Response {
    let Some(class) = select(&name, &session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    source_sets::capture(state, session, form, Some(class)).await
}

pub(super) async fn member(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Query(page): Query<Page>,
) -> Response {
    let Some(class) = select(&name, &session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match session
        .run(BatchCommand::ClassView(id.clone(), class))
        .await
    {
        Ok(BatchReply::Batch(b)) => {
            let Some(set) = b.sources else {
                return StatusCode::NOT_FOUND.into_response();
            };
            let dumps = dump_tables::sources(&state, &session, &set, page.dump).await;
            session.page(
                &state,
                ImportView::ClassMember(
                    root(class).into(),
                    id,
                    b.batch.revision,
                    set.members
                        .into_iter()
                        .map(|m| (m.name, m.sha256))
                        .collect(),
                    dumps,
                ),
                StatusCode::OK,
                None,
                None,
            )
        }
        Err(e) => session.failure(&state, e),
        Ok(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

pub(super) async fn review(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Form(form): Form<registration::Request>,
) -> Response {
    let Some(class) = select(&name, &session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    registration::submit(state, session, id, form, class, Some(root(class))).await
}

#[derive(Deserialize)]
pub(super) struct Cancel {
    csrf: String,
    revision: u64,
}
pub(super) async fn cancel(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Form(form): Form<Cancel>,
) -> Response {
    let Some(class) = select(&name, &session) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !tokens_match(&session.active.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    match session
        .run(BatchCommand::ClassCancel(id, class, form.revision))
        .await
    {
        Ok(_) => Redirect::to(root(class)).into_response(),
        Err(e) => session.failure(&state, e),
    }
}
