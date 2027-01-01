// SPDX-License-Identifier: GPL-3.0-or-later
//! The values a new record starts with (docs/specs/catalog/record-creation.md, items 37
//! to 46): what they fill in the form of a new family, how the form keeps them, and
//! their page under Administration.

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use elzevir_app::catalog::{InstanceChange, NewRecord, WorkChange};
use elzevir_app::material::ContentKind;
use elzevir_app::record_defaults::{
    RecordDefaults, RecordDefaultsCommand, RecordDefaultsError, RecordDefaultsRefusal,
    RecordDefaultsStore, TEXT, from_form,
};
use elzevir_app::staff::Permission;
use elzevir_data::vocabulary;
use elzevir_web_templates::{
    ColumnKind, DefaultsLine, DefaultsPart, DefaultsSet, FormCell, FormField, FormInput,
    FormOption, FormSection, I18n, RecordDefaultsPage, StartOption, url_encode,
};
use serde::{Deserialize, Serialize};

use crate::editing::{FormChange, authorize, instance_changes, invalid, work_changes};
use crate::form_sections::{instance_sections, work_sections};
use crate::icons::content_badge;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The address of the page.
pub(crate) const PAGE: &str = "/equipe/admin/valores-padrao";

/// The addresses of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list).post(remove))
        .route("/equipe/acervo/nova/padrao", post(keep))
}

/// Whether the operator changes the default values.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.record_defaults.is_some() && session.identity.can(Permission::CatalogPolicy)
}

/// Every set kept.
pub(crate) async fn kept(state: &AppState) -> Result<Vec<RecordDefaults>, Box<Response>> {
    let Some(store) = state.record_defaults.clone() else {
        return Ok(Vec::new());
    };
    match tokio::task::spawn_blocking(move || store.record_defaults()).await {
        Ok(Ok(sets)) => Ok(sets),
        _ => Err(Box::new(unavailable())),
    }
}

/// The set of `content`, when the library kept one.
pub(crate) fn of<'a>(sets: &'a [RecordDefaults], content: &str) -> Option<&'a NewRecord> {
    let set = sets.iter().find(|set| set.content == content)?;
    Some(&set.record)
}

fn unavailable() -> Response {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [(header::RETRY_AFTER, "1")],
    )
        .into_response()
}

/// The name of a content type: the one its icon has in the interface, else the official
/// list's.
fn content_name(t: &I18n, code: &str) -> String {
    ContentKind::of_content(code).map_or_else(
        || official_name(code),
        |kind| t.get(content_badge(kind).label_key),
    )
}

fn official_name(code: &str) -> String {
    vocabulary::scheme("contentTypes")
        .and_then(|list| list.concept(code))
        .map_or_else(|| code.to_owned(), |concept| concept.label.to_owned())
}

/// The names of `codes`, in their order. Two content types with one icon, such as the
/// cartographic ones, also say which each is.
fn content_names(t: &I18n, codes: &[&str]) -> Vec<String> {
    let names: Vec<_> = codes.iter().map(|code| content_name(t, code)).collect();
    let shared = |name: &String| names.iter().filter(|other| *other == name).count() > 1;
    codes
        .iter()
        .zip(&names)
        .map(|(code, name)| {
            if shared(name) {
                format!("{name} ({})", official_name(code))
            } else {
                name.clone()
            }
        })
        .collect()
}

/// The content types a new family may start with, `chosen` among them (item 41); none
/// when there is nothing to choose.
pub(crate) fn starts(t: &I18n, sets: &[RecordDefaults], chosen: &str) -> Vec<StartOption> {
    let codes: BTreeSet<&str> = sets
        .iter()
        .map(|set| set.content.as_str())
        .chain([TEXT, chosen])
        .collect();
    if codes.len() < 2 {
        return Vec::new();
    }
    let codes: Vec<_> = codes.into_iter().collect();
    let mut options: Vec<_> = codes
        .iter()
        .zip(content_names(t, &codes))
        .map(|(code, label)| StartOption {
            content: (*code).to_owned(),
            label,
            chosen: *code == chosen,
        })
        .collect();
    options.sort_by(|a, b| elzevir_domain::names::compare(&a.label, &b.label));
    options
}

