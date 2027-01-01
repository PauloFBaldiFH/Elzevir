// SPDX-License-Identifier: GPL-3.0-or-later
//! One purchase suggestion as the staff open and edit it: every field, the staff note and
//! the manager (docs/specs/acquisitions/suggestions.md, items 18 and 19).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::purchase_suggestions::{
    MAX_NOTE_CHARS, PurchaseSuggestions, SuggestionFields, SuggestionForm as ShownFields,
    SuggestionId, SuggestionRefusal,
};
use elzevir_app::read_mark::ReadMark;
use elzevir_app::staff::StaffId;
use elzevir_app::suggestion_record::{
    ManagerChoice, StaffMark, SuggestionRecord, SuggestionUpdate,
};
use elzevir_web_templates::{I18n, Notice, StaffSuggestionEdit};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::opac_suggestions::{TypedSuggestion, choices, inputs, refusal_text, status_class};
use crate::patron_sight::Elsewhere;
use crate::patrons::{shown, today};
use crate::purchase_suggestions::open;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::suggestion_cost::{TypedCost, cost_fields};
use crate::suggestion_worklist::{manager_choices, posted_manager};
use crate::{AppState, render};

/// What the form shows when it is not the stored suggestion: the values typed with a
/// refusal.
struct Typed {
    fields: SuggestionFields,
    staff_note: Option<String>,
    manager: Option<StaffId>,
    cost: TypedCost,
    /// The mark of the suggestion as the form showed it.
    read: String,
}

