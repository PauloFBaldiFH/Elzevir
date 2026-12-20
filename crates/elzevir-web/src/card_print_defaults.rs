// SPDX-License-Identifier: GPL-3.0-or-later
//! The card printing defaults on the Card batches tab
//! (docs/specs/circulation/patron-cards.md, item 45): the default card design and cards
//! sheet the quick card prints use, shown to everyone who keeps card batches and changed
//! with the Labels and cards permission.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::card_batches::{CardBatches, CardPrintDefaults};
use elzevir_app::print_settings::{
    CardDesignId, PrintSettingsCommand, RowState, SheetId, StoredCardDesign, StoredSheet,
};
use elzevir_app::staff::Permission;
use elzevir_domain::print_sheet::SheetKind;
use elzevir_web_templates::{I18n, Notice, PrintChoice, PrintDefaultsBox};
use serde::Deserialize;

use crate::AppState;
use crate::card_batches::{LIST, open};
use crate::card_designs::shown_name;
use crate::circulation::{ok, refused};
use crate::label_designs::sheet_name;
use crate::label_print_defaults::choices;
use crate::print_adjustments::submit;
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// Where the defaults form posts.
const DEFAULTS: &str = "/equipe/etiquetas/lotes/carteirinhas/padroes";

/// The defaults' route.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(DEFAULTS, post(save))
}

/// The notice of what saving the defaults did. Only a refusal key of the labels and cards
/// pages is shown, so the query cannot put other words on the page.
pub(crate) fn notice(t: &I18n, outcome: &str) -> Option<Notice> {
    if outcome == "salvos" {
        return Some(ok(t.get("card-print-defaults-saved")));
    }
    let known = (outcome.starts_with("card-") || outcome.starts_with("print-"))
        && outcome.contains("-error-")
        && t.has(outcome);
    known.then(|| refused(t.get(outcome)))
}

/// The box of the defaults from what was read.
fn defaults_box(
    t: &I18n,
    defaults: CardPrintDefaults,
    designs: &[StoredCardDesign],
    sheets: &[StoredSheet],
    editable: bool,
) -> PrintDefaultsBox {
    let designs = choices(
        designs,
        defaults.design.map(|id| id.0),
        |row| row.state == RowState::InUse,
        |row| row.id.0,
        |row| shown_name(t, row),
    );
    let cards: Vec<&StoredSheet> = sheets
        .iter()
        .filter(|row| row.kind == SheetKind::Cards)
        .collect();
    let sheets = choices(
        &cards,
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

/// The defaults as the Card batches tab shows them, or `None` when they cannot be read.
pub(crate) async fn shown_defaults(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn CardBatches>,
) -> Option<PrintDefaultsBox> {
    let settings = state.print_settings.clone()?;
    let (defaults, designs, sheets) = tokio::task::spawn_blocking(move || {
        let defaults = batches.card_print_defaults().ok()?;
        Some((
            defaults,
            settings.card_designs().ok()?,
            settings.sheets().ok()?,
        ))
    })
    .await
    .ok()
    .flatten()?;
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

/// `POST /equipe/etiquetas/lotes/carteirinhas/padroes` (item 45): saves the defaults and
/// goes back to the tab, which says what happened.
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
    let command = PrintSettingsCommand::SetCardPrintDefaults {
        design: CardDesignId(posted.desenho),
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
