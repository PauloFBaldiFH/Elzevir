// SPDX-License-Identifier: GPL-3.0-or-later
//! Turning a Hub into a series from the canvas (docs/specs/catalog/series.md, items 5
//! and 6).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::editing::Edit;
use elzevir_app::hub_series::{self, HubToSeries, SeriesVolume, suggested_title};
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::{HubId, WorkId};
use elzevir_web_templates::{HubSeriesDialog, SeriesWorkView};
use serde::Deserialize;

use crate::editing::{apply, authorize, family_page, invalid};
use crate::new_record::refused;
use crate::{AppState, render};

/// Most Works one dialog sends: a Hub with more is refused before it reaches the writer.
const MAX_VOLUMES: usize = 1000;

/// The command, as the dialog sends it.
#[derive(Debug, Deserialize)]
pub(crate) struct SeriesBody {
    /// The Hub's version when the dialog read it.
    version: i64,
    /// The series title.
    title: String,
    /// Each Work of the Hub with its version and number.
    volumes: Vec<VolumeBody>,
}

/// One Work in the dialog's answer.
#[derive(Debug, Deserialize)]
pub(crate) struct VolumeBody {
    work: i64,
    version: i64,
    #[serde(default)]
    enumeration: Option<String>,
}

/// `GET /equipe/acervo/matriz/{id}/serie`: the body of the series dialog (item 5).
pub(crate) async fn dialog(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.series_hub(HubId(id))).await;
    let Ok(Ok(read)) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let Some(hub) = read else {
        return (StatusCode::NOT_FOUND, "no such hub").into_response();
    };
    let t = &state.inner.i18n;
    let title = suggested_title(hub.works.iter().map(|work| work.title.as_str()))
        .unwrap_or_else(|| hub.title.clone());
    let family = hub
        .works
        .first()
        .map(|work| family_page(FamilyHead::Work(work.work)));
    let works = hub
        .works
        .into_iter()
        .map(|work| SeriesWorkView {
            id: work.work.0,
            version: work.version,
            number: t.get_numbers(
                "move-work-number",
                &[("id", u64::try_from(work.work.0).unwrap_or_default())],
            ),
            title: work.title,
        })
        .collect();
    render(&HubSeriesDialog {
        t,
        hub: hub.hub.0,
        version: hub.version,
        hub_title: hub.title,
        title,
        works,
        family,
    })
}

/// `POST /equipe/acervo/matriz/{id}/serie`: `catalog.hub_to_series` (items 6 to 8).
pub(crate) async fn hub_to_series(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<SeriesBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    if body.volumes.len() > MAX_VOLUMES {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    }
    let mut change = HubToSeries {
        hub: HubId(id),
        version: body.version,
        title: body.title,
        volumes: body
            .volumes
            .into_iter()
            .map(|volume| SeriesVolume {
                work: WorkId(volume.work),
                version: volume.version,
                enumeration: volume.enumeration,
            })
            .collect(),
    };
    if let Err(errors) = hub_series::validate(&mut change) {
        return invalid(&state, &errors);
    }
    apply(&state, &session, Edit::HubToSeries(Box::new(change))).await
}