/// Marks the fields `sections` took from the defaults, drawn as `defaults`, but for what
/// the `blank` form has anyway (item 43).
pub(crate) fn mark_defaults(
    mut sections: Vec<FormSection>,
    defaults: &[FormSection],
    blank: &[FormSection],
) -> Vec<FormSection> {
    fn same<'a>(sections: &'a [FormSection], field: &FormField) -> Option<&'a FormInput> {
        let mut fields = sections.iter().flat_map(|section| &section.fields);
        fields
            .find(|other| other.change == field.change && other.property == field.property)
            .map(|other| &other.input)
    }
    for field in sections
        .iter_mut()
        .flat_map(|section| &mut section.fields)
        .filter(|field| field.input.filled())
    {
        let from_defaults = same(defaults, field) == Some(&field.input);
        if from_defaults && same(blank, field) != Some(&field.input) {
            field.inherited = Some("edit-default");
        }
    }
    sections
}

/// The values the form of a new family holds, to keep as defaults.
#[derive(Deserialize)]
struct KeepBody {
    #[serde(default)]
    work: Vec<FormChange<WorkChange>>,
    #[serde(default)]
    instance: Vec<FormChange<InstanceChange>>,
    /// The version of the set it replaces, once the person was told of one (item 40).
    #[serde(default)]
    replaces: Option<i64>,
}

/// The answer to "Keep as default values".
#[derive(Serialize)]
struct Kept {
    message: String,
    /// The version of the set to replace, when nothing was written.
    #[serde(skip_serializing_if = "Option::is_none")]
    replaces: Option<i64>,
}

/// `POST /equipe/acervo/nova/padrao` (items 38 to 40).
async fn keep(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<KeepBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let Some(store) = state.record_defaults.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !offered(&state, &session) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (work, instance) = match (work_changes(body.work), instance_changes(body.instance)) {
        (Ok(work), Ok(instance)) => (work, instance),
        (work, instance) => {
            let errors = [work.err(), instance.err()];
            let errors: Vec<_> = errors.into_iter().flatten().flatten().collect();
            return invalid(&state, &errors);
        }
    };
    let (content, record) = match from_form(work, instance) {
        Ok(kept) => kept,
        Err(errors) => return invalid(&state, &errors),
    };
    let t = &state.inner.i18n;
    let name = content_name(t, &content);
    let command = RecordDefaultsCommand::Save {
        content,
        record: Box::new(record),
        replaces: body.replaces,
    };
    let answer = |key: &str, replaces| Kept {
        message: t.get_with(key, "content", &name),
        replaces,
    };
    match change(store, &session, command).await {
        Ok(()) => Json(answer("defaults-kept", None)).into_response(),
        Err(RecordDefaultsError::Refused(RecordDefaultsRefusal::Kept { row_version })) => (
            StatusCode::CONFLICT,
            Json(answer("defaults-replace-ask", Some(row_version))),
        )
            .into_response(),
        Err(RecordDefaultsError::Denied) => StatusCode::FORBIDDEN.into_response(),
        Err(_) => unavailable(),
    }
}

/// Applies `command` as the operator, outside the async threads.
async fn change(
    store: Arc<dyn RecordDefaultsStore>,
    session: &ActiveSession,
    command: RecordDefaultsCommand,
) -> Result<(), RecordDefaultsError> {
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || store.change_record_defaults(actor, command))
        .await
        .unwrap_or_else(|error| Err(RecordDefaultsError::Unavailable(error.to_string())))
}

/// What a cell of a form says in words; `None` for one that holds nothing to read.
fn cell_words(t: &I18n, cell: &FormCell) -> Option<String> {
    let words = match &cell.column.kind {
        // Nothing to read, or a "no", which is what the form has anyway.
        ColumnKind::Check if cell.value != "true" => return None,
        ColumnKind::Hidden
        | ColumnKind::Chosen
        | ColumnKind::Approved
        | ColumnKind::Details
        | ColumnKind::HostKept
        | ColumnKind::HostChooser => return None,
        ColumnKind::Select(options) | ColumnKind::Coded(options) => name_of(options, &cell.value),
        ColumnKind::Check => t.get(cell.column.label_key),
        ColumnKind::Subdivisions(_) => {
            let pieces: Vec<_> = cell.pieces().into_iter().map(|(_, text)| text).collect();
            pieces.join(" -- ")
        }
        ColumnKind::Text | ColumnKind::Number | ColumnKind::Listed(_) | ColumnKind::Labelled(_) => {
            cell.value.clone()
        }
    };
    (!words.is_empty()).then_some(words)
}

