// SPDX-License-Identifier: GPL-3.0-or-later
//! "Delete Item" in the Item grid: the same deletion as the batch's, for the grid's
//! current row (docs/specs/catalog/item-batches.md, item 30).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogOutput, CatalogReader};
use elzevir_app::editing::{Edit, EditFailed};
use elzevir_app::item_deletion::{DeletedResult, ItemDeletion};
use elzevir_app::items::ItemGridSource;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_web_templates::I18n;
use serde::{Deserialize, Serialize};

use crate::AppState;
use crate::editing::CSRF_HEADER;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;

/// What the grid sends: the Instance's version when the grid read it.
#[derive(Debug, Deserialize)]
pub(crate) struct DeleteBody {
    version: i64,
}

/// The answer for one Item.
#[derive(Debug, Serialize)]
struct Answer {
    /// `deleted`, `refused` or `gone`.
    result: &'static str,
    /// The refusal's name (`on-loan`), when refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
    /// The Instance's version after the deletion, so the grid can still save.
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<i64>,
    /// What the grid shows.
    message: String,
}

/// The version the grid read is no longer the record's.
#[derive(Debug, Serialize)]
struct Stale {
    current: i64,
}

/// What the store says before the command.
enum Before {
    /// No such Instance.
    Missing,
    /// The record changed since the grid read it.
    Stale(i64),
    /// The Item is not, or no longer, one of the Instance's.
    Gone,
    /// The Item can be sent.
    Ready,
}

/// `POST /equipe/acervo/instancia/{id}/exemplares/{item}/exclusao`: deletes the grid's
/// current Item with the batch's command and refusals, after the version check that
/// saving the grid has too (items.md, item 4).
pub(crate) async fn delete_item(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, item)): Path<(i64, i64)>,
    Json(body): Json<DeleteBody>,
) -> Response {
    let session = match deleter(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let instance = InstanceId(id);
    let item = ItemId(item);
    let t = &state.inner.i18n;
    match before(&state, instance, item, body.version).await {
        Err(status) => return status.into_response(),
        Ok(Before::Missing) => return (StatusCode::NOT_FOUND, "no such record").into_response(),
        Ok(Before::Stale(current)) => {
            return (StatusCode::CONFLICT, Json(Stale { current })).into_response();
        }
        Ok(Before::Gone) => return answer(StatusCode::OK, gone(t)),
        Ok(Before::Ready) => {}
    }
    let Ok(deletion) = ItemDeletion::new(vec![item]) else {
        // One Item is never an empty or a too long list.
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || editor.apply(actor, Edit::DeleteItems(deletion))).await;
    let result = match outcome {
        Ok(Ok(CatalogOutput::ItemsDeleted(deleted))) => {
            match deleted
                .items
                .into_iter()
                .find(|outcome| outcome.item == item)
            {
                Some(outcome) => outcome.result,
                None => DeletedResult::Gone,
            }
        }
        Ok(Ok(_) | Err(EditFailed::Refused(_))) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, "unexpected answer").into_response();
        }
        Ok(Err(EditFailed::Busy | EditFailed::Unavailable(_))) | Err(_) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
    };
    match result {
        DeletedResult::Deleted => {
            let version = version_now(&state, instance).await;
            answer(
                StatusCode::OK,
                Answer {
                    result: "deleted",
                    reason: None,
                    version,
                    message: t.get("items-delete-done"),
                },
            )
        }
        DeletedResult::Refused(refusal) => answer(
            StatusCode::UNPROCESSABLE_ENTITY,
            Answer {
                result: "refused",
                reason: Some(refusal.name()),
                version: None,
                message: t.get_with(
                    "items-delete-refused",
                    "reason",
                    &t.get(&format!("item-batches-refusal-{}", refusal.name())),
                ),
            },
        ),
        DeletedResult::Gone => answer(StatusCode::OK, gone(t)),
    }
}

/// The session that may delete Items, with the page's token: 401 without a session, 403
/// without the token or the permission (item 22).
fn deleter(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, StatusCode> {
    let Some(session) = current_session(state, headers) else {
        return Err(StatusCode::UNAUTHORIZED);
    };
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default();
    if !tokens_match(&session.csrf, token) || !session.identity.can(Permission::DeleteItems) {
        return Err(StatusCode::FORBIDDEN);
    }
    Ok(session)
}

/// The record's version and whether the Item is still one of its Items.
async fn before(
    state: &AppState,
    instance: InstanceId,
    item: ItemId,
    version: i64,
) -> Result<Before, StatusCode> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let items = Arc::clone(&state.inner.staff_ports.items);
    let read = tokio::task::spawn_blocking(move || {
        read_before(&*catalog, &*items, instance, item, version)
    })
    .await;
    match read {
        Ok(Some(before)) => Ok(before),
        Ok(None) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// [`before`] on the reading ports; `None` when they fail.
fn read_before(
    catalog: &dyn CatalogReader,
    items: &dyn ItemGridSource,
    instance: InstanceId,
    item: ItemId,
    version: i64,
) -> Option<Before> {
    let Some(view) = catalog.instance(instance).ok()? else {
        return Some(Before::Missing);
    };
    if view.version != version {
        return Some(Before::Stale(view.version));
    }
    let rows = items.grid_items(instance).ok()?;
    Some(if rows.iter().any(|row| row.id == item) {
        Before::Ready
    } else {
        Before::Gone
    })
}

/// The record's version after the deletion; `None` when it cannot be read, and the grid
/// then reports a stale version at its next save.
async fn version_now(state: &AppState, instance: InstanceId) -> Option<i64> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.instance(instance)).await;
    match read {
        Ok(Ok(Some(view))) => Some(view.version),
        Ok(Ok(None) | Err(_)) | Err(_) => None,
    }
}

/// The answer when the Item no longer exists in this record.
fn gone(t: &I18n) -> Answer {
    Answer {
        result: "gone",
        reason: None,
        version: None,
        message: t.get("items-delete-gone"),
    }
}

fn answer(status: StatusCode, answer: Answer) -> Response {
    (status, Json(answer)).into_response()
}
