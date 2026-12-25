// SPDX-License-Identifier: GPL-3.0-or-later
//! Who may report a mistake in a record (docs/specs/opac/record-reports.md, item 1): a form
//! of its own on the page of what the public sees.

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::record_reports::WhoReports;
use elzevir_web_templates::{I18n, WhoReportsView};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::{AppState, opac_rules};

/// The address of the form.
pub(crate) const PATH: &str = "/equipe/admin/visibilidade/erros";

/// The Fluent key of an option of the choice.
pub(crate) const fn option_key(who: WhoReports) -> &'static str {
    match who {
        WhoReports::Nobody => "record-reports-option-nobody",
        WhoReports::Patrons => "record-reports-option-patrons",
        WhoReports::Anyone => "record-reports-option-anyone",
    }
}

/// The value in a word or two, as the History says it.
pub(crate) fn value_text(t: &I18n, who: WhoReports) -> String {
    t.get(match who {
        WhoReports::Nobody => "record-reports-value-nobody",
        WhoReports::Patrons => "record-reports-value-patrons",
        WhoReports::Anyone => "record-reports-value-anyone",
    })
}

/// The form of the choice; `None` when it cannot be read. It reads the database, so it is
/// called where blocking is allowed.
pub(crate) fn view(state: &AppState) -> Option<WhoReportsView> {
    let store = state.catalog_settings.as_ref()?;
    let waiting = state.record_reports()?.waiting_reports().ok()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    Some(WhoReportsView {
        row_version: settings.row_version,
        options: WhoReports::ALL
            .into_iter()
            .map(|who| {
                let chosen = who == settings.record_reports;
                (who.as_str(), t.get(option_key(who)), chosen)
            })
            .collect(),
        waiting: t.get_numbers("record-reports-total", &[("count", waiting)]),
        last: last_choice(&changes, CatalogChoiceKey::RecordReports)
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
    #[serde(default)]
    quem: String,
    /// The button: `salvar` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/erros`: saves the choice, or undoes its last change.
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
        let choice = match (fields.acao.as_str(), WhoReports::from_text(&fields.quem)) {
            ("salvar", Some(who)) => CatalogChoice::RecordReports(who),
            // What the last change replaced: another change since raised the version.
            ("desfazer", _) => {
                match last_choice(&store.choice_changes()?, CatalogChoiceKey::RecordReports) {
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
        Ok(Ok(true)) => Redirect::to(&format!("{}?feito=erros", opac_rules::PAGE)).into_response(),
        Ok(Ok(false)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = state.inner.i18n.get("opac-on-order-error-stale");
            opac_rules::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
