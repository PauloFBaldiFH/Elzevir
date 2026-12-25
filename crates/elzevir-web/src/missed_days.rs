// SPDX-License-Identifier: GPL-3.0-or-later
//! For how many days the searches of the public without a result are kept
//! (docs/specs/opac/searches-without-result.md, items 19 to 22): a form of its own on the
//! page of what the public sees.

use axum::Form;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::catalog_settings::{
    CatalogChoice, CatalogChoiceKey, CatalogSettingsCommand, CatalogSettingsError,
    CatalogSettingsRefusal, last_choice,
};
use elzevir_app::missed_searches::KeptDays;
use elzevir_web_templates::{I18n, MissedDaysView};
use serde::Deserialize;

use crate::catalog_settings::open;
use crate::security::tokens_match;
use crate::{AppState, opac_rules};

/// The address of the form.
pub(crate) const PATH: &str = "/equipe/admin/visibilidade/buscas";

/// "180 days", or that nothing is counted.
pub(crate) fn period_text(t: &I18n, days: KeptDays) -> String {
    match days.get() {
        0 => t.get("missed-days-none"),
        days => t.get_numbers("bin-period-days", &[("count", u64::from(days))]),
    }
}

/// The form of the choice, with what the period `asked` would delete; `None` when it cannot
/// be read. It reads the database, so it is called where blocking is allowed.
pub(crate) fn view(state: &AppState, asked: Option<KeptDays>) -> Option<MissedDaysView> {
    let store = state.catalog_settings.as_ref()?;
    let book = state.missed_book()?;
    let settings = store.catalog_settings().ok()?;
    let changes = store.choice_changes().ok()?;
    let t = &state.inner.i18n;
    let in_force = settings.missed_days_in_force();
    let source = if settings.missed_search_days.is_some() {
        "missed-days-source-library"
    } else {
        "missed-days-source-default"
    };
    let preview = asked.and_then(|days| {
        let first = days.first_day(crate::patrons::today(state));
        let terms = book.missed_before(first).ok()?;
        let text = t.get_numbers("missed-days-preview", &[("count", terms)]);
        Some(format!("{}: {text}", period_text(t, days)))
    });
    Some(MissedDaysView {
        row_version: settings.row_version,
        days: asked.unwrap_or(in_force).get(),
        most: KeptDays::MOST,
        source: t.get_with(source, "value", &period_text(t, in_force)),
        saved: settings.missed_search_days.is_some(),
        preview,
        last: last_choice(&changes, CatalogChoiceKey::MissedSearchDays)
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
    dias: String,
    /// The button: `previa`, `salvar`, `padrao` or `desfazer`.
    #[serde(default)]
    acao: String,
}

/// `POST /equipe/admin/visibilidade/buscas`: previews, saves, empties or undoes the choice.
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
    let t = &state.inner.i18n;
    let days = fields.dias.trim().parse().ok().and_then(KeptDays::new);
    let choice = match (fields.acao.as_str(), days) {
        ("previa" | "salvar", None) => {
            let most = KeptDays::MOST.to_string();
            let message = t.get_with("missed-days-error-days", "most", &most);
            return opac_rules::refused_page(&state, &headers, message).await;
        }
        ("previa", Some(days)) => {
            let address = format!("{}?dias={}#buscas", opac_rules::PAGE, days.get());
            return Redirect::to(&address).into_response();
        }
        ("salvar", Some(days)) => Some(CatalogChoice::MissedSearchDays(Some(days))),
        ("padrao", _) => Some(CatalogChoice::MissedSearchDays(None)),
        ("desfazer", _) => None,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let row_version = fields.row_version;
    let saved = tokio::task::spawn_blocking(move || {
        // What the last change replaced: another change since raised the version.
        let choice = match choice {
            Some(choice) => choice,
            None => match last_choice(&store.choice_changes()?, CatalogChoiceKey::MissedSearchDays)
            {
                Some(last) => last.before,
                None => return Ok(false),
            },
        };
        let command = CatalogSettingsCommand::Choose {
            choice,
            row_version,
        };
        store.change(actor, command).map(|()| true)
    })
    .await;
    match saved {
        Ok(Ok(true)) => Redirect::to(&format!("{}?feito=buscas", opac_rules::PAGE)).into_response(),
        Ok(Ok(false)) => StatusCode::BAD_REQUEST.into_response(),
        Ok(Err(CatalogSettingsError::Refused(CatalogSettingsRefusal::Stale))) => {
            let message = t.get("opac-on-order-error-stale");
            opac_rules::refused_page(&state, &headers, message).await
        }
        _ => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
