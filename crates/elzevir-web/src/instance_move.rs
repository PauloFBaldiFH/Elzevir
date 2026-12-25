// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an Instance to another Work from the canvas (docs/specs/catalog/moving.md,
//! items 23 to 26).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{CatalogReadError, CatalogReader};
use elzevir_app::editing::Edit;
use elzevir_app::instance_move::{self, EmptiedWork, InstanceMove, MoveWork, MovingInstance};
use elzevir_app::listing::CatalogListing;
use elzevir_app::lone_works::LoneWorkIndex;
use elzevir_app::search::SearchIndex;
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_web_templates::{InstanceMoveDialog, MoveChoice, MoveWorkView};
use serde::Deserialize;

use crate::catalog::imprint;
use crate::editing::{apply, authorize, family_page};
use crate::item_move::{Destination, MAX_QUERY_CHARS};
use crate::move_search::{self, MAX_CHOICES};
use crate::new_record::refused;
use crate::{AppState, render};

/// The move command, as the dialog sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct MoveBody {
    /// The Instance's version when the dialog read it.
    version: i64,
    /// The destination Work.
    to: i64,
    /// The answer to "Remove the Work?"; absent when the dialog did not ask.
    #[serde(default)]
    emptied: Option<EmptiedWork>,
}

/// What the dialog reads before it is drawn.
struct Read {
    instance: MovingInstance,
    to: Option<MoveWork>,
    choices: Vec<MoveWork>,
}

/// `GET /equipe/acervo/instancia/{id}/mover?para=…`: the body of the move dialog, with
/// the destination Work resolved (items 24 and 25).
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
    let lone = state.lone_works.clone();
    let text = query.clone();
    let read = tokio::task::spawn_blocking(move || {
        let index = (&*index, lone.as_deref());
        read_move(&*catalog, &*listing, index, InstanceId(id), &text)
    })
    .await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(Read {
        instance,
        to,
        choices,
    }) = read
    else {
        return (StatusCode::NOT_FOUND, "no such instance").into_response();
    };
    let problem = match &to {
        None if !query.is_empty() && choices.is_empty() => Some("move-work-not-found"),
        Some(to) if to.id == instance.from.id => Some("move-instance-already-there"),
        _ => None,
    };
    let t = &state.inner.i18n;
    let choices = choices
        .into_iter()
        .map(|work| MoveChoice {
            value: format!("bf:Work/{}", work.id.0),
            number: t.get_numbers(
                "move-work-number",
                &[("id", u64::try_from(work.id.0).unwrap_or_default())],
            ),
            title: work.title,
            detail: work.agent,
        })
        .collect();
    render(&InstanceMoveDialog {
        t,
        instance: instance.instance.0,
        version: instance.version,
        imprint: imprint(
            instance.place.as_deref(),
            instance.publisher.as_deref(),
            instance.date.as_deref(),
        ),
        title: instance.title,
        items: u64::try_from(instance.items).unwrap_or(u64::MAX),
        family: to.as_ref().map(destination_page),
        from: view(instance.from),
        to: to.map(view),
        query,
        problem,
        last: instance.last,
        related: instance.related,
        choices,
    })
}

/// The Instance and the destination Work, or the Works the search finds when the text
/// names none exactly; `None` when the Instance is gone.
fn read_move(
    catalog: &dyn CatalogReader,
    listing: &dyn CatalogListing,
    (index, lone): (&dyn SearchIndex, Option<&dyn LoneWorkIndex>),
    instance: InstanceId,
    query: &str,
) -> Result<Option<Read>, CatalogReadError> {
    let Some(moving) = catalog.moving_instance(instance)? else {
        return Ok(None);
    };
    let to = if query.is_empty() {
        None
    } else {
        match instance_move::destination(listing, catalog, query)? {
            Some(work) => catalog.move_work(work)?,
            None => None,
        }
    };
    let choices = if to.is_none() && !query.is_empty() {
        let found = choices(catalog, index, query, moving.from.id)?;
        crate::lone_works::beside(lone, catalog, query, MAX_CHOICES, found)?
    } else {
        Vec::new()
    };
    Ok(Some(Read {
        instance: moving,
        to,
        choices,
    }))
}

/// Up to [`MAX_CHOICES`] Works of the Instances the search finds, each once, in the order
/// of their best Instance, other than the Instance's own Work.
fn choices(
    catalog: &dyn CatalogReader,
    index: &dyn SearchIndex,
    query: &str,
    own: WorkId,
) -> Result<Vec<MoveWork>, CatalogReadError> {
    let mut works: Vec<WorkId> = Vec::new();
    for hit in move_search::hits(index, query)? {
        if hit.work != own && !works.contains(&hit.work) {
            works.push(hit.work);
        }
    }
    let mut found = Vec::new();
    for work in works.into_iter().take(MAX_CHOICES) {
        found.extend(catalog.move_work(work)?);
    }
    Ok(found)
}

fn view(work: MoveWork) -> MoveWorkView {
    MoveWorkView {
        id: work.id.0,
        title: work.title,
        agent: work.agent,
    }
}

/// The listing page that opens the destination's family after the move (item 25).
pub(crate) fn destination_page(work: &MoveWork) -> String {
    family_page(work.family)
}

/// `POST /equipe/acervo/instancia/{id}/mover`: `catalog.move_instance` (items 14 to 21
/// and 26).
pub(crate) async fn move_instance(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<MoveBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let movement = InstanceMove {
        instance: InstanceId(id),
        version: body.version,
        to: WorkId(body.to),
        emptied: body.emptied.unwrap_or(EmptiedWork::Keep),
    };
    apply(&state, &session, Edit::MoveInstance(movement)).await
}
