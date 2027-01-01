// SPDX-License-Identifier: GPL-3.0-or-later
//! A patron asking on the OPAC to change their details, and the staff approving or denying
//! it (docs/specs/opac/patron-account.md, items 47 to 53).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::patron_details::{
    DetailRequest, DetailRequests, DetailsCommand, DetailsOutput, OPAC_FIELDS, changes, field_name,
    shown,
};
use elzevir_app::patrons::{PatronCommand, PatronDeskError, PatronField, PatronFields};
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_domain::patron_form::FormField;
use elzevir_web_templates::{
    DetailInput, DetailRequestView, I18n, Notice, OpacDetails, StaffDetailRequests,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::patron_form::manages;
use crate::patron_login::{current_patron, no_store};
use crate::patrons::{failed, open};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// The staff list of patrons' requests and the answers to each kind (items 51 and 82).
pub(crate) fn staff_routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/leitores/alteracoes", get(requests))
        .route(
            crate::enrolments_ending::PATH,
            get(crate::enrolments_ending::list),
        )
        .route(crate::outside_ages::PATH, get(crate::outside_ages::list))
        .route("/equipe/leitores/{id}/alteracoes", post(answer))
        .route(
            "/equipe/leitores/{id}/apagamento",
            post(crate::patron_erasure::answer),
        )
}

/// Whether the operator may open the list of what patrons sent and that waits, as `list`
/// checks it: who edits patrons answers registrations and changes to details, who
/// anonymizes them answers requests to erase data.
pub(crate) fn reviews_requests(state: &AppState, session: &ActiveSession) -> bool {
    (crate::staff_bar::manages_patrons(state, session)
        && (state.details.is_some() || state.registration.is_some()))
        || crate::patron_erasure::answers(state, session)
}

/// The label key, input type, `autocomplete` hint and most characters of `field`.
const fn input_of(field: PatronField) -> (&'static str, &'static str, &'static str, usize) {
    match field {
        PatronField::Surname => ("patron-surname", "text", "family-name", 256),
        PatronField::FirstName => ("patron-first-name", "text", "given-name", 256),
        PatronField::PreferredName => ("patron-preferred-name", "text", "nickname", 256),
        PatronField::DateOfBirth => ("patron-date-of-birth", "date", "bday", 10),
        PatronField::Email => ("patron-email", "email", "email", 254),
        PatronField::SecondEmail => ("patron-second-email", "email", "off", 254),
        PatronField::Phone => ("patron-phone", "tel", "tel", 50),
        _ => ("patron-address", "text", "street-address", 512),
    }
}

/// The OPAC's requests, when the library lets patrons change their details (item 47).
/// The OPAC answers 404 when it does not, and 503 when its choice cannot be read.
async fn opac_details(state: &AppState) -> Result<(Arc<dyn DetailRequests>, bool), StatusCode> {
    let (Some(_), Some(details)) = (state.accounts.as_ref(), state.details.clone()) else {
        return Err(StatusCode::NOT_FOUND);
    };
    let policy = crate::policy_in_force::read_opac(state).await?;
    if !policy.patron_details().value {
        return Err(StatusCode::NOT_FOUND);
    }
    Ok((details, policy.approve_details().value))
}

/// Query string of `/conta/dados` after a form.
#[derive(Deserialize)]
pub(crate) struct DetailsParams {
    /// What the form did: `enviado`, `salvo` or `igual`.
    aviso: Option<String>,
}

