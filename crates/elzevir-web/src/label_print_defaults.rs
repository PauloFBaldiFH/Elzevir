// SPDX-License-Identifier: GPL-3.0-or-later
//! The printing defaults on the Batches tab (docs/specs/catalog/labels.md, item 65): the
//! default label design and labels sheet the quick prints use, shown to everyone who
//! prints batches and changed with the Labels and cards permission.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::label_batches::LabelBatches;
use elzevir_app::label_printing::PrintDefaults;
use elzevir_app::print_settings::{
    DesignId, PrintSettingsCommand, RowState, SheetId, StoredDesign, StoredSheet,
};
use elzevir_app::staff::Permission;
use elzevir_domain::print_sheet::SheetKind;
use elzevir_web_templates::{I18n, PrintChoice, PrintDefaultsBox};
use serde::Deserialize;

use crate::AppState;
use crate::label_batches::{LIST, open};
use crate::label_designs::{sheet_name, shown_name};
use crate::print_adjustments::submit;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// Where the defaults form posts.
const DEFAULTS: &str = "/equipe/etiquetas/lotes/padroes";

/// The defaults' route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(DEFAULTS, post(save))
}

/// The rows a default may name: in-use ones and the current default (item 18).
pub(crate) fn choices<T>(
    rows: &[T],
    current: Option<i64>,
    offered: impl Fn(&T) -> bool,
    id: impl Fn(&T) -> i64,
    name: impl Fn(&T) -> String,
) -> Vec<PrintChoice> {
    rows.iter()
        .filter(|row| offered(row) || Some(id(row)) == current)
        .map(|row| PrintChoice {
            value: id(row).to_string(),
            label: name(row),
            selected: Some(id(row)) == current,
        })
        .collect()
}

/// The box of the defaults from what was read.
fn defaults_box(
    t: &I18n,
    defaults: PrintDefaults,
    designs: &[StoredDesign],
    sheets: &[StoredSheet],
    editable: bool,
) -> PrintDefaultsBox {
    let current = defaults.design.map(|id| id.0);
    let designs = choices(
        designs,
        current,
        |row| row.state == RowState::InUse,
        |row| row.id.0,
        |row| shown_name(t, row),
    );
    let labels: Vec<&StoredSheet> = sheets
        .iter()
        .filter(|row| row.kind == SheetKind::Labels)
        .collect();
    let sheets = choices(
        &labels,
        defaults.sheet.map(|id| id.0),
        |row| row.state == RowState::InUse,
        |row| row.id.0,
        |row| sheet_name(t, row),
    );
    let chosen = |list: &[PrintChoice]| {
        list.iter().find(|choice| choice.selected).map_or_else(
            || t.get("label-print-defaults-none"),
            |choice| choice.label.clone(),
        )
    };
    PrintDefaultsBox {
        design: chosen(&designs),
        sheet: chosen(&sheets),
        editable,
        designs,
        sheets,
    }
}

/// The defaults as the Batches tab shows them, or `None` when they cannot be read.
pub(crate) async fn shown_defaults(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn LabelBatches>,
) -> Option<PrintDefaultsBox> {
    let settings = state.print_settings.clone()?;
    let read = tokio::task::spawn_blocking(move || {
        let defaults = batches.label_print_defaults().ok()?;
        Some((defaults, settings.designs().ok()?, settings.sheets().ok()?))
    })
    .await
    .ok()
    .flatten()?;
    let (defaults, designs, sheets) = read;
    let editable = session.identity.can(Permission::LabelsAndCards);
    Some(defaults_box(
        &state.inner.i18n,
        defaults,
        &designs,
        &sheets,
        editable,
    ))
}

/// What the defaults form sends.
#[derive(Debug, Deserialize)]
pub(crate) struct Posted {
    csrf: String,
    desenho: i64,
    folha: i64,
}

/// `POST /equipe/etiquetas/lotes/padroes` (item 65): saves the defaults and goes back to
/// the tab, which says what happened.
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, _) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(settings) = state.print_settings.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if !session.identity.can(Permission::LabelsAndCards) {
        return crate::refusal::lacks(&[Permission::LabelsAndCards]);
    }
    let command = PrintSettingsCommand::SetPrintDefaults {
        design: DesignId(posted.desenho),
        sheet: SheetId(posted.folha),
    };
    let query = match submit(&session, settings, command).await {
        Ok(Ok(_)) => "padroes=salvos".to_owned(),
        // The refusal's key names its words; it comes from the app, never from the form.
        Ok(Err(refusal)) => format!("padroes={}", refusal.message_key()),
        Err(response) => return *response,
    };
    Redirect::to(&format!("{LIST}?{query}")).into_response()
}
