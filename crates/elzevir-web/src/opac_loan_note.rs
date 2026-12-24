// SPDX-License-Identifier: GPL-3.0-or-later
//! The patron's note about one of their loans, on the OPAC
//! (docs/specs/circulation/loan-notes.md, items 2 and 3).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::circulation_rules::{CirculationDeskError, CirculationRefusal};
use elzevir_app::loan_notes::{LoanNoteRefusal, MAX_NOTE, NotedLoan};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::OpacLoanNote;
use serde::Deserialize;

use crate::circulation::now;
use crate::patron_login::{current_patron, no_store};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// The routes of the note.
pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route(
        "/conta/emprestimos/{item}/nota",
        axum::routing::get(form).post(write),
    )
}

/// Where the note of the loan of `item` is written.
pub(crate) fn address(item: ItemId) -> String {
    format!("/conta/emprestimos/{}/nota", item.0)
}

fn to_account(code: &str) -> Response {
    Redirect::to(&format!("/conta?aviso={code}#loans-title")).into_response()
}

/// The patron's loan of the Item, or the way back to the account: someone else's loan says
/// nothing (item 3).
async fn loan(state: &AppState, patron: &PatronIdentity, item: i64) -> Result<NotedLoan, Response> {
    let Some(notes) = state.loan_words.notes.clone() else {
        return Err(StatusCode::NOT_FOUND.into_response());
    };
    let patron = patron.id;
    match tokio::task::spawn_blocking(move || notes.noted_loan(patron, ItemId(item))).await {
        Ok(Ok(Some(loan))) => Ok(loan),
        Ok(Ok(None)) => Err(Redirect::to("/conta").into_response()),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The page; after a refusal, with what was typed and why it was not saved.
fn page(
    state: &AppState,
    session: &Live<PatronIdentity>,
    item: i64,
    loan: NotedLoan,
    refused: Option<(String, &'static str)>,
) -> Response {
    let t = &state.inner.i18n;
    let (typed, error) = refused.unzip();
    no_store(render(&OpacLoanNote {
        t,
        csrf: &session.csrf,
        action: address(ItemId(item)),
        title: loan.title,
        barcode: loan.barcode,
        note: typed.unwrap_or_else(|| loan.note.map(|note| note.text).unwrap_or_default()),
        hint: t.get_with("opac-loan-note-hint", "most", &MAX_NOTE.to_string()),
        error: error.map(|key| t.get(key)),
    }))
}

/// `GET /conta/emprestimos/{item}/nota`.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item): Path<i64>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match loan(&state, &session.identity, item).await {
        Ok(loan) => page(&state, &session, item, loan, None),
        Err(response) => response,
    }
}

/// Fields of the form.
#[derive(Deserialize)]
struct NoteFields {
    csrf: String,
    #[serde(default)]
    nota: String,
}

/// `POST /conta/emprestimos/{item}/nota`.
///
/// Koha: `opac/opac-issue-note.pl`, `cud-issuenote`
async fn write(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(item): Path<i64>,
    Form(form): Form<NoteFields>,
) -> Response {
    let Some(notes) = state.loan_words.notes.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let (patron, typed, at) = (session.identity.id, form.nota.clone(), now(&state));
    let written =
        tokio::task::spawn_blocking(move || notes.write_note(patron, ItemId(item), &typed, at))
            .await;
    match written {
        Ok(Ok(true)) => to_account("nota"),
        Ok(Ok(false)) => to_account("nota_tirada"),
        Ok(Err(CirculationDeskError::Refused(CirculationRefusal::LoanNote(refusal)))) => {
            match refusal {
                LoanNoteRefusal::Off => to_account("nota_desligada"),
                LoanNoteRefusal::TooLong { .. } => {
                    match loan(&state, &session.identity, item).await {
                        Ok(loan) => {
                            let refused = Some((form.nota, refusal.message_key()));
                            let mut response = page(&state, &session, item, loan, refused);
                            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                            response
                        }
                        Err(response) => response,
                    }
                }
                // Someone else's loan, or one that ended meanwhile.
                _ => Redirect::to("/conta").into_response(),
            }
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
