// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's privacy policy and the patron's answer to it, on the OPAC and through the
//! API (docs/specs/opac/privacy-policy-consent.md).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::policy_answers::{PolicyAnswer, PolicyStanding};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy_consent::{PolicyConsent, last_day_to_reconsider};
use elzevir_web_templates::OpacPolicy;
use jiff::Timestamp;
use serde::Deserialize;

use crate::patron_login::{current_patron, no_store, signed_out};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// Where what a patron agreed to is kept, beyond what the library does by itself.
#[derive(Clone, Default)]
pub(crate) struct ConsentPorts {
    /// The answers to the library's privacy policy.
    pub(crate) policy: Option<Arc<dyn elzevir_app::policy_answers::PolicyAnswers>>,
    /// The searches kept on the accounts (docs/specs/opac/own-searches.md, section 1a).
    pub(crate) searches: Option<Arc<dyn elzevir_app::kept_searches::KeptSearches>>,
}

/// Where the patron answers.
pub(crate) const PAGE: &str = "/conta/politica";

/// The routes of the page.
pub(crate) fn routes() -> axum::Router<AppState> {
    axum::Router::new().route(PAGE, axum::routing::get(page).post(answer))
}

/// How the library asks `patron`, or its patrons in general without one, with the address of
/// the policy. `Ok(None)` while nobody is asked: the choice says so, or there is no address
/// to read (item 3).
async fn asked(
    state: &AppState,
    patron: PatronId,
) -> Result<Option<(String, PolicyStanding)>, Response> {
    let (Some(url), Some(answers)) = (
        state.inner.config.policy_url.clone(),
        state.consents.policy.clone(),
    ) else {
        return Ok(None);
    };
    match tokio::task::spawn_blocking(move || answers.standing(patron)).await {
        Ok(Ok(standing)) => Ok(standing.consent.asks().then_some((url, standing))),
        // Not knowing is never taken as an acceptance (edge case 3).
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// The address of the policy while the library asks for its acceptance: the box of the
/// self-registration (item 8).
pub(crate) async fn asked_of_new_patrons(state: &AppState) -> Result<Option<String>, Response> {
    let (Some(url), Some(answers)) = (
        state.inner.config.policy_url.clone(),
        state.consents.policy.clone(),
    ) else {
        return Ok(None);
    };
    match tokio::task::spawn_blocking(move || answers.consent()).await {
        Ok(Ok(consent)) => Ok(consent.asks().then_some(url)),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// What the account shows of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct OnAccount {
    /// The link to the page, while patrons are asked.
    pub(crate) link: Option<&'static str>,
    /// Whether the patron has not accepted yet (item 5).
    pub(crate) reminds: bool,
}

/// What the account and the Privacy page show (items 4 and 5). When it cannot be read they
/// show nothing about it: the pages it closes are closed by [`gate`].
pub(crate) async fn on_account(state: &AppState, patron: PatronId) -> OnAccount {
    match asked(state, patron).await {
        Ok(Some((_, standing))) => OnAccount {
            link: Some(PAGE),
            reminds: standing.reminds(),
        },
        Ok(None) | Err(_) => OnAccount::default(),
    }
}

/// Whether the address stays open without an acceptance (item 6): the policy itself, the
/// Privacy page with what the patron may ask of their data, their own password, signing in and
/// out, and what is for people who are not signed in.
fn stays_open(path: &str) -> bool {
    const OPEN: [&str; 7] = [
        PAGE,
        "/conta/senha/trocar",
        "/conta/entrar",
        "/conta/sair",
        "/conta/senha",
        "/conta/senha/nova",
        "/conta/privacidade",
    ];
    OPEN.contains(&path)
        || ["/conta/privacidade/", "/conta/cadastro"]
            .iter()
            .any(|open| path.starts_with(open))
}

/// Closes the account to a patron who has not accepted, while the library requires it
/// (item 6).
///
/// Koha: `C4::Auth::get_template_and_user`, `PrivacyPolicyConsent` at `Enforced`
pub(crate) async fn gate(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if let Some(service) = path.strip_prefix("/api/v1/patron/") {
        // Signing in and out, and who the patron is, stay open.
        if service != "account" && !service.starts_with("tokens") {
            return api_gate(state, request, next).await;
        }
        return next.run(request).await;
    }
    if (path != "/conta" && !path.starts_with("/conta/")) || stays_open(path) {
        return next.run(request).await;
    }
    let Some(session) = current_patron(&state, request.headers()) else {
        return next.run(request).await;
    };
    match asked(&state, session.identity.id).await {
        Ok(Some((_, standing))) if standing.closes() => {
            let to = Redirect::to(PAGE).into_response();
            if request.method() == Method::GET {
                no_store(to)
            } else {
                to
            }
        }
        Ok(_) => next.run(request).await,
        Err(response) => no_store(response),
    }
}

/// [`gate`] for the patron's own addresses of the API (item 6).
async fn api_gate(state: AppState, request: Request, next: Next) -> Response {
    let Some((_, patron)) = crate::api::bearer(&state, request.headers()) else {
        return next.run(request).await;
    };
    match asked(&state, patron.id).await {
        Ok(Some((_, standing))) if standing.closes() => no_store(crate::api::error(
            StatusCode::FORBIDDEN,
            "policy_not_accepted",
        )),
        Ok(_) => next.run(request).await,
        Err(_) => no_store(crate::api::error(
            StatusCode::SERVICE_UNAVAILABLE,
            "unavailable",
        )),
    }
}

/// What the days to change one's mind mean for a refusal or a request to erase made at
/// `asked`, or for one not made yet (items 14 and 17); `None` when the library closes no
/// account. The Fluent keys say it before the answer, while it can be changed, and once the
/// account was closed.
pub(crate) fn closing(
    state: &AppState,
    asked: Option<(Timestamp, bool)>,
    days: u32,
    [before, until, closed]: [&str; 3],
) -> Option<String> {
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    match asked {
        Some((_, true)) => Some(t.get(closed)),
        Some((at, false)) => {
            let last = last_day_to_reconsider(at.to_zoned(zone.clone()).date(), days)?;
            // Past the day the account waits for the next run, and the patron may still
            // change their mind (edge case 7).
            let today = Timestamp::now().to_zoned(zone.clone()).date();
            Some(t.get_with(until, "date", &crate::patrons::shown(t, last.max(today))))
        }
        None if days > 0 => Some(t.get_numbers(before, &[("days", u64::from(days))])),
        None => None,
    }
}

/// The page over what the patron answered; `error` is the key of a refusal.
fn view(
    state: &AppState,
    session: &Live<PatronIdentity>,
    url: &str,
    standing: &PolicyStanding,
    error: Option<&'static str>,
) -> Response {
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    let last = standing.answered.map(|answered| {
        let day = crate::patrons::shown(t, answered.at.to_zoned(zone.clone()).date());
        let key = if answered.accepted {
            "opac-policy-accepted-on"
        } else {
            "opac-policy-refused-on"
        };
        t.get_with(key, "date", &day)
    });
    no_store(render(&OpacPolicy {
        t,
        csrf: &session.csrf,
        url,
        required: standing.consent == PolicyConsent::Required,
        closed: standing.closes(),
        accepted: standing.answered.map(|answered| answered.accepted),
        last,
        closing: closing(
            state,
            standing
                .answered
                .filter(|answered| !answered.accepted)
                .map(|answered| (answered.at, answered.closed)),
            standing.reflection_days,
            [
                "opac-policy-closing-before",
                "opac-policy-closing-until",
                "opac-policy-closing-done",
            ],
        ),
        error,
    }))
}

/// `GET /conta/politica`.
async fn page(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    match asked(&state, session.identity.id).await {
        Ok(Some((url, standing))) => view(&state, &session, &url, &standing, None),
        Ok(None) => Redirect::to("/conta").into_response(),
        Err(response) => no_store(response),
    }
}

/// Fields of the form; `resposta` is `sim` or `nao`.
#[derive(Deserialize)]
struct AnswerFields {
    csrf: String,
    #[serde(default)]
    resposta: String,
}

/// `POST /conta/politica`: the answer; a refusal while the library requires the acceptance
/// ends the session (item 7).
///
/// Koha: `opac/opac-patron-consent.pl` (`cud-save`)
async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<AnswerFields>,
) -> Response {
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &fields.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let (url, standing) = match asked(&state, patron).await {
        Ok(Some(asked)) => asked,
        Ok(None) => return Redirect::to("/conta").into_response(),
        Err(response) => return response,
    };
    let accepted = match fields.resposta.as_str() {
        "sim" => true,
        "nao" => false,
        _ => {
            let error = Some("opac-policy-choose");
            let mut response = view(&state, &session, &url, &standing, error);
            *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
            return response;
        }
    };
    let Some(answers) = state.consents.policy.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let answer = PolicyAnswer {
        patron,
        accepted,
        at: Timestamp::now(),
        policy_url: url,
    };
    match tokio::task::spawn_blocking(move || answers.answer(answer)).await {
        Ok(Ok(Ok(()))) if !accepted && standing.consent == PolicyConsent::Required => {
            signed_out(&state, &headers)
        }
        Ok(Ok(Ok(()))) => Redirect::to("/conta?aviso=politica").into_response(),
        // The patron was removed while signed in.
        Ok(Ok(Err(_))) => signed_out(&state, &headers),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_patron_may_ask_of_their_data_stays_open() {
        for open in [
            "/conta/politica",
            "/conta/privacidade",
            "/conta/privacidade/exportar",
            "/conta/privacidade/apagar/desistir",
            "/conta/sair",
            "/conta/entrar",
            "/conta/senha/nova",
            "/conta/senha/trocar",
            "/conta/cadastro/confirmar",
        ] {
            assert!(stays_open(open), "{open}");
        }
        for closed in [
            "/conta",
            "/conta/renovar",
            "/conta/politicas",
            "/conta/privacidades",
            "/conta/listas/3",
        ] {
            assert!(!stays_open(closed), "{closed}");
        }
    }
}
