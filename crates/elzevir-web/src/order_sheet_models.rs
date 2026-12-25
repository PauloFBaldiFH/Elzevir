// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's column models of the baskets' spreadsheets
//! (docs/specs/acquisitions/order-sheets.md, items 7 and 8), kept by staff who work with
//! baskets. Koha: `tools/csv-profiles.pl`, for the profiles of baskets.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::order_lines::{LineChangeRefusal, LineCommand, LineOutput, OrderLines};
use elzevir_app::order_sheets::{
    ModelColumn, SheetColumn, SheetFormat, SheetModel, SheetModelChange, SheetModelId,
    SheetModelRefusal, StoredSheetModel,
};
use elzevir_web_templates::{
    I18n, SheetColumnField, SheetModelRow, StaffSheetModel, StaffSheetModels,
};
use serde::Deserialize;

use crate::baskets::{Opened, open, unavailable};
use crate::circulation::{ok, refused};
use crate::order_line_pages::{lines_of, send};
use crate::order_sheets::{self, format_text, formats, models};
use crate::security::tokens_match;
use crate::{AppState, render};

/// The list's address.
const PAGE: &str = "/equipe/aquisicao/modelos-de-planilha";

/// The pages of the models, and the sheets they write.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(list).post(add))
        .route("/equipe/aquisicao/modelos-de-planilha/novo", get(new))
        .route(
            "/equipe/aquisicao/modelos-de-planilha/{id}",
            get(show).post(save),
        )
        .route(
            "/equipe/aquisicao/modelos-de-planilha/{id}/apagar",
            post(delete),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/planilha",
            get(order_sheets::basket),
        )
        .route(
            "/equipe/aquisicao/grupos/{id}/planilha",
            get(order_sheets::group),
        )
}

/// The operator who works with baskets and the lines port; or the answer that ends the
/// request.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(Opened, Arc<dyn OrderLines>), Box<Response>> {
    Ok((open(state, headers)?, lines_of(state)?))
}

/// What the last change did, in the list's address.
#[derive(Deserialize)]
struct Done {
    salvo: Option<String>,
    apagado: Option<String>,
}

/// `GET /equipe/aquisicao/modelos-de-planilha`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let (opened, lines) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let stored = match models(&lines).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices = Vec::new();
    if done.salvo.is_some() {
        notices.push(ok(t.get("order-sheet-model-saved")));
    }
    if done.apagado.is_some() {
        notices.push(ok(t.get("order-sheet-model-deleted")));
    }
    render(&StaffSheetModels {
        t,
        csrf: &opened.session.csrf,
        notices,
        models: stored
            .into_iter()
            .map(|stored| SheetModelRow {
                href: format!("{PAGE}/{}", stored.id.0),
                name: stored.model.name,
                format: format_text(t, stored.model.format),
                columns: stored.model.columns.len(),
            })
            .collect(),
    })
}

/// One column as typed.
#[derive(Clone, Default)]
struct TypedColumn {
    position: String,
    heading: String,
}

/// A model's form as typed, one entry a column of [`SheetColumn::ALL`].
struct Typed {
    csrf: String,
    row_version: i64,
    name: String,
    format: SheetFormat,
    columns: Vec<(SheetColumn, TypedColumn)>,
}

impl Typed {
    /// The form as it shows `model`.
    fn of(model: &SheetModel, row_version: i64) -> Self {
        let columns = SheetColumn::ALL
            .iter()
            .map(|column| {
                let placed = (1..)
                    .zip(&model.columns)
                    .find(|(_, chosen): &(u16, _)| chosen.column == *column);
                let typed =
                    placed.map_or_else(TypedColumn::default, |(place, chosen)| TypedColumn {
                        position: place.to_string(),
                        heading: chosen.heading.clone().unwrap_or_default(),
                    });
                (*column, typed)
            })
            .collect();
        Self {
            csrf: String::new(),
            row_version,
            name: model.name.clone(),
            format: model.format,
            columns,
        }
    }

