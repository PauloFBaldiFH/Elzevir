// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog settings page and the barcode format in force
//! (docs/specs/catalog/automatic-barcodes.md, items 16 to 18).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog_settings::{
    CatalogSettings, CatalogSettingsCommand, CatalogSettingsError, CatalogSettingsRefusal,
    CatalogSettingsStore, NextBarcode,
};
use elzevir_app::staff::Permission;
use elzevir_domain::barcode::AutoBarcode;
use elzevir_domain::barcode_format::AutomaticRefusal;
use elzevir_web_templates::{BarcodeFormatChoice, I18n, StaffCatalogSettings};
use serde::Deserialize;

use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

const PAGE: &str = "/equipe/admin/catalogo";

/// The barcode format in force: the one saved on the page, else `elzevir.toml`'s
/// (item 16), read when a barcode is given (item 18). Without the settings store, the
/// file's.
///
/// # Errors
/// 503 when the settings cannot be read.
pub(crate) async fn auto_barcode(state: &AppState) -> Result<AutoBarcode, Box<Response>> {
    let file = state.inner.config.auto_barcode;
    let Some(store) = state.catalog_settings.clone() else {
        return Ok(file);
    };
    match tokio::task::spawn_blocking(move || store.catalog_settings()).await {
        Ok(Ok(settings)) => Ok(settings.auto_barcode_or(file)),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Whether the staff bar offers the page.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.catalog_settings.is_some() && session.identity.can(Permission::Administration)
}

/// The signed-in administrator and the settings, or the answer that ends the request.
fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CatalogSettingsStore>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(store) = state.catalog_settings.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Administration) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, store))
}

const fn label_key(format: AutoBarcode) -> &'static str {
    match format {
        AutoBarcode::Off => "barcode-format-off",
        AutoBarcode::Incremental => "barcode-format-incremental",
        AutoBarcode::Annual => "barcode-format-annual",
        AutoBarcode::BranchYearMonth => "barcode-format-branch",
        AutoBarcode::Ean13 => "barcode-format-ean13",
    }
}

const fn hint_key(format: AutoBarcode) -> &'static str {
    match format {
        AutoBarcode::Off => "barcode-format-off-hint",
        AutoBarcode::Incremental => "barcode-format-incremental-hint",
        AutoBarcode::Annual => "barcode-format-annual-hint",
        AutoBarcode::BranchYearMonth => "barcode-format-branch-hint",
        AutoBarcode::Ean13 => "barcode-format-ean13-hint",
    }
}

/// What a format gives now, as read, and whether it names a problem.
fn next_text(t: &I18n, next: &Result<Option<String>, AutomaticRefusal>) -> (String, bool) {
    match next {
        Ok(Some(barcode)) => (
            t.get_with("catalog-settings-next", "barcode", barcode),
            false,
        ),
        Ok(None) => (t.get("catalog-settings-next-none"), false),
        Err(refusal) => {
            let key = match refusal {
                AutomaticRefusal::NoPrefix => "catalog-settings-next-no-prefix",
                AutomaticRefusal::Exhausted => "catalog-settings-next-exhausted",
                AutomaticRefusal::AllTaken => "catalog-settings-next-all-taken",
            };
            (t.get(key), true)
        }
    }
}

/// The settings and what each format gives today, read together.
async fn read(
    state: &AppState,
    store: &Arc<dyn CatalogSettingsStore>,
) -> Result<(CatalogSettings, Vec<NextBarcode>), Box<Response>> {
    let store = Arc::clone(store);
    let today = crate::circulation::now(state).date();
    // The branch format's preview waits for the branches' prefixes (part d3).
    let read = move || -> Result<_, CatalogSettingsError> {
        Ok((store.catalog_settings()?, store.next_barcodes(today, None)?))
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(read)) => Ok(read),
        _ => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// Draws the page with `chosen` selected.
fn page(
    state: &AppState,
    session: &ActiveSession,
    (settings, next): &(CatalogSettings, Vec<NextBarcode>),
    chosen: AutoBarcode,
    notice: Option<String>,
    refused: Option<(StatusCode, String)>,
) -> Response {
    let t = &state.inner.i18n;
    let file = state.inner.config.auto_barcode;
    let formats = next
        .iter()
        .map(|next| {
            let (text, warns) = next_text(t, &next.next);
            BarcodeFormatChoice {
                value: next.format.as_str(),
                label: t.get(label_key(next.format)),
                hint: t.get(hint_key(next.format)),
                next: text,
                warns,
                selected: next.format == chosen,
            }
        })
        .collect();
    let from_file = settings.auto_barcode.is_none().then(|| {
        t.get_with(
            "catalog-settings-from-file",
            "format",
            &t.get(label_key(file)),
        )
    });
    let status = refused
        .as_ref()
        .map_or(StatusCode::OK, |(status, _)| *status);
    let body = render(&StaffCatalogSettings {
        t,
        csrf: &session.csrf,
        formats,
        row_version: settings.row_version,
        from_file,
        notice,
        refused: refused.map(|(_, message)| message),
    });
    (status, body).into_response()
}

/// Query string of the page: what the last change did.
#[derive(Deserialize)]
pub(crate) struct PageParams {
    #[serde(default)]
    feito: Option<String>,
}

/// `GET /equipe/admin/catalogo`: the form (item 17).
pub(crate) async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<PageParams>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let read = match read(&state, &store).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let chosen = read.0.auto_barcode_or(state.inner.config.auto_barcode);
    let notice = (params.feito.as_deref() == Some("salvo"))
        .then(|| state.inner.i18n.get("catalog-settings-saved"));
    page(&state, &session, &read, chosen, notice, None)
}

/// The fields the form posts.
#[derive(Deserialize)]
pub(crate) struct SettingsFields {
    #[serde(default)]
    csrf: String,
    #[serde(default)]
    row_version: i64,
    #[serde(default)]
    auto_barcode: String,
}

/// `POST /equipe/admin/catalogo`: saves the format over the version read (item 17).
pub(crate) async fn save(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<SettingsFields>,
) -> Response {
    let (session, store) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(format) = AutoBarcode::from_name(&fields.auto_barcode) else {
        return match read(&state, &store).await {
            Ok(read) => {
                let chosen = read.0.auto_barcode_or(state.inner.config.auto_barcode);
                let message = t.get("catalog-settings-error-format");
                page(
                    &state,
                    &session,
                    &read,
                    chosen,
                    None,
                    Some((StatusCode::UNPROCESSABLE_ENTITY, message)),
                )
            }
            Err(response) => *response,
        };
    };
    let command = CatalogSettingsCommand::Save {
        auto_barcode: format,
        row_version: fields.row_version,
    };
    let writer = Arc::clone(&store);
    let actor = session.identity.id;
    let result = tokio::task::spawn_blocking(move || writer.change(actor, command))
        .await
        .unwrap_or_else(|error| Err(CatalogSettingsError::Unavailable(error.to_string())));
    match result {
        Ok(()) => Redirect::to(&format!("{PAGE}?feito=salvo")).into_response(),
        Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale)) => {
            // The form comes back with the stored version and the choice kept, so saving
            // again replaces what the other person saved.
            match read(&state, &store).await {
                Ok(read) => page(
                    &state,
                    &session,
                    &read,
                    format,
                    None,
                    Some((
                        StatusCode::UNPROCESSABLE_ENTITY,
                        t.get("catalog-settings-error-stale"),
                    )),
                ),
                Err(response) => *response,
            }
        }
        Err(CatalogSettingsError::Busy | CatalogSettingsError::Unavailable(_)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}
