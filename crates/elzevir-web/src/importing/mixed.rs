// SPDX-License-Identifier: GPL-3.0-or-later
//! Private review of a source member and its typed dependencies.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply},
    mixed::Class,
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Selection {
    csrf: String,
    revision: u64,
    digest: String,
    plan: String,
    catalog: Option<String>,
    patrons: Option<String>,
    authorities: Option<String>,
    movements: Option<String>,
}

pub(super) async fn review(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Selection>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let Ok(plan) = serde_json::from_str(&form.plan) else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    let classes = [
        (form.catalog, Class::Catalog),
        (form.patrons, Class::Patrons),
        (form.authorities, Class::Authorities),
    ]
    .into_iter()
    .filter_map(|(enabled, class)| enabled.map(|_| class))
    .collect();
    let digest = form.digest;
    let command = BatchCommand::MixedReview(
        id,
        form.revision,
        digest,
        plan,
        classes,
        form.movements.is_some(),
    );
    let data = match session.run(command).await {
        Ok(BatchReply::MixedReview(report)) => report,
        Err(error) => return session.failure(&state, error),
        Ok(_) => {
            return session.failure(
                &state,
                BatchError::Unavailable("unexpected mixed report".into()),
            );
        }
    };
    let t = session.translations(&state);
    let Ok(json) = serde_json::to_string_pretty(&data) else {
        return session.failure(
            &state,
            BatchError::Unavailable("cannot encode mixed report".into()),
        );
    };
    let r = data.report.dependencies;
    let rows = [
        ("import-mixed-descriptions", r.descriptions),
        ("import-mixed-items", r.items),
        ("import-mixed-patrons", r.patrons),
        ("import-mixed-authorities", r.authorities),
        ("import-mixed-contributions", r.contributions),
        ("import-mixed-movements", r.movements),
    ]
    .into_iter()
    .map(|(key, c)| vec![t.get(key), c.ready.to_string(), c.pending.to_string()])
    .collect();
    session.page(
        &state,
        ImportView::Inspection {
            mapping: None,
            fields: None,
            batch: data.batch,
            origin: data.sources.origin,
            member: data.report.member_sha256,
            counts: vec![
                (t.get("import-mixed-outside"), r.outside_selection),
                (t.get("import-mixed-open"), r.open as u64),
                (t.get("import-mixed-returned"), r.returned as u64),
            ],
            headers: [
                "import-mixed-role",
                "import-mixed-ready",
                "import-inspect-pending",
            ]
            .map(|key| t.get(key))
            .into(),
            rows,
            json,
        },
        StatusCode::OK,
        None,
        None,
    )
}