    /// Reads the posted fields; `None` for one no page sends.
    fn read(pairs: Vec<(String, String)>) -> Option<Self> {
        let mut typed = Self {
            csrf: String::new(),
            row_version: 0,
            name: String::new(),
            format: SheetFormat::default(),
            columns: SheetColumn::ALL
                .iter()
                .map(|column| (*column, TypedColumn::default()))
                .collect(),
        };
        for (key, value) in pairs {
            match key.as_str() {
                "csrf" => typed.csrf = value,
                "row_version" => typed.row_version = value.parse().ok()?,
                "name" => typed.name = value,
                "format" => typed.format = SheetFormat::from_name(&value)?,
                _ => {
                    let (field, column) = key.split_once('-')?;
                    let column = SheetColumn::from_name(column)?;
                    let kept = typed
                        .columns
                        .iter_mut()
                        .find(|(known, _)| *known == column)?;
                    match field {
                        "position" => kept.1.position = value,
                        "heading" => kept.1.heading = value,
                        _ => return None,
                    }
                }
            }
        }
        Some(typed)
    }

    /// The model typed: the columns with a position, in order; equal positions keep the
    /// form's order (item 8).
    fn model(&self, t: &I18n) -> Result<SheetModel, SheetModelRefusal> {
        let mut placed = Vec::new();
        for (column, typed) in &self.columns {
            let position = typed.position.trim();
            if position.is_empty() {
                continue;
            }
            let position = position
                .parse::<u16>()
                .ok()
                .filter(|position| *position > 0)
                .ok_or(SheetModelRefusal::BadPosition(*column))?;
            let heading = Some(typed.heading.clone());
            placed.push((
                position,
                ModelColumn {
                    column: *column,
                    heading,
                },
            ));
        }
        placed.sort_by_key(|(position, _)| *position);
        let model = SheetModel {
            name: self.name.clone(),
            format: self.format,
            columns: placed.into_iter().map(|(_, chosen)| chosen).collect(),
        }
        .checked()?;
        match model.repeated_heading(|column| t.get(column.message_key())) {
            Some(column) => Err(SheetModelRefusal::RepeatedHeading(column)),
            None => Ok(model),
        }
    }
}

/// Why a change was refused, naming the column it is about.
fn refusal_text(t: &I18n, refusal: SheetModelRefusal) -> String {
    match refusal.column() {
        Some(column) => t.get_with(
            refusal.message_key(),
            "column",
            &t.get(column.message_key()),
        ),
        None => t.get(refusal.message_key()),
    }
}

/// The form of model `id`, or of a new one, with `typed` in it.
fn form(
    state: &AppState,
    opened: &Opened,
    id: Option<SheetModelId>,
    typed: Typed,
    refusal: Option<SheetModelRefusal>,
) -> Response {
    let t = &state.inner.i18n;
    let column_refused = refusal.and_then(SheetModelRefusal::column);
    let mut response = render(&StaffSheetModel {
        t,
        csrf: &opened.session.csrf,
        title: t.get(if id.is_some() {
            "order-sheet-model-record"
        } else {
            "order-sheet-model-new"
        }),
        action: id.map_or_else(|| PAGE.to_owned(), |id| format!("{PAGE}/{}", id.0)),
        delete: id.map(|id| format!("{PAGE}/{}/apagar", id.0)),
        row_version: typed.row_version,
        notices: refusal
            .map(|refusal| refused(refusal_text(t, refusal)))
            .into_iter()
            .collect(),
        name: typed.name,
        name_refused: matches!(
            refusal,
            Some(SheetModelRefusal::BadName | SheetModelRefusal::NameTaken)
        ),
        formats: formats(t, Some(typed.format)),
        columns: typed
            .columns
            .into_iter()
            .map(|(column, typed)| SheetColumnField {
                name: column.as_str(),
                label: t.get(column.message_key()),
                position: typed.position,
                heading: typed.heading,
                refused: column_refused == Some(column),
            })
            .collect(),
        unsaved: refusal.is_some(),
    });
    if refusal.is_some() && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// `GET /equipe/aquisicao/modelos-de-planilha/novo`: a new model, starting from the
/// standard columns.
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match opened(&state, &headers) {
        Ok((opened, _)) => {
            let typed = Typed::of(&order_sheets::standard(), 0);
            form(&state, &opened, None, typed, None)
        }
        Err(response) => *response,
    }
}

