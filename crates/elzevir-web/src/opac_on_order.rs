// SPDX-License-Identifier: GPL-3.0-or-later
//! The copies of a title that are on the way (docs/specs/acquisitions/orders.md, item 24a):
//! what the OPAC says of them, and the library's choice of saying it, a form of its own on
//! the page of what the public sees.

use std::collections::BTreeMap;

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::OnOrderView;
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::{AppState, opac_rules};

/// What the public reads of the copies of `records` on the way, for the records with some.
/// What cannot be read is left out, as the record stays readable. It reads the database, so
/// it is called where blocking is allowed.
pub(crate) fn texts(state: &AppState, records: &[InstanceId]) -> BTreeMap<i64, String> {
    let Some(lines) = &state.order_lines else {
        return BTreeMap::new();
    };
    let t = &state.inner.i18n;
    lines
        .shown_on_the_way(records)
        .unwrap_or_default()
        .into_iter()
        .map(|(record, copies)| {
            let text = t.get_numbers("opac-on-the-way", &[("count", copies)]);
            (record.0, text)
        })
        .collect()
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(crate) fn view(state: &AppState) -> Option<OnOrderView> {
    let store = state.catalog_settings.as_ref()?;
    let titles = state.order_lines.as_ref()?.titles_on_the_way().ok()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(OnOrderView {
        row_version: settings.row_version,
        on: settings.opac_on_order,
        titles: t.get_numbers("opac-on-order-titles", &[("count", titles)]),
        last: last_choice(&changes, CatalogChoiceKey::OpacOnOrder)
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

/// `POST /equipe/admin/visibilidade/a-caminho`: saves the choice, or undoes its last change.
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
            ("salvar", "sim") => CatalogChoice::OpacOnOrder(true),
            ("salvar", "nao") => CatalogChoice::OpacOnOrder(false),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::OpacOnOrder) {
                    Some(last) => last.before,
                    None => return Ok(false),
                }
            }
            _ => return Ok(false),
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        store.change(actor, command).map(|()| true)
    })
    .await;
    match saved {
        Ok(Ok(true)) => {
            Redirect::to(&format!("{}?feito=a-caminho", opac_rules::PAGE)).into_response()
        }
        Ok(Ok(false)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            opac_rules::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
