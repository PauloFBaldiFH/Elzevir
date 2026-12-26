// SPDX-License-Identifier: GPL-3.0-or-later
//! Looking for the title of a record in other catalogs, and the group of the appearance
//! page that chooses them (docs/specs/opac/title-elsewhere.md).

use std::sync::{Arc, PoisonError};

use axum::Router;
use axum::extract::{RawForm, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use elzevir_app::appearance::AppearanceCommand;
use elzevir_domain::elsewhere::Place;
use elzevir_web_templates::{ContentChoice, ElsewhereLink, url_encode};

use crate::AppState;
use crate::appearance::{Shown, after, open, stored};
use crate::found_by::Told;
use crate::security::tokens_match;

/// The address of the form.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route("/equipe/admin/aparencia/outros-catalogos", post(save))
}

impl AppState {
    fn elsewhere(&self) -> Arc<[Place]> {
        // A writer that panicked left a whole value behind: the next change replaces it.
        let kept = self.inner.elsewhere.read();
        Arc::clone(&kept.unwrap_or_else(PoisonError::into_inner))
    }

    /// Leads the records to `places` from the next request on.
    pub(crate) fn lead_elsewhere(&self, places: &[Place]) {
        let kept = self.inner.elsewhere.write();
        *kept.unwrap_or_else(PoisonError::into_inner) = Arc::from(places);
    }

    /// The links that look for the record that `told` tells of in each place (item 1).
    pub(crate) fn elsewhere_links(&self, told: &Told) -> Vec<ElsewhereLink> {
        let (title, author) = told.sought();
        self.elsewhere()
            .iter()
            .map(|place| ElsewhereLink {
                name: place.name(),
                address: place.address(title, author, url_encode),
            })
            .collect()
    }
}

/// The places as the appearance page shows them: as chosen now, or as `kept`.
pub(crate) fn group(chosen: Option<&[Place]>, kept: &[Place]) -> Vec<ContentChoice> {
    let chosen = chosen.unwrap_or(kept);
    Place::ALL
        .into_iter()
        .map(|place| ContentChoice {
            value: place.value().to_owned(),
            label: place.name().to_owned(),
            selected: chosen.contains(&place),
        })
        .collect()
}

/// `POST /equipe/admin/aparencia/outros-catalogos`: saves the places (item 5).
async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    RawForm(body): RawForm,
) -> Response {
    let Ok(fields) = serde_urlencoded::from_bytes::<Vec<(String, String)>>(&body) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (session, settings) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let (mut token, mut row_version, mut places) = (String::new(), 0, Vec::new());
    for (name, value) in fields {
        match name.as_str() {
            "csrf" => token = value,
            // A version that is no number is of no page: the store finds it stale.
            "row_version" => row_version = value.parse().unwrap_or(0),
            "place" => places.extend(Place::from_value(&value)),
            _ => {}
        }
    }
    if !tokens_match(&session.csrf, &token) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let appearance = match stored(&settings).await {
        Ok(appearance) => appearance,
        Err(response) => return *response,
    };
    let shown = Shown {
        row_version,
        elsewhere: Some(places.clone()),
        ..Shown::of(&appearance)
    };
    let command = AppearanceCommand::Elsewhere {
        places,
        row_version,
    };
    after(
        &state,
        &session,
        &settings,
        command,
        Some(shown),
        "outros-catalogos",
    )
    .await
}
