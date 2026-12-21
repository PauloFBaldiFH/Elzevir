// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's Privacy page and the download of their own data
//! (docs/specs/opac/patron-account.md, items 64 to 70; docs/specs/circulation/lgpd.md,
//! item 34).
//!
//! Koha: `opac/opac-privacy.pl`, which holds only the reading history choice.

use std::sync::Arc;
use std::time::Instant;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::own_data::{KeptSection, MonthOpenings, kept, openings};
use elzevir_app::own_password::confirms;
use elzevir_app::patrons::HistoryPart;
use elzevir_web_templates::{I18n, OpacPrivacy, PrivacyMonth};
use serde::Deserialize;
use serde_json::Value;

use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::{AppState, WebConfig, render};

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/conta/privacidade", get(page))
        .route("/conta/privacidade/exportar", post(download))
        .route("/conta/privacidade/esquecer", post(forget))
}

/// The message that names the export's section `key` (item 65).
fn section_message(key: &str) -> String {
    format!("opac-privacy-kept-{}", key.replace('_', "-"))
}

/// The name of a section of the export on the page (item 65).
fn section_name(t: &I18n, section: &KeptSection) -> String {
    let key = section_message(&section.key);
    if t.has(&key) {
        t.get(&key)
    } else {
        // A section the export gained before the page named it: still said (item 65).
        t.get_with("opac-privacy-kept-other", "key", &section.key)
    }
}

/// Whether the record says the patron keeps a reading history.
fn keeps_history(document: &Value) -> bool {
    document
        .get("patron")
        .and_then(|patron| patron.get("reading_history"))
        .and_then(Value::as_i64)
        == Some(1)
}

/// The sentences of "For how long", from the retention in force (item 66).
fn periods(t: &I18n, config: &WebConfig, keeps_history: bool) -> Vec<String> {
    let days = |key: &str, days: u32| t.get_numbers(key, &[("days", u64::from(days))]);
    let history = match (keeps_history, config.reading_history_days) {
        (true, Some(period)) => days("opac-privacy-history-kept-days", period),
        (true, None) => t.get("opac-privacy-history-kept"),
        (false, _) => t.get("opac-privacy-history-not-kept"),
    };
    let expired = config.anonymize_expired_days.map_or_else(
        || t.get("opac-privacy-expired-kept"),
        |period| days("opac-privacy-expired-days", period),
    );
    let suggestions = config.suggestions_days.map_or_else(
        || t.get("opac-privacy-suggestions-kept"),
        |period| days("opac-privacy-suggestions-days", period),
    );
    vec![history, expired, suggestions, t.get("opac-privacy-account")]
}

/// A month of openings, named in the interface language (item 67).
fn month(t: &I18n, openings: &MonthOpenings) -> PrivacyMonth {
    PrivacyMonth {
        month: t.get_texts(
            "calendar-month-title",
            &[
                (
                    "month",
                    &t.get(&format!("calendar-month-{}", openings.month)),
                ),
                ("year", &openings.year.to_string()),
            ],
        ),
        opened: openings.opened,
        id_number_shown: openings.id_number_shown,
        copied: openings.copied,
    }
}

/// What the page says after a form was sent.
#[derive(Default)]
struct Said {
    /// The download's refusal (item 68).
    download: Option<&'static str>,
    /// The forget form's refusal (item 73).
    forget: Option<&'static str>,
    /// What forgetting the history did (item 73).
    forgotten: Option<String>,
}

/// The page over `document`, with what the last form sent says.
fn view(
    state: &AppState,
    csrf: &str,
    document: &Value,
    said: Said,
    status: StatusCode,
) -> Response {
    let t = &state.inner.i18n;
    let mut response = render(&OpacPrivacy {
        t,
        csrf,
        kept: kept(document)
            .iter()
            .map(|section| (section_name(t, section), section.rows))
            .collect(),
        periods: periods(t, &state.inner.config, keeps_history(document)),
        openings: openings(document, &state.inner.config.time_zone)
            .iter()
            .map(|openings| month(t, openings))
            .collect(),
        error: said.download,
        forget_error: said.forget,
        forgotten: said.forgotten,
    });
    *response.status_mut() = status;
    no_store(response)
}

