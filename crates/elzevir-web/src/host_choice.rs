// SPDX-License-Identifier: GPL-3.0-or-later
//! The dialog that finds the record a "Contained in" row names
//! (docs/specs/catalog/parts-and-host.md, item 21): by title, author, identifier, barcode
//! or record number, as the move dialogs find a destination.

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogReadError, CatalogReader};
use elzevir_app::item_move;
use elzevir_app::listing::CatalogListing;
use elzevir_app::search::SearchIndex;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{HostChoiceDialog, I18n, MoveChoice, MoveRecord};

use crate::item_move::{Destination, MAX_QUERY_CHARS, choices, record};
use crate::new_record::refused;
use crate::{AppState, render};

/// What the dialog reads before it is drawn.
struct Read {
    to: Option<MoveRecord>,
    choices: Vec<MoveChoice>,
}

/// `GET /equipe/acervo/instancia/{id}/obra-principal?para=…`: the body of the dialog, with
/// the record typed or chosen found, or the records the search finds, never the edited
/// Instance.
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(destination): Query<Destination>,
) -> Response {
    answer(state, headers, Some(InstanceId(id)), destination).await
}

/// `GET /equipe/acervo/nova/obra-principal?para=…`: the same dialog for a new family's
/// form (item 23), which leaves out no record.
pub(crate) async fn new_dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(destination): Query<Destination>,
) -> Response {
    answer(state, headers, None, destination).await
}

async fn answer(
    state: AppState,
    headers: HeaderMap,
    edited: Option<InstanceId>,
    destination: Destination,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let query: String = destination
        .para
        .trim()
        .chars()
        .take(MAX_QUERY_CHARS)
        .collect();
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let index = Arc::clone(&state.inner.opac.index);
    let text = query.clone();
    let shared = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let t = &shared.inner.i18n;
        read_choice(&*catalog, &*listing, &*index, t, edited, &text)
    })
    .await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(read) = read else {
        return (StatusCode::NOT_FOUND, "no such instance").into_response();
    };
    let problem = match &read.to {
        None if !query.is_empty() && read.choices.is_empty() => Some("move-not-found"),
        Some(to) if Some(InstanceId(to.id)) == edited => Some("edit-error-host-itself"),
        _ => None,
    };
    let endpoint = match edited {
        Some(id) => format!("/equipe/acervo/instancia/{}/obra-principal", id.0),
        None => "/equipe/acervo/nova/obra-principal".to_owned(),
    };
    render(&HostChoiceDialog {
        t: &state.inner.i18n,
        endpoint,
        to: read.to,
        query,
        problem,
        choices: read.choices,
    })
}

/// The record `query` names, or the records the search finds when it names none
/// exactly, the edited Instance left out; `None` when the edited Instance is gone.
fn read_choice(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    index: &dyn SearchIndex,
    t: &I18n,
    edited: Option<InstanceId>,
    query: &str,
) -> Result<Option<Read>, CatalogReadError> {
    if let Some(instance) = edited
        && catalog.instance(instance)?.is_none()
    {
        return Ok(None);
    }
    let to = if query.is_empty() {
        None
    } else {
        match item_move::destination(listing, query)? {
            Some(found) => record(catalog, found)?,
            None => None,
        }
    };
    let choices = if to.is_none() && !query.is_empty() {
        choices(index, t, query, edited)?
    } else {
        Vec::new()
    };
    Ok(Some(Read { to, choices }))
}
