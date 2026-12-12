// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an Item to another Instance from the canvas (docs/specs/catalog/moving.md,
//! items 10 to 13).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogReadError, CatalogReader};
use elzevir_app::editing::Edit;
use elzevir_app::item_move::{self, ItemMove, MovingItem};
use elzevir_app::listing::CatalogListing;
use elzevir_app::search::SearchIndex;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_web_templates::{I18n, ItemMoveDialog, MoveChoice, MoveRecord};
use serde::Deserialize;

use crate::catalog::imprint;
use crate::editing::{apply, authorize};
use crate::move_search::{self, MAX_CHOICES};
use crate::new_record::refused;
use crate::{AppState, render};

/// Longest destination text read; a barcode, an ISBN or a record number is shorter.
pub(crate) const MAX_QUERY_CHARS: usize = 64;

/// The destination typed or dropped.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct Destination {
    /// A barcode, an ISBN, a record number or `bf:Instance/{id}`.
    #[serde(default)]
    pub(crate) para: String,
}

/// The move command, as the dialog sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct MoveBody {
    /// The Item's version when the dialog read it.
    version: i64,
    /// The destination Instance.
    to: i64,
}

/// What the dialog reads before it is drawn.
struct Read {
    item: MovingItem,
    from: MoveRecord,
    to: Option<MoveRecord>,
    choices: Vec<MoveChoice>,
}

/// `GET /equipe/acervo/exemplar/{id}/mover?para=…`: the body of the move dialog, with
/// the destination resolved (items 11 and 12).
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(destination): Query<Destination>,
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
        read_move(&*catalog, &*listing, &*index, t, ItemId(id), &text)
    })
    .await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(read) = read else {
        return (StatusCode::NOT_FOUND, "no such item").into_response();
    };
    let problem = match &read.to {
        None if !query.is_empty() && read.choices.is_empty() => Some("move-not-found"),
        Some(to) if to.id == read.from.id => Some("move-already-there"),
        _ => None,
    };
    render(&ItemMoveDialog {
        t: &state.inner.i18n,
        item: read.item.item.0,
        version: read.item.version,
        barcode: read.item.barcode,
        call_number: read.item.call_number,
        from: read.from,
        to: read.to,
        query,
        problem,
        holds: u64::try_from(read.item.holds).unwrap_or(u64::MAX),
        choices: read.choices,
    })
}

/// The Item, its Instance and the destination, or the records the search finds when the
/// text names none exactly; `None` when the Item is gone.
fn read_move(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    index: &dyn SearchIndex,
    t: &I18n,
    item: ItemId,
    query: &str,
) -> Result<Option<Read>, CatalogReadError> {
    let Some(moving) = catalog.moving_item(item)? else {
        return Ok(None);
    };
    let Some(from) = record(catalog, moving.instance)? else {
        return Ok(None);
    };
    let to = if query.is_empty() {
        None
    } else {
        match item_move::destination(listing, query)? {
            Some(instance) => record(catalog, instance)?,
            None => None,
        }
    };
    let choices = if to.is_none() && !query.is_empty() {
        choices(index, t, query, Some(moving.instance))?
    } else {
        Vec::new()
    };
    Ok(Some(Read {
        item: moving,
        from,
        to,
        choices,
    }))
}

/// Up to [`MAX_CHOICES`] Instances the search finds, other than `own`.
pub(crate) fn choices(
    index: &dyn SearchIndex,
    t: &I18n,
    query: &str,
    own: Option<InstanceId>,
) -> Result<Vec<MoveChoice>, CatalogReadError> {
    Ok(move_search::hits(index, query)?
        .into_iter()
        .filter(|hit| Some(hit.instance) != own)
        .take(MAX_CHOICES)
        .map(|hit| {
            let detail = [hit.main_contributor, hit.date]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            MoveChoice {
                value: format!("bf:Instance/{}", hit.instance.0),
                title: hit.title,
                detail: (!detail.is_empty()).then_some(detail),
                number: t.get_numbers(
                    "move-record",
                    &[("id", u64::try_from(hit.instance.0).unwrap_or_default())],
                ),
            }
        })
        .collect())
}

/// The Instance `id` as the dialogs show it; `None` when it does not exist.
pub(crate) fn record(
    catalog: &dyn CatalogReader,
    id: InstanceId,
) -> Result<Option<MoveRecord>, CatalogReadError> {
    Ok(catalog.instance(id)?.map(|view| MoveRecord {
        id: id.0,
        imprint: imprint(
            view.place.as_deref(),
            view.publisher.as_deref(),
            view.date.as_deref(),
        ),
        title: view.title,
    }))
}

/// `POST /equipe/acervo/exemplar/{id}/mover`: `catalog.move_item` (items 1 to 8 and 13).
pub(crate) async fn move_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MoveBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let movement = ItemMove {
        item: ItemId(id),
        version: body.version,
        to: InstanceId(body.to),
    };
    apply(&state, &session, Edit::MoveItem(movement)).await
}
