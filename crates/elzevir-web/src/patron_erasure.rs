// SPDX-License-Identifier: GPL-3.0-or-later
//! The staff answering a patron's request to erase their data
//! (docs/specs/opac/patron-account.md, item 82; docs/specs/circulation/lgpd.md, items 48
//! to 50). The request itself is on the patron's Privacy page (`opac_privacy.rs`).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_enrolment::LinksLeft;
use elzevir_app::patron_erasure::{ErasureCommand, ErasureObstacles, ErasureRequest};
use elzevir_app::patrons::{PatronCommand, PatronDeskError};
use elzevir_domain::catalog::Money;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{ErasureRequestView, I18n};
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{money, refused};
use crate::patron_details::list;
use crate::patron_privacy::anonymizes;
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The balance that stays on the account, as shown, when the patron owes.
pub(crate) fn owed(t: &I18n, obstacles: &ErasureObstacles) -> Option<String> {
    (obstacles.owed > Money(0)).then(|| money(t, obstacles.owed))
}

/// Whether the operator answers the requests, by anonymizing patrons.
pub(crate) fn answers(state: &AppState, session: &ActiveSession) -> bool {
    state.patrons.is_some() && state.erasures.is_some() && anonymizes(session)
}

/// A request that waits, with whom its patron answers for.
pub(crate) type Waiting = (ErasureRequest, LinksLeft);

/// The requests that wait, oldest first; `None` for who does not answer them.
pub(crate) async fn waiting(
    state: &AppState,
    session: &ActiveSession,
) -> Result<Option<Vec<Waiting>>, StatusCode> {
    let (true, Some(erasures), Some(desk)) = (
        answers(state, session),
        state.erasures.clone(),
        state.patrons.clone(),
    ) else {
        return Ok(None);
    };
    let actor = session.identity.id;
    let read = move || {
        let found = erasures
            .waiting(actor)
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?;
        found
            .into_iter()
            .map(|request| {
                let links =
                    crate::patron_privacy::guarantees(desk.as_ref(), actor, request.patron)?;
                Ok((request, links))
            })
            .collect::<Result<Vec<Waiting>, PatronDeskError>>()
    };
    match tokio::task::spawn_blocking(read).await {
        Ok(Ok(found)) => Ok(Some(found)),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// One request of the staff list.
pub(crate) fn view(
    t: &I18n,
    (request, links): &Waiting,
    zone: &jiff::tz::TimeZone,
) -> ErasureRequestView {
    ErasureRequestView {
        id: request.patron.0,
        name: request.name.clone(),
        cardnumber: request.cardnumber.clone(),
        asked: crate::patrons::shown(t, request.asked_at.to_zoned(zone.clone()).date()),
        loans: request.obstacles.loans,
        holds: request.obstacles.holds,
        owed: owed(t, &request.obstacles),
        guarantees: crate::patron_privacy::guarantees_text(t, links),
    }
}

/// Fields of an answer.
#[derive(Deserialize)]
pub(crate) struct AnswerForm {
    csrf: String,
    /// `anonimizar` or `recusar`.
    acao: String,
    /// The box that says it cannot be undone, ticked.
    confirm: Option<String>,
    /// Why it is declined, for the patron to read.
    resposta: Option<String>,
}

/// `POST /equipe/leitores/{id}/apagamento`: anonymizes the patron because they asked, or
/// declines with a reason (item 82).
pub(crate) async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AnswerForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, anonymizes) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let (command, done) = match form.acao.as_str() {
        "anonimizar" if form.confirm.as_deref() == Some("1") => {
            (ErasureCommand::Approve(patron), "anonimizado")
        }
        "anonimizar" => return again(&state, &headers, "patron-anonymize-unconfirmed").await,
        "recusar" => (
            ErasureCommand::Decline {
                patron,
                answer: form.resposta.unwrap_or_default(),
                at: jiff::Timestamp::now(),
            },
            "apagamento-recusado",
        ),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || desk.apply(actor, PatronCommand::Erasure(command)))
            .await;
    match outcome {
        Ok(Ok(_)) => {
            Redirect::to(&format!("/equipe/leitores/alteracoes?feito={done}")).into_response()
        }
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            again(&state, &headers, refusal.message_key()).await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The list again, with why the answer was refused.
async fn again(state: &AppState, headers: &HeaderMap, key: &str) -> Response {
    let notice = refused(state.inner.i18n.get(key));
    list(
        state,
        headers,
        1,
        vec![notice],
        StatusCode::UNPROCESSABLE_ENTITY,
    )
    .await
}
