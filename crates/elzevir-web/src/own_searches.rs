// SPDX-License-Identifier: GPL-3.0-or-later
//! A visitor's own searches (docs/specs/opac/own-searches.md): the page the browser fills
//! with them, and the library's choice of offering it, a form of its own on the page of
//! what the public sees. The server never has the searches.

use axum::Router;
use axum::extract::{Form, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_web_templates::{OnOrderView, OpacOwnSearches};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::{AppState, render};

/// The page and the form of its choice.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/my-searches", get(page))
        .route("/equipe/admin/visibilidade/minhas-buscas", post(change))
}

impl AppState {
    /// Offers visitors their own searches while the library has them. Call it after the
    /// catalog settings are connected.
    #[must_use]
    pub fn with_own_searches(self) -> Self {
        // A choice that cannot be read offers nothing until the next change.
        let shown = self
            .catalog_settings
            .as_ref()
            .and_then(|store| store.catalog_settings().ok())
            .is_some_and(|settings| settings.own_searches);
        self.inner.i18n.set_own_searches(shown);
        self
    }
}

/// `GET /my-searches` (item 5); 404 while the library does not offer it.
async fn page(State(state): State<AppState>) -> Response {
    let t = &state.inner.i18n;
    if !t.own_searches() {
        return StatusCode::NOT_FOUND.into_response();
    }
    render(&OpacOwnSearches { t })
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(super) fn view(state: &AppState) -> Option<OnOrderView> {
    let store = state.catalog_settings.as_ref()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(OnOrderView {
        row_version: settings.row_version,
        on: settings.own_searches,
        titles: t.get("own-searches-hint"),
        last: last_choice(&changes, CatalogChoiceKey::OwnSearches)
            .map(|last| crate::bin_period::last_text(t, &last)),
    })
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct Fields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    /// `sim` or `nao`.
    #[serde(default)]
    mostra: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/minhas-buscas`: saves the choice, or undoes its last change
/// (item 1).
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Fields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        let choice = match (fields.acao.as_str(), fields.mostra.as_str()) {
            ("salvar", "sim") => CatalogChoice::OwnSearches(true),
            ("salvar", "nao") => CatalogChoice::OwnSearches(false),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::OwnSearches) {
                    Some(last) => last.before,
                    None => return Ok(None),
                }
            }
            _ => return Ok(None),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        let shown = matches!(choice, CatalogChoice::OwnSearches(true));
        store.change(actor, command).map(|()| Some(shown))
    })
    .await;
    match saved {
        Ok(Ok(Some(shown))) => {
            state.inner.i18n.set_own_searches(shown);
            Redirect::to(&format!("{}?feito=minhas-buscas", super::PAGE)).into_response()
        }
        Ok(Ok(None)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            super::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