/// The patron's export, or the answer when there is none (item 70).
async fn own_data(
    state: &AppState,
    patron: elzevir_domain::patron::PatronId,
) -> Result<Value, Response> {
    let Some(accounts) = state.accounts.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    match tokio::task::spawn_blocking(move || accounts.own_data(patron)).await {
        Ok(Ok(Some(document))) => Ok(document),
        Ok(Ok(None)) => Err(no_store(crate::opac::not_found(state))),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// `GET /conta/privacidade` (items 64 to 67). Reading it is not logged.
async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    if state.accounts.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match own_data(&state, session.identity.id).await {
        Ok(document) => view(
            &state,
            &session.csrf,
            &document,
            Said::default(),
            StatusCode::OK,
        ),
        Err(response) => response,
    }
}

/// Fields of the download form.
#[derive(Deserialize)]
pub(crate) struct DownloadFields {
    csrf: String,
    senha: String,
}

/// `POST /conta/privacidade/exportar`: the patron's password again, then the staff
/// export's document as a download (items 68 and 69). Nothing is logged.
async fn download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<DownloadFields>,
) -> Response {
    let (Some(_), Some(passwords)) = (state.accounts.as_ref(), state.own_passwords.clone()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let reader = Arc::clone(&passwords);
    let own = match tokio::task::spawn_blocking(move || reader.own_password(patron)).await {
        Ok(Ok(Some(own))) => own,
        Ok(Ok(None)) => return no_store(crate::opac::not_found(&state)),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let document = match own_data(&state, patron).await {
        Ok(document) => document,
        Err(response) => return response,
    };
    let refused = |key, status| {
        let said = Said {
            download: Some(key),
            ..Said::default()
        };
        view(&state, &session.csrf, &document, said, status)
    };
    let attempts = &state.inner.attempts;
    if attempts.locked(&own.cardnumber, Instant::now()) {
        return refused("opac-login-locked", StatusCode::TOO_MANY_REQUESTS);
    }
    let card = own.cardnumber.clone();
    // Argon2 is blocking work.
    let Ok(confirmed) = tokio::task::spawn_blocking(move || confirms(&own, &fields.senha)).await
    else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    if !confirmed {
        // Counted as a wrong sign-in, so an open session cannot be used to guess (item 68).
        attempts.failed(&card, Instant::now());
        return refused(
            "opac-privacy-wrong-password",
            StatusCode::UNPROCESSABLE_ENTITY,
        );
    }
    attempts.succeeded(&card);
    let Ok(body) = serde_json::to_string_pretty(&document) else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"meus-dados.json\"",
            ),
            (header::CACHE_CONTROL, "no-store"),
        ],
        body,
    )
        .into_response()
}

/// Fields of the forget form.
#[derive(Deserialize)]
pub(crate) struct ForgetFields {
    csrf: String,
    /// `emprestimos`, `reservas` or `tudo`.
    parte: String,
    /// The box that says it cannot be undone, ticked.
    confirmo: Option<String>,
}

/// The part named in the form, Koha's three choices (item 73).
fn part(code: &str) -> Option<HistoryPart> {
    match code {
        "emprestimos" => Some(HistoryPart::Loans),
        "reservas" => Some(HistoryPart::Holds),
        "tudo" => Some(HistoryPart::All),
        _ => None,
    }
}

/// `POST /conta/privacidade/esquecer`: the patron's name off their returned loans, ended
/// holds or both, with the box ticked (items 73 and 74).
async fn forget(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<ForgetFields>,
) -> Response {
    let Some(accounts) = state.accounts.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let Some(part) = part(&fields.parte) else {
        return StatusCode::UNPROCESSABLE_ENTITY.into_response();
    };
    let patron = session.identity.id;
    let (said, status) = if fields.confirmo.is_some() {
        let done = tokio::task::spawn_blocking(move || accounts.forget_history(patron, part)).await;
        let Ok(Ok((loans, holds))) = done else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let number = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
        let forgotten = state.inner.i18n.get_numbers(
            "opac-privacy-forgotten",
            &[("loans", number(loans)), ("holds", number(holds))],
        );
        let said = Said {
            forgotten: Some(forgotten),
            ..Said::default()
        };
        (said, StatusCode::OK)
    } else {
        let said = Said {
            forget: Some("opac-privacy-forget-unconfirmed"),
            ..Said::default()
        };
        (said, StatusCode::UNPROCESSABLE_ENTITY)
    };
    // Read after the change, so the counts of "What we keep" already follow it.
    match own_data(&state, patron).await {
        Ok(document) => view(&state, &session.csrf, &document, said, status),
        Err(response) => response,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::own_data::SECTIONS;

    #[test]
    fn every_section_has_a_name_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for key in SECTIONS {
                assert!(t.has(&section_message(key)), "{key}");
            }
            assert!(t.has("opac-privacy-kept-other"));
        }
    }

    #[test]
    fn the_periods_follow_the_retention_in_force() {
        let t = I18n::english().unwrap();
        let mut config = WebConfig::default();
        let open = periods(&t, &config, true);
        assert!(open[0].contains("until you stop keeping it"), "{open:?}");
        assert!(open[1].contains("until the library anonymizes it"));
        config.reading_history_days = Some(730);
        config.anonymize_expired_days = Some(1);
        config.suggestions_days = Some(90);
        let set = periods(&t, &config, true);
        assert!(set[0].contains("for 730 days"), "{set:?}");
        assert!(set[1].contains("anonymized 1 day after"), "{set:?}");
        assert!(set[2].contains("deleted 90 days after"), "{set:?}");
        let not_kept = periods(&t, &config, false);
        assert!(not_kept[0].contains("without your name"), "{not_kept:?}");
    }
}
