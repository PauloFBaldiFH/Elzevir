// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff projection of the same verified member inventory used by the CLI.
use super::{AppState, ImportSession, tokens_match};
use axum::{
    extract::{Form, Path, State},
    http::StatusCode,
    response::Response,
};
use elzevir_app::import::{
    batches::{BatchCommand, BatchError, BatchReply},
    inspection::{Reader, Report},
};
use elzevir_web_templates::ImportView;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Review {
    csrf: String,
    revision: u64,
    digest: String,
    reader: String,
}

pub(super) async fn preview(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Review>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let reader = match Reader::parse(&form.reader) {
        Ok(r) => r,
        Err(e) => return session.failure(&state, BatchError::Invalid(e)),
    };
    let reply = session
        .run(BatchCommand::Inspect(
            id,
            form.revision,
            form.digest,
            reader,
        ))
        .await;
    let data = match reply {
        Ok(BatchReply::Inspection(data)) => data,
        Err(e) => return session.failure(&state, e),
        Ok(_) => {
            return session.error(
                &state,
                StatusCode::SERVICE_UNAVAILABLE,
                "import-unavailable",
                None,
            );
        }
    };
    let Ok(json) = serde_json::to_string_pretty(&data) else {
        return session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        );
    };
    let Some(member) = data
        .sources
        .members
        .iter()
        .find(|m| m.position == data.report.member)
    else {
        return session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        );
    };
    let t = session.translations(&state);
    let counts = match data.report.inventory {
        Report::SqlValues { tables } => tables
            .into_iter()
            .map(|(name, table)| (name, table.rows))
            .collect(),
        Report::MarcXmlReport(r) => vec![
            (t.get("import-inspect-records"), r.records),
            (t.get("import-inspect-proposals"), r.proposals),
            (t.get("import-inspect-internal"), r.internal_952),
        ],
    };
    session.page(
        &state,
        ImportView::Inspection {
            batch: data.batch,
            origin: data.sources.origin,
            member: member.name.clone(),
            counts,
            json,
        },
        StatusCode::OK,
        None,
        None,
    )
}
