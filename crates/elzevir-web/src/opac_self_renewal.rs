// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/inscricao`: a signed-in patron renewing their own enrolment
//! (docs/specs/circulation/self-renewal.md, items 6 to 11).
//!
//! Koha: `Koha::REST::V1::Patrons::SelfRenewal` and `PatronSelfRenewal.vue`.

use std::sync::Arc;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::patrons::PatronRefusal;
use elzevir_app::self_renewal::{OwnEnrolments, OwnRenewal, message_key};
use elzevir_domain::patron::PatronId;
use elzevir_domain::self_renewal::SelfRenewalBlock;
use elzevir_web_templates::{I18n, OpacSelfRenewal, OwnRenewalOffer, OwnRenewalStep};

use crate::circulation::{money, now};
use crate::patron_login::{current_patron, no_store};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::{AppState, render};

/// Where the patron renews.
const PAGE: &str = "/conta/inscricao";

/// The routes of the page.
pub(crate) fn routes() -> Router<AppState> {
    Router::new().route(PAGE, get(form).post(renew))
}

/// Why the patron cannot renew, with the values and the next step.
fn reason(t: &I18n, block: SelfRenewalBlock) -> String {
    let key = message_key(block);
    match block {
        SelfRenewalBlock::TooEarly(day) | SelfRenewalBlock::TooLate(day) => {
            t.get_with(key, "date", &shown(t, day))
        }
        SelfRenewalBlock::Debt { owed, limit } => t.get_texts(
            key,
            &[("owed", &money(t, owed)), ("limit", &money(t, limit))],
        ),
        SelfRenewalBlock::NotOffered
        | SelfRenewalBlock::Restricted
        | SelfRenewalBlock::NoLaterDay => t.get(key),
    }
}