/// Reads model `id`; 404 when there is none.
async fn stored_model(
    lines: &Arc<dyn OrderLines>,
    id: SheetModelId,
) -> Result<StoredSheetModel, Box<Response>> {
    models(lines)
        .await?
        .into_iter()
        .find(|stored| stored.id == id)
        .ok_or_else(|| Box::new(StatusCode::NOT_FOUND.into_response()))
}

/// `GET /equipe/aquisicao/modelos-de-planilha/{id}`.
async fn show(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (opened, lines) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match stored_model(&lines, SheetModelId(id)).await {
        Ok(stored) => {
            let typed = Typed::of(&stored.model, stored.row_version);
            form(&state, &opened, Some(stored.id), typed, None)
        }
        Err(response) => *response,
    }
}

/// `POST /equipe/aquisicao/modelos-de-planilha`: adds a model.
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    store(&state, &headers, None, pairs).await
}

/// `POST /equipe/aquisicao/modelos-de-planilha/{id}`: saves a model.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    store(&state, &headers, Some(SheetModelId(id)), pairs).await
}

async fn store(
    state: &AppState,
    headers: &HeaderMap,
    id: Option<SheetModelId>,
    pairs: Vec<(String, String)>,
) -> Response {
    let (opened, lines) = match opened(state, headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(typed) = Typed::read(pairs) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if !tokens_match(&opened.session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let model = match typed.model(&state.inner.i18n) {
        Ok(model) => model,
        Err(refusal) => return form(state, &opened, id, typed, Some(refusal)),
    };
    let change = match id {
        None => SheetModelChange::Add(model),
        Some(id) => SheetModelChange::Edit {
            id,
            row_version: typed.row_version,
            model,
        },
    };
    match changed(&opened, &lines, change).await {
        Ok(None) => Redirect::to(&format!("{PAGE}?salvo=1")).into_response(),
        Ok(Some(refusal)) => form(state, &opened, id, typed, Some(refusal)),
        Err(response) => *response,
    }
}

/// Sends `change`; why it was refused, if it was. An unknown model answers 404.
async fn changed(
    opened: &Opened,
    lines: &Arc<dyn OrderLines>,
    change: SheetModelChange,
) -> Result<Option<SheetModelRefusal>, Box<Response>> {
    match send(opened, lines, LineCommand::ChangeSheetModel(change)).await? {
        Ok(LineOutput::SheetModelChanged) => Ok(None),
        Err(LineChangeRefusal::SheetModel(SheetModelRefusal::Unknown)) => {
            Err(Box::new(StatusCode::NOT_FOUND.into_response()))
        }
        Err(LineChangeRefusal::SheetModel(refusal)) => Ok(Some(refusal)),
        Ok(_) | Err(_) => Err(Box::new(unavailable())),
    }
}

/// What deleting posts.
#[derive(Deserialize)]
struct Deleting {
    csrf: String,
    row_version: i64,
}

/// `POST /equipe/aquisicao/modelos-de-planilha/{id}/apagar`. A model someone changed since
/// shows as it is now, with why it stays.
async fn delete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Deleting>,
) -> Response {
    let (opened, lines) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = SheetModelId(id);
    let change = SheetModelChange::Delete {
        id,
        row_version: posted.row_version,
    };
    let refusal = match changed(&opened, &lines, change).await {
        Ok(None) => return Redirect::to(&format!("{PAGE}?apagado=1")).into_response(),
        Ok(Some(refusal)) => refusal,
        Err(response) => return *response,
    };
    match stored_model(&lines, id).await {
        Ok(stored) => {
            let typed = Typed::of(&stored.model, stored.row_version);
            form(&state, &opened, Some(id), typed, Some(refusal))
        }
        Err(response) => *response,
    }
}
