// SPDX-License-Identifier: GPL-3.0-or-later
//! The mark that lets a report answer at an address, and the keys of an account
//! (docs/specs/operations/reports.md, "Reports by address").

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::password_recovery::key_hash;
use elzevir_app::reports::address::{AddressChange, KEY_DAYS, KEY_NAME, KeyId, NewKey, Validity};
use elzevir_app::reports::studio::PreviewError;
use elzevir_web_templates::{I18n, Notice, ReportKeys};
use serde::Deserialize;

use super::institution::{Opened, page_of, show_one, shown, status_of, told};
use crate::circulation::refused;
use crate::{AppState, render};

/// Where the keys of an account are.
const KEYS: &str = "/equipe/relatorios/chaves";

pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/relatorios/instituicao/{id}/endereco", post(mark))
        .route(KEYS, get(keys).post(change_keys))
}

async fn save(opened: &Opened, change: AddressChange) -> Result<(), PreviewError> {
    let (reader, account) = (Arc::clone(&opened.reader), opened.account.id);
    tokio::task::spawn_blocking(move || reader.change_address(account, change))
        .await
        .unwrap_or(Err(PreviewError::Unavailable))
}

#[derive(Deserialize)]
struct MarkForm {
    csrf: String,
    acao: MarkAction,
    /// Minutes. Empty takes the mark away.
    #[serde(default)]
    validade: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum MarkAction {
    Marcar,
    Publicar,
    Fechar,
}

/// `POST /equipe/relatorios/instituicao/{id}/endereco`.
async fn mark(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(report_id): Path<i64>,
    Form(form): Form<MarkForm>,
) -> Response {
    let opened = match Opened::to_change(&state, &headers, &form.csrf).await {
        Ok(opened) => opened,
        Err(response) => return response,
    };
    let change = match form.acao {
        MarkAction::Marcar => {
            let minutes = form.validade.parse().ok();
            let validity = minutes.and_then(Validity::of_minutes);
            if validity.is_none() && !form.validade.is_empty() {
                // The page offers no other value.
                return StatusCode::BAD_REQUEST.into_response();
            }
            AddressChange::Mark {
                report_id,
                validity,
            }
        }
        MarkAction::Publicar => AddressChange::Publish {
            report_id,
            public: true,
        },
        MarkAction::Fechar => AddressChange::Publish {
            report_id,
            public: false,
        },
    };
    match save(&opened, change).await {
        Ok(()) => Redirect::to(&format!("{}#endereco", page_of(report_id))).into_response(),
        Err(failed) => match told(&state.inner.i18n, failed) {
            Ok(notice) => show_one(&state, &opened, report_id, None, Some(notice)).await,
            Err(response) => *response,
        },
    }
}

/// `GET /equipe/relatorios/chaves`.
async fn keys(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match Opened::to_run(&state, &headers).await {
        Ok(opened) => show(&state, &opened, Told::default()).await,
        Err(response) => response,
    }
}

/// What the page says after a form.
#[derive(Default)]
struct Told {
    notice: Option<Notice>,
    /// The key just made.
    made: Option<String>,
    /// What was typed and refused.
    typed: Option<(String, i64)>,
}

async fn show(state: &AppState, opened: &Opened, told: Told) -> Response {
    let today = crate::patrons::today(state);
    let account = opened.account.id;
    let keys = opened.read(move |reader| reader.report_keys(account, today));
    let keys = match keys.await {
        Ok(keys) => keys,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let Told {
        notice,
        made,
        typed,
    } = told;
    let unsaved = typed.is_some();
    let (name, days) = typed.unwrap_or_else(|| (String::new(), 90));
    let page = ReportKeys {
        t,
        csrf: &opened.session.csrf,
        rows: (keys.into_iter())
            .map(|key| {
                let last = key.last_run_on;
                // The key works through the day before.
                let until = key.until.yesterday().unwrap_or(key.until);
                (
                    key.id.0,
                    key.name,
                    crate::patrons::shown(t, key.made_on),
                    crate::patrons::shown(t, until),
                    last.map_or_else(
                        || t.get("report-key-never"),
                        |day| crate::patrons::shown(t, day),
                    ),
                )
            })
            .collect(),
        made: made.as_deref(),
        name: &name,
        days: (KEY_DAYS.into_iter())
            .map(|offered| (offered, days_in_words(t, offered), offered == days))
            .collect(),
        unsaved,
        notice: notice.as_ref(),
    };
    shown(status_of(notice.as_ref()), render(&page).into_response())
}

fn days_in_words(t: &I18n, days: i64) -> String {
    t.get_with("report-key-days-of", "days", &days.to_string())
}

#[derive(Deserialize)]
struct KeyForm {
    csrf: String,
    acao: KeyAction,
    #[serde(default)]
    nome: String,
    #[serde(default)]
    dias: i64,
    #[serde(default)]
    chave: i64,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum KeyAction {
    Criar,
    Apagar,
}

/// `POST /equipe/relatorios/chaves`: a new key, which the answer shows this once, or the end of
/// one.
async fn change_keys(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<KeyForm>,
) -> Response {
    let opened = match Opened::to_run(&state, &headers).await {
        Ok(opened) if opened.sent(&form.csrf) => opened,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let done = |notice: &str| {
        Some(Notice {
            text: t.get(notice),
            refused: false,
        })
    };
    match form.acao {
        KeyAction::Criar => {
            let Ok(key) = crate::security::random_token() else {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            };
            let today = crate::patrons::today(&state);
            let typed = Some((form.nome.clone(), form.dias));
            let Some(new) = NewKey::asked(&form.nome, form.dias, today, key_hash(&key)) else {
                let most = KEY_NAME.to_string();
                let told = Told {
                    notice: Some(refused(t.get_with("report-key-invalid", "most", &most))),
                    typed,
                    ..Told::default()
                };
                return show(&state, &opened, told).await;
            };
            let told = match save(&opened, AddressChange::NewKey(new)).await {
                Ok(()) => Told {
                    notice: done("report-key-made"),
                    made: Some(key),
                    typed: None,
                },
                Err(failed) => match told(t, failed) {
                    Ok(notice) => Told {
                        notice: Some(notice),
                        typed,
                        ..Told::default()
                    },
                    Err(response) => return *response,
                },
            };
            show(&state, &opened, told).await
        }
        KeyAction::Apagar => {
            let change = AddressChange::DeleteKey {
                key: KeyId(form.chave),
                name: form.nome,
            };
            let notice = match save(&opened, change).await {
                Ok(()) => done("report-key-deleted"),
                // Deleted in another window: there is nothing left to do.
                Err(PreviewError::Refused) => done("report-key-gone"),
                Err(failed) => match told(t, failed) {
                    Ok(notice) => Some(notice),
                    Err(response) => return *response,
                },
            };
            let told = Told {
                notice,
                ..Told::default()
            };
            show(&state, &opened, told).await
        }
    }
}
