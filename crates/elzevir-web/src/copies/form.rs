// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/copias/nova`: a copy asked for at the desk, and the correction of one
//! (docs/specs/circulation/article-copies.md, sections 1 and 2).

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::interlibrary::copies::{CopyCommand, CopyOffer, CopyPage, CopyRefusal};
use elzevir_app::interlibrary::requests::{RequestError, RequestId, RequestRefusal};
use elzevir_domain::article_copies::MayCopy;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{CopyFormPage, Notice};

use super::sent::Sent;
use super::{PATH, Port, address, failed, opened, with, words};
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::interlibrary::requests::{answered, branches, go};
use crate::patrons::{now, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// Who it is for and what they may ask for, once the record and the card are known.
struct Known {
    patron: PatronId,
    instance: InstanceId,
    offer: CopyOffer,
}

/// The record in the form, or the one it is in when it has no Item of its own (item 13).
async fn hosted(port: &Port, sent: &Sent) -> Result<Option<InstanceId>, RequestError> {
    let Some(instance) = sent.instance() else {
        return Ok(None);
    };
    let host = with(port, move |port| port.copy_host(instance)).await?;
    Ok(Some(host.unwrap_or(instance)))
}

/// What the form is about: nothing yet, while the card was not said; or why it goes no
/// further.
async fn known(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    (instance, card): (InstanceId, &str),
    desk: BranchId,
) -> Result<Result<Option<Known>, RequestRefusal>, RequestError> {
    let card = card.trim().to_owned();
    if card.is_empty() {
        return Ok(Ok(None));
    }
    let (actor, day) = (session.identity.id, today(state));
    with(port, move |port| {
        let Some(patron) = port.copy_patron(actor, &card)? else {
            return Ok(Err(RequestRefusal::UnknownPatron));
        };
        let offer = port.copy_offer(patron, instance, Some(desk), day)?;
        Ok(match offer {
            None => Err(CopyRefusal::UnknownTitle.into()),
            Some(offer) if offer.may == MayCopy::No => Err(CopyRefusal::NotOfThis.into()),
            Some(offer) => Ok(Some(Known {
                patron,
                instance,
                offer,
            })),
        })
    })
    .await
}

/// The branch of the desk; zero, which is no branch, when the account works at none.
async fn desk_of(state: &AppState, session: &ActiveSession) -> BranchId {
    let active = crate::active_branch::active(state, session).await;
    active.unwrap_or(BranchId(0))
}

/// `GET /equipe/circulacao/copias/nova`.
pub(super) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(mut sent): Query<Sent>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let about = sent.instance();
    let instance = match hosted(&port, &sent).await {
        Ok(Some(instance)) => instance,
        Ok(None) => return form(&state, &session, None, (sent, None)).await,
        Err(error) => return failed(&error),
    };
    if about != Some(instance) {
        sent = match super::portal::of_the_part(&state, about, sent).await {
            Ok(sent) => sent,
            Err(response) => return response,
        };
    }
    let desk = desk_of(&state, &session).await;
    let card = sent.cartao.clone();
    match known(&state, (&session, &port), (instance, &card), desk).await {
        Ok(Ok(known)) => form(&state, &session, known, (sent, None)).await,
        Ok(Err(why)) => form(&state, &session, None, (sent, Some(why))).await,
        Err(error) => failed(&error),
    }
}

/// The form: first the card, then what may be asked of the record.
async fn form(
    state: &AppState,
    session: &ActiveSession,
    known: Option<Known>,
    (sent, why): (Sent, Option<RequestRefusal>),
) -> Response {
    let t = &state.inner.i18n;
    let notice = why.as_ref().map(|why| refused(words::refusal(t, why)));
    page(state, session, known.as_ref(), (sent, notice)).await
}

async fn page(
    state: &AppState,
    session: &ActiveSession,
    known: Option<&Known>,
    (sent, notice): (Sent, Option<Notice>),
) -> Response {
    let t = &state.inner.i18n;
    let offer = known.map(|known| &known.offer);
    let warns = notice.is_some();
    let page = CopyFormPage {
        t,
        csrf: &session.csrf,
        url: format!("{PATH}/nova"),
        back: PATH.to_owned(),
        heading: t.get("copies-new"),
        notice,
        row_version: 0,
        instance: known
            .map(|known| known.instance)
            .or_else(|| sent.instance())
            .map(|instance| instance.0),
        card: sent.cartao.clone(),
        record: offer.map(|offer| offer.title.clone()),
        fee: offer.map(|offer| words::fee(t, offer.fee)),
        over: offer
            .and_then(|offer| offer.reached)
            .map(|limit| words::refusal(t, &CopyRefusal::OverLimit(limit).into())),
        confirms: sent.confirms(),
        terms: sent.terms(t, "ill-terms-accept"),
        fields: offer.map(|offer| sent.fields(t, Some(offer))),
        branches: branches(state, session, sent.branch(), true).await,
        warns,
    };
    answered(&page, warns)
}