/// The stored suggestion and the managers, or the answer that ends the request.
async fn stored(
    port: &Arc<dyn PurchaseSuggestions>,
    id: SuggestionId,
) -> Result<(SuggestionRecord, Vec<ManagerChoice>), Response> {
    let port = Arc::clone(port);
    let read = tokio::task::spawn_blocking(move || Ok::<_, ()>((port.record(id), port.managers())));
    match read.await {
        Ok(Ok((Ok(Some(record)), Ok(managers)))) => Ok((record, managers)),
        Ok(Ok((Ok(None), _))) => Err(StatusCode::NOT_FOUND.into_response()),
        _ => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// One line of the history: what happened, on which day, by which account.
fn history_line(t: &I18n, key: &str, mark: &StaffMark) -> String {
    let login = mark
        .by
        .clone()
        .unwrap_or_else(|| t.get("suggestion-edit-gone-account"));
    t.get_texts(key, &[("day", &shown(t, mark.on)), ("login", &login)])
}

/// What happened to the suggestion, oldest first (item 18).
fn history(t: &I18n, record: &SuggestionRecord) -> Vec<String> {
    let suggested_on = shown(t, record.suggestion.suggested_on);
    let mut lines = vec![match &record.created_by {
        Some(login) => t.get_texts(
            "suggestion-edit-suggested-by",
            &[("day", &suggested_on), ("login", login)],
        ),
        None => t.get_with("suggestion-edit-suggested", "day", &suggested_on),
    }];
    for (key, mark) in [
        ("suggestion-edit-accepted", &record.accepted),
        ("suggestion-edit-rejected", &record.rejected),
        ("suggestion-edit-managed", &record.managed),
        ("suggestion-edit-changed", &record.changed),
    ] {
        if let Some(mark) = mark {
            lines.push(history_line(t, key, mark));
        }
    }
    lines
}

/// The page of `record`, showing `typed` in place of the stored values when given.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    port: Arc<dyn PurchaseSuggestions>,
    (record, managers): (SuggestionRecord, Vec<ManagerChoice>),
    typed: Option<Typed>,
    notice: Option<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let typed = typed.unwrap_or_else(|| Typed {
        fields: record.suggestion.fields.clone(),
        staff_note: record.staff_note.clone(),
        manager: record.manager,
        cost: TypedCost::stored(t, &record.cost.cost),
        read: record.mark().as_str().to_owned(),
    });
    let staff = session.identity.id;
    let kept = record.cost.cost;
    let cost_port = Arc::clone(&port);
    let Ok(Ok(cost_choices)) =
        tokio::task::spawn_blocking(move || cost_port.cost_choices(staff, kept)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(choices) = choices(state, port).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let named = record.patron.iter().map(|patron| patron.id).collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let choices = choices.keeping(record.suggestion.fields.reason.as_deref());
    let suggestion = &record.suggestion;
    let refusal = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = render(&StaffSuggestionEdit {
        t,
        csrf: &session.csrf,
        notice,
        id: suggestion.id.0,
        read: typed.read,
        heading: suggestion.fields.title.clone(),
        status: (
            t.get(&format!("worklist-set-{}", suggestion.status.as_str())),
            status_class(suggestion.status),
        ),
        archived: suggestion.archived,
        reason: suggestion.staff_reason.clone(),
        reader: crate::suggestion_worklist::suggested_by(
            session,
            &elsewhere,
            record.patron.as_ref(),
        ),
        history: history(t, &record),
        inputs: inputs(t, &ShownFields::default(), &choices, &typed.fields),
        staff_note: typed.staff_note.unwrap_or_default(),
        note_max: MAX_NOTE_CHARS,
        managers: manager_choices(&managers, typed.manager),
        cost: cost_fields(t, &cost_choices, &typed.cost, &record.cost),
        back_url: format!(
            "/equipe/aquisicao/sugestoes?estado={}",
            suggestion.status.as_str()
        ),
    });
    if refusal && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// Query string of the page.
#[derive(Deserialize)]
pub(crate) struct EditParams {
    aviso: Option<String>,
}

/// `GET /equipe/aquisicao/sugestoes/{id}` (item 18).
pub(crate) async fn edit_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<EditParams>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match stored(&port, SuggestionId(id)).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let notice = (params.aviso.as_deref() == Some("salva"))
        .then(|| ok(state.inner.i18n.get("staff-suggestion-saved")));
    page(&state, &session, port, read, None, notice).await
}

/// The page form as sent: the fields of item 1, the manager and the staff note.
#[derive(Deserialize)]
pub(crate) struct EditForm {
    #[serde(flatten)]
    typed: TypedSuggestion,
    #[serde(default)]
    responsavel: String,
    nota_equipe: Option<String>,
    #[serde(flatten)]
    cost: TypedCost,
    #[serde(default)]
    read: String,
}

/// `POST /equipe/aquisicao/sugestoes/{id}` (items 18 and 19).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<EditForm>,
) -> Response {
    let (session, port) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = SuggestionId(id);
    let read = match stored(&port, id).await {
        Ok(read) => read,
        Err(response) => return response,
    };
    let Ok(manager) = posted_manager(&form.responsavel) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (fields, unreadable) = form.typed.typed();
    let t = &state.inner.i18n;
    let typed = Typed {
        fields: fields.clone(),
        staff_note: form.nota_equipe.clone(),
        manager,
        cost: form.cost.clone(),
        read: form.read.clone(),
    };
    let refused_page = |refusal: SuggestionRefusal| Some(refused(refusal_text(t, refusal)));
    let checked = unreadable.map_or_else(
        || {
            let cost = form.cost.cost(t)?;
            SuggestionUpdate::checked(
                id,
                fields,
                form.nota_equipe,
                manager,
                Some(cost),
                today(&state),
            )
        },
        Err,
    );
    let update = match checked {
        Ok(update) => update.reading(ReadMark::sent(&form.read)),
        Err(refusal) => {
            let notice = refused_page(refusal);
            return page(&state, &session, port, read, Some(typed), notice).await;
        }
    };
    let actor = session.identity.id;
    let writer = Arc::clone(&port);
    match tokio::task::spawn_blocking(move || writer.update(actor, update)).await {
        Ok(Ok(Ok(()))) => {
            Redirect::to(&format!("/equipe/aquisicao/sugestoes/{}?aviso=salva", id.0))
                .into_response()
        }
        Ok(Ok(Err(refusal))) => {
            let notice = refused_page(refusal);
            page(&state, &session, port, read, Some(typed), notice).await
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
