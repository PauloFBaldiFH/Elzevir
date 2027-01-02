// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/copias`: the copies a patron asks for on the OPAC
//! (docs/specs/circulation/article-copies.md, sections 2 and 3).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::copies::{CopyCommand, CopyOffer, CopyRefusal, OwnCopy};
use elzevir_app::interlibrary::requests::{RequestError, RequestId, RequestRefusal};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_domain::article_copies::MayCopy;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{I18n, IllChoice, Notice, OpacCopies, OpacCopyForm, OpacCopyRow};
use serde::Deserialize;

use super::sent::Sent;
use super::{OWN, Port, with, words};
use crate::circulation::{ok, refused};
use crate::interlibrary::words as shared;
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::{now, shown, today};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

/// Who is signed in, with the port.
type Asker = (Live<PatronIdentity>, Port);

fn failed() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// Who is signed in; else the sign-in page, which leads back to `address`.
fn asker(state: &AppState, headers: &HeaderMap, address: &str) -> Result<Asker, Box<Response>> {
    let port = state.modules.article_copies().cloned();
    let Some(port) = port.filter(|_| state.has_accounts()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    match current_patron(state, headers) {
        Some(session) => Ok((session, port)),
        None => Err(Box::new(sign_in_then(address))),
    }
}

/// The address of the list, for the account page of a patron who asked for any.
pub(crate) async fn link(state: &AppState, patron: PatronId) -> Option<&'static str> {
    let port = Arc::clone(state.modules.article_copies()?);
    let own = with(&port, move |port| port.own_copies(patron)).await;
    // The account page stays readable without the link.
    own.is_ok_and(|own| !own.is_empty()).then_some(OWN)
}

/// `sent` with what the record of the article says, for one that leads to what it is in
/// (item 13).
pub(super) async fn of_the_part(
    state: &AppState,
    part: Option<InstanceId>,
    sent: Sent,
) -> Result<Sent, Response> {
    let Some(part) = part else {
        return Ok(sent);
    };
    let viewer = crate::opac_rules::Viewer::desk();
    let fields = crate::opac_suggestions::from_record(state, viewer, part).await?;
    Ok(sent.starting(fields.title, fields.author.unwrap_or_default()))
}

fn row(t: &I18n, one: OwnCopy) -> OpacCopyRow {
    let (key, status_class) = words::state(one.row.state);
    let open = one.row.state.is_open();
    let mut lines = vec![t.get_with("copies-own-record", "title", &one.row.kept.title)];
    let work = &one.details.work;
    for (label, value) in [
        ("ill-volume", &work.volume),
        ("ill-issue", &work.issue),
        ("copies-date", &work.year),
        ("ill-pages-asked", &work.pages),
        ("copies-chapters", &one.row.kept.chapters),
    ] {
        if !value.is_empty() {
            lines.push(format!("{}: {value}", t.get(label)));
        }
    }
    if open {
        lines.push(t.get_with("opac-ill-pickup-at", "branch", &one.row.branch));
    }
    if let Some((charged, owed)) = one.charged {
        lines.push(shared::charged(t, "opac-ill-charged", charged, owed));
    }
    if !one.reason.is_empty() {
        lines.push(t.get_with("opac-ill-reason", "reason", &one.reason));
    }
    if !one.details.note.is_empty() {
        lines.push(t.get_with("opac-ill-said", "note", &one.details.note));
    }
    OpacCopyRow {
        id: one.row.id.0,
        about: t.get_texts(
            "opac-ill-about",
            &[
                ("kind", &t.get(words::format(one.row.kept.format))),
                ("day", &shown(t, one.row.asked_on)),
            ],
        ),
        lines,
        files: one.row.kept.files,
        status: t.get(key),
        status_class,
        open,
        title: one.row.title,
        author: one.row.author,
    }
}