/// `GET /conta/dados`: the form with the record's values and the request that waits.
pub(crate) async fn own_details(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<DetailsParams>,
) -> Response {
    let details = match opac_details(&state).await {
        Ok((details, _)) => details,
        Err(status) => return status.into_response(),
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let patron = session.identity.id;
    let own = match tokio::task::spawn_blocking(move || details.own(patron)).await {
        Ok(Ok(Some(own))) => own,
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let t = &state.inner.i18n;
    let notice = match params.aviso.as_deref() {
        Some("enviado") => Some(ok(t.get("opac-details-sent"))),
        Some("salvo") => Some(ok(t.get("opac-details-saved"))),
        Some("igual") => Some(ok(t.get("opac-details-unchanged"))),
        _ => None,
    };
    let typed = typed_of(&own.fields);
    let page = DetailsPage {
        category: own.fields.category,
        inputs: &typed,
        waiting: own.waiting.as_ref(),
        notice,
    };
    no_store(details_page(&state, &session.csrf, page, StatusCode::OK).await)
}

/// What the OPAC page shows besides the token.
struct DetailsPage<'a> {
    /// The patron's category, whose form it is (patron-form.md, item 30).
    category: PatronCategoryId,
    inputs: &'a [(String, String)],
    waiting: Option<&'a DetailRequest>,
    notice: Option<Notice>,
}

async fn details_page(
    state: &AppState,
    csrf: &str,
    page: DetailsPage<'_>,
    status: StatusCode,
) -> Response {
    let t = &state.inner.i18n;
    let (form, texts) = crate::patron_template::of_category(state, page.category).await;
    let ruled = |field| {
        FormField::ALL
            .into_iter()
            .find(|known| PatronField::of_form(*known) == field)
    };
    let label = |field: PatronField| {
        let name = field_name(field).unwrap_or_default();
        texts.label(t, name, input_of(field).0)
    };
    let inputs = OPAC_FIELDS
        .into_iter()
        .filter(|field| ruled(*field).is_none_or(|field| form.shows(field)))
        .filter_map(|field| {
            let name = field_name(field)?;
            let (_, kind, autocomplete, max) = input_of(field);
            let value = page
                .inputs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            Some(DetailInput {
                name,
                label: label(field),
                help: texts.help(name).cloned(),
                kind,
                autocomplete,
                max,
                value,
                required: ruled(field).is_none_or(|field| form.requires(field)),
            })
        })
        .collect();
    let waiting = page.waiting.map_or_else(Vec::new, |request| {
        request
            .lines
            .iter()
            .map(|(field, _, asked)| (label(*field), asked.clone()))
            .collect()
    });
    let mut response = render(&OpacDetails {
        t,
        csrf,
        inputs,
        waiting,
        notice: page.notice,
    });
    *response.status_mut() = status;
    response
}

/// The record's fields as the form shows them.
fn typed_of(fields: &PatronFields) -> Vec<(String, String)> {
    OPAC_FIELDS
        .into_iter()
        .filter_map(|field| Some((field_name(field)?.to_owned(), shown(fields, field))))
        .collect()
}

/// `POST /conta/dados`: keeps the request, or applies it when the library approves at
/// once (items 49 and 50).
pub(crate) async fn ask_details(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (details, approve) = match opac_details(&state).await {
        Ok(offered) => offered,
        Err(status) => return status.into_response(),
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    let token = fields
        .iter()
        .find(|(name, _)| name == "csrf")
        .map_or("", |(_, value)| value.as_str());
    if !tokens_match(&session.csrf, token) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let reader = Arc::clone(&details);
    let own = match tokio::task::spawn_blocking(move || reader.own(patron)).await {
        Ok(Ok(Some(own))) => own,
        Ok(Ok(None)) => return Redirect::to("/conta/entrar").into_response(),
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    let asked = changes(&own.fields, &fields);
    if asked.is_empty() {
        return Redirect::to("/conta/dados?aviso=igual").into_response();
    }
    let at = jiff::Timestamp::now();
    let done = tokio::task::spawn_blocking(move || details.ask(patron, asked, at, approve)).await;
    let refusal = match done {
        Ok(Ok(Ok(DetailsOutput::Applied(_)))) => {
            return Redirect::to("/conta/dados?aviso=salvo").into_response();
        }
        Ok(Ok(Ok(_))) => return Redirect::to("/conta/dados?aviso=enviado").into_response(),
        Ok(Ok(Err(refusal))) => refusal,
        Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    };
    // The form again, with what was typed and why (item 49).
    let typed: Vec<(String, String)> = typed_of(&own.fields)
        .into_iter()
        .map(|(name, value)| {
            let posted = fields.iter().find(|(key, _)| *key == name);
            (name, posted.map_or(value, |(_, typed)| typed.clone()))
        })
        .collect();
    let page = DetailsPage {
        category: own.fields.category,
        inputs: &typed,
        waiting: own.waiting.as_ref(),
        notice: Some(refused(state.inner.i18n.get(refusal.message_key()))),
    };
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    no_store(details_page(&state, &session.csrf, page, status).await)
}

/// Query string of the staff list after an answer.
#[derive(Deserialize)]
struct ListParams {
    /// What the answer did: `aprovado` or `recusado`, and for a request to erase
    /// `anonimizado` or `apagamento-recusado`.
    feito: Option<String>,
    /// The page of the registrations that wait, from 1.
    pagina: Option<usize>,
}

/// `GET /equipe/leitores/alteracoes`: what patrons sent and that waits for the staff, the
/// registrations made on the OPAC (item 40a), the requests to erase data (item 82) and the
/// requests to change details (item 51), each oldest first.
async fn requests(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let t = &state.inner.i18n;
    let notice = match params.feito.as_deref() {
        Some("aprovado") => vec![ok(t.get("detail-requests-approved"))],
        Some("recusado") => vec![ok(t.get("detail-requests-denied"))],
        Some("anonimizado") => vec![ok(t.get("patron-anonymized"))],
        Some("apagamento-recusado") => vec![ok(t.get("erasure-requests-declined"))],
        _ => Vec::new(),
    };
    let page = params.pagina.unwrap_or(1).max(1);
    list(&state, &headers, page, notice, StatusCode::OK).await
}

/// The list, with `page` of the registrations.
pub(crate) async fn list(
    state: &AppState,
    headers: &HeaderMap,
    page: usize,
    notices: Vec<Notice>,
    status: StatusCode,
) -> Response {
    let session = match open(state, headers, |session| reviews_requests(state, session)) {
        Ok((session, _)) => session,
        Err(response) => return *response,
    };
    let registrations = match crate::waiting_registrations::view(state, &session, page).await {
        Ok(registrations) => registrations,
        Err(response) => return response,
    };
    let edits = manages(&session);
    let actor = session.identity.id;
    let requests = match state.details.clone().filter(|_| edits) {
        Some(details) => match tokio::task::spawn_blocking(move || details.waiting(actor)).await {
            Ok(Ok(found)) => Some(found),
            Ok(Err(_)) | Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        },
        None => None,
    };
    let erasures = match crate::patron_erasure::waiting(state, &session).await {
        Ok(erasures) => erasures,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    let mut response = render(&StaffDetailRequests {
        t,
        csrf: &session.csrf,
        registrations,
        erasures: erasures.map(|found| {
            let view = |request| crate::patron_erasure::view(t, request, &zone);
            found.iter().map(view).collect()
        }),
        requests: requests.map(|found| {
            found
                .iter()
                .map(|request| view(t, request, &zone))
                .collect()
        }),
        notices,
    });
    *response.status_mut() = status;
    response
}

fn view(t: &I18n, request: &DetailRequest, zone: &jiff::tz::TimeZone) -> DetailRequestView {
    DetailRequestView {
        id: request.patron.0,
        name: request.name.clone(),
        cardnumber: request.cardnumber.clone(),
        asked: crate::patrons::shown(t, request.asked_at.to_zoned(zone.clone()).date()),
        lines: request
            .lines
            .iter()
            .map(|(field, now, asked)| (input_of(*field).0, now.clone(), asked.clone()))
            .collect(),
    }
}

/// Fields of an answer.
#[derive(Deserialize)]
struct AnswerForm {
    csrf: String,
    /// `aprovar` or `recusar`.
    acao: String,
}

/// `POST /equipe/leitores/{id}/alteracoes`: approves or denies the patron's request
/// (item 51).
async fn answer(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<AnswerForm>,
) -> Response {
    let (session, desk) = match open(&state, &headers, manages) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let (command, done) = match form.acao.as_str() {
        "aprovar" => (DetailsCommand::Approve(patron), "aprovado"),
        "recusar" => (DetailsCommand::Deny(patron), "recusado"),
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let actor = session.identity.id;
    let outcome =
        tokio::task::spawn_blocking(move || desk.apply(actor, PatronCommand::Details(command)))
            .await;
    match outcome {
        Ok(Ok(_)) => {
            Redirect::to(&format!("/equipe/leitores/alteracoes?feito={done}")).into_response()
        }
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            let text = state.inner.i18n.get(refusal.message_key());
            list(
                &state,
                &headers,
                1,
                vec![refused(text)],
                StatusCode::UNPROCESSABLE_ENTITY,
            )
            .await
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
