// SPDX-License-Identifier: GPL-3.0-or-later
//! The templates of changes of many records: saving one under a preview, and the list of them
//! (docs/specs/catalog/record-batches.md, items 42 to 46).

use std::sync::Arc;

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::record_batches::{
    ChangeTemplate, SeenTemplate, TemplateEdit, TemplateId, TemplateRefusal,
};
use elzevir_web_templates::{RecordTemplateRow, RecordTemplateSaved, RecordTemplates};
use jiff::Timestamp;
use serde::Deserialize;

use crate::editing::authorize;
use crate::record_batch_words::said;
use crate::record_batches::{Asked, refusal_key, unavailable};
use crate::record_batches_done::{counted, opened, read, who};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The list of the templates.
const LIST: &str = "/equipe/acervo/registros/modelos";

/// Largest body of a change to save: the value typed and a name.
const MAX_BODY: usize = 256 * 1024;

/// The addresses of the templates.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/registros/modelos",
            get(list).post(save).layer(DefaultBodyLimit::max(MAX_BODY)),
        )
        .route("/equipe/acervo/registros/modelos/{number}", post(manage))
}

/// Sends one write; `Err(None)` when it could not be written.
async fn write(
    state: &AppState,
    session: &ActiveSession,
    edit: TemplateEdit,
) -> Result<TemplateId, Option<TemplateRefusal>> {
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let edit = Edit::Template(Box::new(edit));
    match tokio::task::spawn_blocking(move || editor.apply(actor, edit)).await {
        Ok(Ok(CatalogOutput::TemplateChanged(id))) => Ok(id),
        Ok(Err(EditFailed::Refused(CatalogRefusal::Template(refusal)))) => Err(Some(refusal)),
        _ => Err(None),
    }
}

/// Why a write was refused, in words; `named` is the template that has the name asked.
fn problem(state: &AppState, refusal: &TemplateRefusal, named: Option<&ChangeTemplate>) -> String {
    let t = &state.inner.i18n;
    match (refusal, named) {
        (TemplateRefusal::NameTaken(_), Some(other)) => t.get_texts(
            "record-template-taken",
            &[
                ("name", &other.name),
                ("change", &said(t, &other.change)),
                (
                    "who",
                    &who(state, "record-templates-who", &other.author, other.saved),
                ),
            ],
        ),
        (TemplateRefusal::NameTaken(_), None) => t.get("record-template-taken-other"),
        (TemplateRefusal::BadName, _) => t.get("record-template-bad-name"),
        (TemplateRefusal::Change(why), _) => t.get(refusal_key(why)),
        (TemplateRefusal::Unknown(_), _) => t.get("record-template-gone"),
        (TemplateRefusal::Moved(_), _) => t.get("record-template-moved"),
    }
}

/// A change to save: what the page asks, its name, and the template it replaces.
#[derive(Deserialize)]
struct Saving {
    #[serde(flatten)]
    asked: Asked,
    #[serde(default)]
    name: String,
    #[serde(default)]
    replaces: Option<SeenTemplate>,
}

/// `POST /equipe/acervo/registros/modelos` (item 43).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(saving): Json<Saving>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let answer = |status: StatusCode, text: String, replaces: Option<(i64, i64)>| {
        let mut page = render(&RecordTemplateSaved {
            t,
            text,
            saved: status == StatusCode::OK,
            replaces,
        });
        if page.status() == StatusCode::OK {
            *page.status_mut() = status;
        }
        page
    };
    let change = match saving.asked.change() {
        Ok(change) => change,
        Err(key) => return answer(StatusCode::UNPROCESSABLE_ENTITY, t.get(key), None),
    };
    let at = Timestamp::now();
    let edit = match saving.replaces {
        Some(template) => TemplateEdit::Replace {
            template,
            change,
            at,
        },
        None => TemplateEdit::Create {
            name: saving.name,
            change,
            at,
        },
    };
    let refusal = match write(&state, &session, edit).await {
        Ok(_) => return answer(StatusCode::OK, t.get("record-template-done"), None),
        Err(Some(refusal)) => refusal,
        Err(None) => {
            let text = t.get("record-batch-failed");
            return answer(StatusCode::SERVICE_UNAVAILABLE, text, None);
        }
    };
    let other = match (&refusal, state.batches.records.clone()) {
        (TemplateRefusal::NameTaken(id), Some(reader)) => {
            let id = *id;
            let kept = read(reader, |reader| reader.change_templates()).await;
            kept.ok()
                .and_then(|kept| kept.into_iter().find(|kept| kept.id == id))
        }
        _ => None,
    };
    let status = match refusal {
        TemplateRefusal::BadName | TemplateRefusal::Change(_) => StatusCode::UNPROCESSABLE_ENTITY,
        _ => StatusCode::CONFLICT,
    };
    answer(
        status,
        problem(&state, &refusal, other.as_ref()),
        other.map(|other| (other.id.0, other.row_version)),
    )
}

/// `GET /equipe/acervo/registros/modelos` (item 46).
async fn list(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok((session, _)) => page(&state, &session, None).await,
        Err(response) => *response,
    }
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    refused: Option<TemplateRefusal>,
) -> Response {
    let Some(reader) = state.batches.records.clone() else {
        return unavailable();
    };
    let kept = match read(reader, |reader| reader.change_templates()).await {
        Ok(kept) => kept,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let taken = match refused {
        Some(TemplateRefusal::NameTaken(id)) => kept.iter().find(|kept| kept.id == id),
        _ => None,
    };
    let mut answer = render(&RecordTemplates {
        t,
        csrf: &session.csrf,
        problem: refused
            .as_ref()
            .map(|refusal| problem(state, refusal, taken)),
        summary: counted(t, "record-templates-found", kept.len()),
        rows: kept
            .iter()
            .map(|kept| RecordTemplateRow {
                endpoint: format!("{LIST}/{}", kept.id.0),
                id: kept.id.0,
                version: kept.row_version,
                name: kept.name.clone(),
                said: said(t, &kept.change),
                who: who(state, "record-templates-who", &kept.author, kept.saved),
            })
            .collect(),
    });
    if refused.is_some() && answer.status() == StatusCode::OK {
        *answer.status_mut() = StatusCode::CONFLICT;
    }
    answer
}

/// What the forms of the list post.
#[derive(Deserialize)]
struct Managed {
    #[serde(default)]
    csrf: String,
    versao: i64,
    acao: String,
    #[serde(default)]
    nome: String,
}

/// `POST /equipe/acervo/registros/modelos/{number}`: another name, or the template gone (item
/// 46).
async fn manage(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(form): Form<Managed>,
) -> Response {
    let session = match opened(&state, &headers) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let template = SeenTemplate {
        id: TemplateId(number),
        row_version: form.versao,
    };
    let edit = match form.acao.as_str() {
        "renomear" => TemplateEdit::Rename {
            template,
            name: form.nome,
        },
        "apagar" => TemplateEdit::Delete { template },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match write(&state, &session, edit).await {
        Ok(_) => Redirect::to(LIST).into_response(),
        Err(Some(refusal)) => page(&state, &session, Some(refusal)).await,
        Err(None) => unavailable(),
    }
}