/// The list, with what was just done or why not.
async fn list_page(state: &AppState, (session, port): &Asker, notice: Option<Notice>) -> Response {
    let patron = session.identity.id;
    let Ok(own) = with(port, move |port| port.own_copies(patron)).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = no_store(render(&OpacCopies {
        t,
        csrf: &session.csrf,
        url: OWN,
        notice,
        rows: own.into_iter().map(|one| row(t, one)).collect(),
    }));
    if wrong && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// What the last action did.
#[derive(Deserialize)]
pub(super) struct Done {
    aviso: Option<String>,
}

/// `GET /conta/copias` (item 21).
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let asker = match asker(&state, &headers, OWN) {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    let key = match done.aviso.as_deref() {
        Some("enviado") => Some("opac-ill-sent"),
        Some("desistencia") => Some("copies-gave-up"),
        _ => None,
    };
    let notice = key.map(|key| ok(state.inner.i18n.get(key)));
    list_page(&state, &asker, notice).await
}

/// What the button of a copy sends.
#[derive(Deserialize)]
pub(super) struct Given {
    csrf: String,
    pedido: i64,
}

/// `POST /conta/copias` (item 17).
pub(super) async fn give_up(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(given): Form<Given>,
) -> Response {
    let asker = match asker(&state, &headers, OWN) {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    if !tokens_match(&asker.0.csrf, &given.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = CopyCommand::GiveUp {
        patron: Some(asker.0.identity.id),
        request: RequestId(given.pedido),
        at: now(&state),
    };
    match with(&asker.1, move |port| port.write_copy(None, command)).await {
        Ok(_) => Redirect::to(&format!("{OWN}?aviso=desistencia")).into_response(),
        Err(RequestError::Refused(RequestRefusal::Unknown)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(RequestError::Refused(why)) => {
            let why = refused(words::refusal(&state.inner.i18n, &why));
            list_page(&state, &asker, Some(why)).await
        }
        Err(_) => failed(),
    }
}

/// What the address of the form starts with.
#[derive(Deserialize)]
pub(super) struct Start {
    registro: Option<i64>,
}

/// `GET /conta/copias/nova` (items 9 and 13).
///
/// Koha: `opac/opac-request-article.pl`.
pub(super) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    here: Uri,
    Query(start): Query<Start>,
) -> Response {
    let address = here.path_and_query().map_or(OWN, |here| here.as_str());
    let asker = match asker(&state, &headers, address) {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    let Some(part) = start.registro.map(InstanceId) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(host) = with(&asker.1, move |port| port.copy_host(part)).await else {
        return failed();
    };
    let (instance, sent) = match host {
        None => (part, Sent::about(part, String::new())),
        Some(host) => {
            let viewer = crate::opac_rules::Viewer::of(Some(asker.0.identity.id), &headers);
            match crate::opac_suggestions::from_record(&state, viewer, part).await {
                Ok(fields) => (
                    host,
                    Sent::about(host, String::new())
                        .starting(fields.title, fields.author.unwrap_or_default()),
                ),
                Err(response) => return response,
            }
        }
    };
    form_page(&state, &asker, instance, (sent, None)).await
}

/// What the patron may ask for, or the answer to a record that is not for them.
async fn offered(
    state: &AppState,
    (session, port): &Asker,
    instance: InstanceId,
) -> Result<CopyOffer, Response> {
    let (patron, day) = (session.identity.id, today(state));
    match with(port, move |port| {
        port.copy_offer(patron, instance, None, day)
    })
    .await
    {
        Ok(Some(offer)) => Ok(offer),
        Ok(None) => Err(StatusCode::NOT_FOUND.into_response()),
        Err(_) => Err(failed()),
    }
}

/// Why the form is shown again, and whether it was for what was typed.
type Why = Option<String>;

async fn form_page(
    state: &AppState,
    asker: &Asker,
    instance: InstanceId,
    (sent, why): (Sent, Why),
) -> Response {
    let offer = match offered(state, asker, instance).await {
        Ok(offer) => offer,
        Err(response) => return response,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    // What no change of the form gets past: who and what the rules let nobody ask for.
    let barred = if offer.may == MayCopy::No {
        Some(CopyRefusal::NotOfThis)
    } else {
        offer.reached.map(CopyRefusal::OverLimit)
    };
    let (warns, chosen) = (why.is_some(), sent.branch().unwrap_or(offer.branch));
    let status = match (&barred, warns) {
        (Some(_), _) => StatusCode::FORBIDDEN,
        (None, true) => StatusCode::UNPROCESSABLE_ENTITY,
        (None, false) => StatusCode::OK,
    };
    let said = (barred.as_ref())
        .map(|why| words::refusal(t, &why.clone().into()))
        .or(why);
    let mut response = no_store(render(&OpacCopyForm {
        t,
        csrf: &asker.0.csrf,
        url: OWN,
        notice: said.map(refused),
        barred: barred.is_some(),
        instance: instance.0,
        record: offer.title.clone(),
        fee: words::fee(t, offer.fee),
        confirms: sent.confirms(),
        terms: sent.terms(t, "opac-ill-terms-accept"),
        fields: sent.fields(t, Some(&offer)),
        branches: codes
            .branches
            .into_iter()
            .map(|branch| IllChoice {
                selected: branch.id == chosen,
                id: branch.id.0,
                name: branch.name,
            })
            .collect(),
        warns,
    }));
    if response.status() == StatusCode::OK {
        *response.status_mut() = status;
    }
    response
}

/// `POST /conta/copias/nova` (items 9 to 12).
pub(super) async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut sent): Form<Sent>,
) -> Response {
    let asker = match asker(&state, &headers, OWN) {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    if !tokens_match(&asker.0.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(instance) = sent.instance() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let (t, patron) = (&state.inner.i18n, asker.0.identity.id);
    if !sent.confirms() {
        let Ok(own) = with(&asker.1, move |port| port.own_copies(patron)).await else {
            return failed();
        };
        if let Some(same) = sent.again(&own) {
            let number = same.row.id.0.to_string();
            let why = t.get_with("copies-own-again", "number", &number);
            return form_page(&state, &asker, instance, (sent.confirmed(), Some(why))).await;
        }
    }
    let command = CopyCommand::Ask {
        patron: Some(patron),
        desk: None,
        asked: Box::new(sent.asked(instance)),
        fee: sent.fee(),
        past_limit: false,
        terms: sent.accepted(),
        at: now(&state),
    };
    match with(&asker.1, move |port| port.write_copy(None, command)).await {
        Ok(_) => Redirect::to(&format!("{OWN}?aviso=enviado")).into_response(),
        Err(RequestError::Refused(refusal)) => {
            let why = words::refusal(t, &refusal);
            if let RequestRefusal::TermsToAccept(terms) = refusal {
                sent.asks_for(terms);
            }
            form_page(&state, &asker, instance, (sent, Some(why))).await
        }
        Err(_) => failed(),
    }
}