/// What the patron may do now; `Err` with the answer when it cannot be read or the patron
/// is gone.
async fn read(
    state: &AppState,
    enrolments: Arc<dyn OwnEnrolments>,
    patron: PatronId,
) -> Result<OwnRenewal, Response> {
    let policy = crate::policy_in_force::read(state)
        .await
        .map_err(IntoResponse::into_response)?;
    let (day, base) = (today(state), policy.enrolment_renewal_base().value);
    match tokio::task::spawn_blocking(move || enrolments.own_renewal(patron, day, base)).await {
        Ok(Ok(Some(own))) => Ok(own),
        Ok(Ok(None)) => Err(Redirect::to("/conta/entrar").into_response()),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// What the account says of the renewal (item 6): the way to it, or what stops it; nothing
/// when the category does not offer it or it is not the time.
pub(crate) async fn offer(state: &AppState, patron: PatronId) -> Option<OwnRenewalOffer> {
    let own = read(state, state.own_enrolments.clone()?, patron)
        .await
        .ok()?;
    match own.block {
        None => Some(OwnRenewalOffer::Open(PAGE)),
        Some(block @ (SelfRenewalBlock::Restricted | SelfRenewalBlock::Debt { .. })) => {
            let (first, last) = own.window;
            (first..=last)
                .contains(&today(state))
                .then(|| OwnRenewalOffer::Stopped(reason(&state.inner.i18n, block)))
        }
        Some(_) => None,
    }
}

fn page(state: &AppState, csrf: &str, step: OwnRenewalStep, status: StatusCode) -> Response {
    let mut response = render(&OpacSelfRenewal {
        t: &state.inner.i18n,
        csrf,
        step,
    });
    *response.status_mut() = status;
    no_store(response)
}

/// The step of `own`: the form, or what stops it.
async fn step(state: &AppState, own: OwnRenewal, unanswered: bool) -> OwnRenewalStep {
    let t = &state.inner.i18n;
    if let Some(block) = own.block {
        return OwnRenewalStep::Stopped(reason(t, block));
    }
    let renewed = own.renewed.unwrap_or(own.expires);
    let missing = || t.get("opac-self-renewal-missing");
    // The way to the details stays out when the choice cannot be read.
    let may_change = state.details.is_some()
        && crate::policy_in_force::read_opac(state)
            .await
            .is_ok_and(|policy| policy.patron_details().value);
    OwnRenewalStep::Form {
        dates: t.get_texts(
            "opac-self-renewal-dates",
            &[
                ("now", &shown(t, own.expires)),
                ("renewed", &shown(t, renewed)),
            ],
        ),
        fee: own
            .fee
            .map(|fee| t.get_with("opac-enrolment-fee", "amount", &money(t, fee))),
        details: [
            ("patron-email", own.email),
            ("patron-phone", own.phone),
            ("patron-address", own.address),
        ]
        .into_iter()
        .map(|(key, value)| (t.get(key), value.unwrap_or_else(missing)))
        .collect(),
        change: may_change.then_some("/conta/dados"),
        questions: own.rule.questions,
        unanswered,
    }
}

/// `GET /conta/inscricao` (item 7).
async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(enrolments) = state.own_enrolments.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match read(&state, enrolments, session.identity.id).await {
        Ok(own) => page(
            &state,
            &session.csrf,
            step(&state, own, false).await,
            StatusCode::OK,
        ),
        Err(response) => no_store(response),
    }
}

/// What the patron answered to `questions` questions: `None` when one has no answer.
fn all_yes(fields: &[(String, String)], questions: usize) -> Option<bool> {
    let answer = |number: usize| {
        let name = format!("resposta-{number}");
        fields
            .iter()
            .find(|(field, _)| *field == name)
            .and_then(|(_, value)| match value.as_str() {
                "sim" => Some(true),
                "nao" => Some(false),
                _ => None,
            })
    };
    // A "no" ends it, whatever is left without an answer.
    if (0..questions).any(|number| answer(number) == Some(false)) {
        return Some(false);
    }
    (0..questions)
        .all(|number| answer(number).is_some())
        .then_some(true)
}

/// `POST /conta/inscricao` (items 8 and 9).
async fn renew(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let Some(enrolments) = state.own_enrolments.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let csrf = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let own = match read(&state, Arc::clone(&enrolments), patron).await {
        Ok(own) => own,
        Err(response) => return no_store(response),
    };
    let again = |step| {
        page(
            &state,
            &session.csrf,
            step,
            StatusCode::UNPROCESSABLE_ENTITY,
        )
    };
    let t = &state.inner.i18n;
    match all_yes(&fields, own.rule.questions.len()) {
        _ if own.block.is_some() => return again(step(&state, own, false).await),
        None => return again(step(&state, own, true).await),
        Some(false) => {
            let text = if own.rule.refusal.is_empty() {
                t.get("opac-self-renewal-answered-no")
            } else {
                own.rule.refusal
            };
            return page(
                &state,
                &session.csrf,
                OwnRenewalStep::Stopped(text),
                StatusCode::OK,
            );
        }
        Some(true) => {}
    }
    let policy = match crate::policy_in_force::read(&state).await {
        Ok(policy) => policy,
        Err(status) => return status.into_response(),
    };
    let base = policy.enrolment_renewal_base().value;
    let (at, phone) = (now(&state), state.phone.is_some());
    let renewed =
        tokio::task::spawn_blocking(move || enrolments.renew_own(patron, (&at, phone), base));
    match renewed.await {
        Ok(Ok(Ok(_))) => Redirect::to("/conta?aviso=inscricao").into_response(),
        Ok(Ok(Err(PatronRefusal::UnknownPatron))) => Redirect::to("/conta/entrar").into_response(),
        // It changed since the page was read (item 9).
        Ok(Ok(Err(refusal))) => again(OwnRenewalStep::Stopped(match refusal {
            PatronRefusal::OwnRenewal(block) => reason(t, block),
            other => t.get(other.message_key()),
        })),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::all_yes;

    fn fields(answers: &[(&str, &str)]) -> Vec<(String, String)> {
        answers
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_no_ends_it_and_a_missing_answer_is_asked_again() {
        assert_eq!(all_yes(&[], 0), Some(true));
        assert_eq!(all_yes(&[], 1), None);
        let first = fields(&[("resposta-0", "sim")]);
        assert_eq!(all_yes(&first, 1), Some(true));
        assert_eq!(all_yes(&first, 2), None);
        let no = fields(&[("resposta-1", "nao")]);
        assert_eq!(all_yes(&no, 2), Some(false));
        assert_eq!(all_yes(&fields(&[("resposta-0", "talvez")]), 1), None);
    }
}
