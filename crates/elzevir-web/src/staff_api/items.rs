// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items of the library for another system: where each one is, whether it is in, and how
//! many wait for it (docs/specs/operations/staff-api.md, item 23).
//!
//! Koha: `Koha::REST::V1::Items` and `Koha::REST::V1::Biblios::get_items`.

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Json, Response};
use elzevir_app::staff_api_reads::ItemNamed;
use elzevir_domain::catalog::{InstanceId, ItemId};
use serde::{Deserialize, Serialize};

use super::{StaffApi, unavailable};
use crate::AppState;
use crate::api::{ItemJson, error, item_json};

/// An Item with what the public does not see: never who has it, nor the note of the staff.
#[derive(Serialize)]
struct StaffItemJson {
    item: i64,
    instance: i64,
    barcode: Option<String>,
    branch_id: i64,
    #[serde(flatten)]
    seen: ItemJson,
    /// Whether the OPAC shows it.
    public: bool,
    /// How many holds wait for it, the ones any Item of the record serves included.
    holds: u32,
}

#[derive(Serialize)]
struct ItemsJson {
    instance: i64,
    items: Vec<StaffItemJson>,
}

fn not_found() -> Response {
    error(StatusCode::NOT_FOUND, "not_found")
}

/// Every Item of `instance`; `None` when there is no such record.
fn items(
    state: &AppState,
    api: &StaffApi,
    instance: InstanceId,
) -> Result<Option<Vec<StaffItemJson>>, ()> {
    let Some(waiting) = api.reads.waiting(instance).map_err(drop)? else {
        return Ok(None);
    };
    let catalog = &state.inner.opac.catalog;
    let codes = catalog.codes().map_err(drop)?;
    let notes = catalog.item_notes(instance).map_err(drop)?;
    let today = crate::patrons::today(state);
    let mut items = catalog.items(instance).map_err(drop)?;
    let shown = items.iter_mut().map(|item| {
        item.stand_on(today);
        let note = notes.get(&item.id).and_then(|notes| notes.public.clone());
        StaffItemJson {
            item: item.id.0,
            instance: instance.0,
            barcode: item.barcode.clone(),
            branch_id: item.home_branch.0,
            seen: item_json(item, &codes, note),
            public: !waiting.hidden && !item.opac_hidden,
            holds: waiting.of(item.id),
        }
    });
    Ok(Some(shown.collect()))
}

/// `read` off the async runtime, with the ports of the staff API.
async fn read<T: Serialize + Send + 'static>(
    state: AppState,
    read: impl FnOnce(&AppState, &StaffApi) -> Result<Option<T>, ()> + Send + 'static,
) -> Response {
    let Some(api) = state.modules.staff_api().cloned() else {
        return not_found();
    };
    match tokio::task::spawn_blocking(move || read(&state, &api)).await {
        Ok(Ok(Some(body))) => Json(body).into_response(),
        Ok(Ok(None)) => not_found(),
        Ok(Err(())) | Err(_) => unavailable(),
    }
}

/// The one Item named so.
fn one(state: &AppState, api: &StaffApi, named: &ItemNamed) -> Result<Option<StaffItemJson>, ()> {
    let Some((instance, item)) = api.reads.item(named).map_err(drop)? else {
        return Ok(None);
    };
    let items = items(state, api, instance)?.unwrap_or_default();
    Ok(items.into_iter().find(|one| one.item == item.0))
}

/// The body of `POST /api/v1/staff/items/lookup`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Asked {
    barcode: String,
}

/// `POST /api/v1/staff/items/lookup`: a barcode may have any character, so it goes in the body.
pub(super) async fn lookup(
    State(state): State<AppState>,
    asked: Result<Json<Asked>, JsonRejection>,
) -> Response {
    let Ok(Json(Asked { barcode })) = asked else {
        return error(StatusCode::BAD_REQUEST, "bad_request");
    };
    let named = ItemNamed::Barcode(barcode.trim().to_owned());
    read(state, move |state, api| one(state, api, &named)).await
}

/// `GET /api/v1/staff/items/{id}`.
pub(super) async fn item(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(id) = id.parse().map(ItemId) else {
        return not_found();
    };
    read(state, move |state, api| one(state, api, &ItemNamed::Id(id))).await
}

/// `GET /api/v1/staff/instances/{id}/items`.
pub(super) async fn of_instance(State(state): State<AppState>, Path(id): Path<String>) -> Response {
    let Ok(id) = id.parse().map(InstanceId) else {
        return not_found();
    };
    read(state, move |state, api| {
        let items = items(state, api, id)?;
        Ok(items.map(|items| ItemsJson {
            instance: id.0,
            items,
        }))
    })
    .await
}