/// `POST /equipe/circulacao/copias/nova`.
pub(super) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut sent): Form<Sent>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(instance) = sent.instance() else {
        return form(&state, &session, None, (sent, None)).await;
    };
    let desk = desk_of(&state, &session).await;
    let card = sent.cartao.clone();
    let known = match known(&state, (&session, &port), (instance, &card), desk).await {
        Ok(Ok(Some(known))) => known,
        Ok(Ok(None)) => return form(&state, &session, None, (sent, None)).await,
        Ok(Err(why)) => return form(&state, &session, None, (sent, Some(why))).await,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let patron = known.patron;
    if !sent.confirms() {
        let own = match with(&port, move |port| port.own_copies(patron)).await {
            Ok(own) => own,
            Err(error) => return failed(&error),
        };
        if let Some(same) = sent.again(&own) {
            let number = same.row.id.0.to_string();
            let why = refused(t.get_with("copies-again", "number", &number));
            return page(
                &state,
                &session,
                Some(&known),
                (sent.confirmed(), Some(why)),
            )
            .await;
        }
    }
    let command = CopyCommand::Ask {
        patron: Some(patron),
        desk: Some(desk),
        asked: Box::new(sent.asked(instance)),
        fee: sent.fee(),
        past_limit: sent.past_limit(),
        terms: sent.accepted(),
        at: now(&state),
    };
    let actor = session.identity.id;
    match with(&port, move |port| port.write_copy(Some(actor), command)).await {
        Ok(request) => {
            let said = vec![ok(t.get("copies-created"))];
            go(&state, (&headers, &session), &address(request), said)
        }
        Err(RequestError::Refused(why)) => {
            match &why {
                RequestRefusal::TermsToAccept(terms) => sent.asks_for(terms.clone()),
                RequestRefusal::Copy(CopyRefusal::OverLimit(_)) => sent.goes_past(),
                _ => {}
            }
            form(&state, &session, Some(known), (sent, Some(why))).await
        }
        Err(error) => failed(&error),
    }
}

/// The copy, or the answer when it is not there, or not for this account.
pub(super) async fn there(
    port: &Port,
    session: &ActiveSession,
    request: RequestId,
) -> Result<CopyPage, Box<Response>> {
    let actor = session.identity.id;
    match with(port, move |port| port.copy(actor, request)).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// `GET /equipe/circulacao/copias/{request}/alterar`.
pub(super) async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match there(&port, &session, RequestId(number)).await {
        Ok(kept) => {
            let sent = Sent::of(&kept.row.kept, &kept.details);
            changing(&state, &session, &kept, (sent, None)).await
        }
        Err(response) => *response,
    }
}

async fn changing(
    state: &AppState,
    session: &ActiveSession,
    kept: &CopyPage,
    (sent, why): (Sent, Option<RequestRefusal>),
) -> Response {
    let t = &state.inner.i18n;
    let page = CopyFormPage {
        t,
        csrf: &session.csrf,
        url: format!("{}/alterar", address(kept.row.id)),
        back: address(kept.row.id),
        heading: t.get("copies-change"),
        row_version: kept.row_version,
        instance: None,
        card: String::new(),
        record: Some(kept.row.kept.title.clone()),
        fee: None,
        over: None,
        confirms: false,
        terms: None,
        fields: Some(sent.fields(t, None)),
        branches: branches(state, session, sent.branch(), true).await,
        warns: why.is_some(),
        notice: why.as_ref().map(|why| refused(words::refusal(t, why))),
    };
    answered(&page, why.is_some())
}

/// `POST /equipe/circulacao/copias/{request}/alterar`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Sent>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let request = RequestId(number);
    let kept = match there(&port, &session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let command = CopyCommand::Change {
        request,
        row_version: sent.versao,
        details: Box::new(sent.details(Some(&kept.details))),
        chapters: sent.chapters(),
        contents_only: sent.contents_only(),
    };
    let actor = session.identity.id;
    match with(&port, move |port| port.write_copy(Some(actor), command)).await {
        Ok(_) => {
            let said = vec![ok(state.inner.i18n.get("ill-saved"))];
            go(&state, (&headers, &session), &address(request), said)
        }
        Err(RequestError::Refused(why)) => {
            // Read again, for the version and what somebody else wrote meanwhile.
            match there(&port, &session, request).await {
                Ok(kept) => changing(&state, &session, &kept, (sent, Some(why))).await,
                Err(response) => *response,
            }
        }
        Err(error) => failed(&error),
    }
}