/// The name of `value` in its list, or the value itself when the list does not have it.
fn name_of(options: &[FormOption], value: &str) -> String {
    options
        .iter()
        .find(|option| option.value == value)
        .map_or_else(|| value.to_owned(), |option| option.label.clone())
}

/// What a field holds, in words.
fn words(t: &I18n, input: &FormInput) -> String {
    let of_cells = |cells: &[FormCell]| {
        let said: Vec<_> = cells
            .iter()
            .filter_map(|cell| cell_words(t, cell))
            .collect();
        said.join(" · ")
    };
    match input {
        FormInput::Text { value, .. } | FormInput::LongText { value } => value.clone(),
        FormInput::Select { value, options } => name_of(options, value),
        FormInput::Values { values, options } => {
            let named: Vec<_> = values.iter().map(|value| name_of(options, value)).collect();
            named.join(", ")
        }
        FormInput::Texts { values, .. } => values.join(", "),
        FormInput::Check { .. } => t.get("defaults-yes"),
        FormInput::Group { cells } => of_cells(cells),
        FormInput::Rows { rows, .. } => {
            let rows: Vec<_> = rows.iter().map(|cells| of_cells(cells)).collect();
            rows.join("; ")
        }
    }
}

/// The set as the page lists it: each field by its name in the form.
fn shown(t: &I18n, set: &RecordDefaults, name: String) -> DefaultsSet {
    let part = |heading_key, sections: Vec<FormSection>| DefaultsPart {
        heading_key,
        lines: sections
            .into_iter()
            .flat_map(|section| section.fields)
            .filter(|field| field.input.filled())
            .map(|field| DefaultsLine {
                label: field.label(t),
                value: words(t, &field.input),
            })
            .collect(),
    };
    DefaultsSet {
        content: set.content.clone(),
        name,
        row_version: set.row_version,
        parts: vec![
            part("new-work-part", work_sections(t, &set.record)),
            part("new-instance-part", instance_sections(t, &set.record)),
        ],
    }
}

/// A change, as a line of the History (item 45).
pub(crate) fn said(t: &I18n, content: &str, removed: bool) -> String {
    let key = if removed {
        "trail-defaults-removed"
    } else {
        "trail-defaults-kept"
    };
    t.get_with(key, "content", &content_name(t, content))
}

/// The signed-in operator and the sets, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn RecordDefaultsStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.record_defaults.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !offered(state, &session) {
        return Err(Box::new(crate::refusal::lacks(&[
            Permission::CatalogPolicy,
        ])));
    }
    Ok((session, store))
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let sets = match kept(state).await {
        Ok(sets) => sets,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let codes: Vec<_> = sets.iter().map(|set| set.content.as_str()).collect();
    let names = content_names(t, &codes);
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let body = render(&RecordDefaultsPage {
        t,
        csrf: &session.csrf,
        sets: sets
            .iter()
            .zip(names)
            .map(|(set, name)| shown(t, set, name))
            .collect(),
        notice,
        refused,
    });
    (status, body).into_response()
}

/// Query string of the page: the content type whose set was just removed.
#[derive(Default, Deserialize)]
struct PageParams {
    #[serde(default)]
    apagado: Option<String>,
}

/// `GET /equipe/admin/valores-padrao` (item 45).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let session = match open(&state, &headers) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = params
        .apagado
        // Only a content type of the list is named back.
        .filter(|code| {
            vocabulary::scheme("contentTypes").is_some_and(|list| list.concept(code).is_some())
        })
        .map(|code| t.get_with("defaults-removed", "content", &content_name(t, &code)));
    page(&state, &session, notice, None).await
}

/// The button "Remove" beside a set.
#[derive(Deserialize)]
struct RemoveForm {
    csrf: String,
    conteudo: String,
    row_version: i64,
}

/// `POST /equipe/admin/valores-padrao`: removes a set (item 45).
async fn remove(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<RemoveForm>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = RecordDefaultsCommand::Remove {
        content: form.conteudo.clone(),
        row_version: form.row_version,
    };
    match change(store, &session, command).await {
        Ok(()) => {
            Redirect::to(&format!("{PAGE}?apagado={}", url_encode(&form.conteudo))).into_response()
        }
        Err(RecordDefaultsError::Refused(_)) => {
            let refused = state.inner.i18n.get("defaults-stale");
            page(&state, &session, None, Some(refused)).await
        }
        Err(RecordDefaultsError::Denied) => crate::refusal::lacks(&[Permission::CatalogPolicy]),
        Err(_) => unavailable(),
    }
}
