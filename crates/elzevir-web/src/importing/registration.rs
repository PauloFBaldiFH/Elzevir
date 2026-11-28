// SPDX-License-Identifier: GPL-3.0-or-later
//! Aggregate patron review with confirmation bound to the owner's private source set.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply},
    independent::Class,
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Request {
    revision: u64,
    csrf: String,
    plan: String,
    confirm: Option<String>,
}

pub(super) async fn register(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Request>,
) -> Response {
    submit(state, session, id, form, Class::Patrons).await
}

pub(super) async fn authorities(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Request>,
) -> Response {
    submit(state, session, id, form, Class::Authorities).await
}

async fn submit(
    state: AppState,
    session: ImportSession,
    id: String,
    form: Request,
    class: Class,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let plan = match class.parse(form.plan.as_bytes()) {
        Ok(plan) => plan,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let Ok(settings) = serde_json::to_string(&plan) else {
        return session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        );
    };
    let confirmed = form.confirm.is_some();
    match session
        .run(BatchCommand::Register(
            id.clone(),
            form.revision,
            plan,
            form.confirm,
        ))
        .await
    {
        Ok(BatchReply::Registration(r)) => session.page(
            &state,
            ImportView::Registration {
                authorities: class == Class::Authorities,
                batch: id,
                revision: form.revision,
                plan: settings,
                stamp: r.stamp,
                create: r.create,
                unchanged: r.unchanged,
                linked: r.linked,
                confirmed,
            },
            StatusCode::OK,
            None,
            None,
        ),
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}
