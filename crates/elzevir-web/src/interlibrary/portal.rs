// SPDX-License-Identifier: GPL-3.0-or-later
//! `/conta/pedidos-a-outras-bibliotecas`: what patrons ask of other libraries
//! (docs/specs/circulation/interlibrary-loan.md, section 6).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::own::{
    AskStanding, OwnCommand, OwnRequest, OwnRequests, asked_already,
};
use elzevir_app::interlibrary::requests::{
    Place, RequestDetails, RequestError, RequestId, RequestRefusal,
};
use elzevir_app::patron_account::PatronIdentity;
use elzevir_app::purchase_suggestions::SuggestionFields;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::interlibrary::{RequestKind, RequestState};
use elzevir_domain::interlibrary_limits::{AskBar, LimitOf, LimitReached, LimitSpan};
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, IllChoice, Notice, OpacIllForm, OpacIllFound, OpacIllList, OpacIllRow,
};
use serde::Deserialize;

use super::requests::Sent;
use super::{OWN, words};
use crate::circulation::{ok, refused};
use crate::patron_login::{current_patron, no_store, sign_in_then};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::Live;
use crate::{AppState, render};

type Port = Arc<dyn OwnRequests>;

/// Who is signed in, and where they stand.
struct Asker {
    session: Live<PatronIdentity>,
    port: Port,
    standing: AskStanding,
}

impl Asker {
    const fn id(&self) -> PatronId {
        self.session.identity.id
    }
}

fn failed() -> Response {
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn OwnRequests) -> Result<T, RequestError> + Send + 'static,
) -> Result<T, RequestError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(RequestError::Unavailable(error.to_string())))
}

/// Who is signed in; else the sign-in page, which leads back to `address`.
async fn asker(
    state: &AppState,
    headers: &HeaderMap,
    address: &str,
) -> Result<Asker, Box<Response>> {
    let port = state.modules.own_requests().cloned();
    let Some(port) = port.filter(|_| state.has_accounts()) else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    let Some(session) = current_patron(state, headers) else {
        return Err(Box::new(sign_in_then(address)));
    };
    let (patron, day) = (session.identity.id, today(state));
    match with(&port, move |port| port.may_ask(patron, day)).await {
        Ok(Some(standing)) => Ok(Asker {
            session,
            port,
            standing,
        }),
        Ok(None) => Err(Box::new(Redirect::to("/conta/entrar").into_response())),
        Err(_) => Err(Box::new(failed())),
    }
}

/// The address of the list, for the account page of `patron`: not for who may not ask and
/// never did (item 48).
pub(crate) async fn link(state: &AppState, patron: PatronId) -> Option<&'static str> {
    let port = Arc::clone(state.modules.own_requests()?);
    let day = today(state);
    let offers = with(&port, move |port| {
        let standing = port.may_ask(patron, day)?;
        let closed = standing.is_none_or(|standing| standing.bar == Some(AskBar::Category));
        Ok(!closed || !port.own_requests(patron)?.is_empty())
    });
    // The account page stays readable without the link.
    offers.await.unwrap_or(false).then_some(OWN)
}

/// The form of a request that starts with what the record `id` says (item 49).
pub(crate) fn address_of(id: InstanceId) -> String {
    format!("{OWN}/nova?registro={}", id.0)
}

/// Why the patron does not ask on their own, and what they do instead.
fn bar_text(t: &I18n, bar: AskBar) -> String {
    match bar {
        AskBar::Category => t.get("opac-ill-bar-category"),
        AskBar::Expired(day) => t.get_with("opac-ill-bar-expired", "day", &shown(t, day)),
    }
}

/// The limit there is no room under, and what happens to one more.
fn over_text(t: &I18n, limit: LimitReached, waits: bool) -> String {
    let key = match (limit.of, limit.span) {
        (LimitOf::Patron, LimitSpan::Open) => "opac-ill-limit-patron-open",
        (LimitOf::Patron, LimitSpan::Year) => "opac-ill-limit-patron-year",
        (LimitOf::Branch, LimitSpan::Open) => "opac-ill-limit-branch-open",
        (LimitOf::Branch, LimitSpan::Year) => "opac-ill-limit-branch-year",
    };
    let next = t.get(if waits {
        "opac-ill-limit-waits"
    } else {
        "opac-ill-limit-refused"
    });
    let limit = t.get_numbers(key, &[("limit", u64::from(limit.limit))]);
    format!("{limit} {next}")
}

fn refusal_text(t: &I18n, refusal: &RequestRefusal) -> String {
    match refusal {
        RequestRefusal::MayNotAsk(bar) => bar_text(t, *bar),
        RequestRefusal::OverLimit(limit) => over_text(t, *limit, false),
        RequestRefusal::TermsToAccept(_) => t.get("opac-ill-refused-terms"),
        RequestRefusal::NotNow { state, .. } | RequestRefusal::Ended(state) => {
            let at = t.get(state_of(*state, None).0);
            t.get_with("opac-ill-refused-now", "state", &at)
        }
        // What is wrong in a field is said as to the staff.
        other => words::refusal(t, elzevir_domain::interlibrary::Direction::Ours, other),
    }
}

/// Where a request is in the words of who asked, and the class of its chip.
const fn state_of(state: RequestState, place: Option<Place>) -> (&'static str, &'static str) {
    match state {
        RequestState::Asked => ("opac-ill-state-asked", "status-scheduled"),
        RequestState::Approved => ("opac-ill-state-approved", "status-scheduled"),
        RequestState::Sent => ("opac-ill-state-sent", "status-scheduled"),
        RequestState::Promised => ("opac-ill-state-promised", "status-scheduled"),
        RequestState::Received => match place {
            Some(Place::Waits) => ("opac-ill-state-waits", "status-published"),
            Some(Place::Lent) => ("opac-ill-state-lent", "status-published"),
            Some(Place::Back) | None => ("opac-ill-state-back", "status-published"),
        },
        RequestState::Delivered => ("opac-ill-state-delivered", "status-published"),
        // The two of our books at a partner never are a patron's.
        RequestState::SentBack | RequestState::AtPartner | RequestState::CameBack => {
            ("opac-ill-state-back", "status-published")
        }
        RequestState::Refused => ("opac-ill-state-refused", "status-expired"),
        RequestState::Cancelled => ("opac-ill-state-cancelled", "status-expired"),
    }
}

fn row(t: &I18n, one: OwnRequest, open: Option<&(RequestId, String)>) -> OpacIllRow {
    let gives_up = one.may_give_up();
    let (key, status_class) = state_of(one.state, one.place);
    let open = open.filter(|(id, _)| *id == one.id);
    let mut lines = Vec::new();
    if !one.label.is_empty() {
        lines.push(one.label.clone());
    }
    if one.state.is_open() {
        lines.push(t.get_with("opac-ill-pickup-at", "branch", &one.branch));
        if let Some(day) = one.needed_by {
            lines.push(t.get_with("ill-needed-until", "day", &shown(t, day)));
        }
        if one.over_limit {
            lines.push(t.get("opac-ill-over"));
        }
        if let Some(day) = one.given_up_on {
            lines.push(t.get_with("opac-ill-given-up", "day", &shown(t, day)));
        }
    }
    if let Some((day, answer)) = &one.terms {
        lines.push(words::terms_kept(t, *day, answer));
    }
    if let Some((charged, owed)) = one.charged {
        lines.push(words::charged(t, "opac-ill-charged", charged, owed));
    }
    if !one.reason.is_empty() {
        lines.push(t.get_with("opac-ill-reason", "reason", &one.reason));
    }
    if !one.note.is_empty() {
        lines.push(t.get_with("opac-ill-said", "note", &one.note));
    }
    OpacIllRow {
        id: one.id.0,
        about: t.get_texts(
            "opac-ill-about",
            &[
                ("kind", &words::kind(t, one.kind)),
                ("day", &shown(t, one.asked_on)),
            ],
        ),
        lines,
        status: t.get(key),
        status_class,
        says: one.state.is_open(),
        note: open.map_or(one.note, |(_, typed)| typed.clone()),
        open: open.is_some(),
        gives_up,
        title: one.work.title,
        author: one.work.author,
    }
}

/// The list, with what was just done or why not, and the note that was refused.
async fn list_page(
    state: &AppState,
    asker: &Asker,
    (notice, typed): (Option<Notice>, Option<(RequestId, String)>),
) -> Response {
    let patron = asker.id();
    let Ok(own) = with(&asker.port, move |port| port.own_requests(patron)).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let mut response = no_store(render(&OpacIllList {
        t,
        csrf: &asker.session.csrf,
        url: OWN,
        notice,
        bar: asker.standing.bar.map(|bar| bar_text(t, bar)),
        may_ask: asker.standing.bar.is_none(),
        rows: own
            .into_iter()
            .map(|one| row(t, one, typed.as_ref()))
            .collect(),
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

/// `GET /conta/pedidos-a-outras-bibliotecas` (item 53).
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(done): Query<Done>,
) -> Response {
    let asker = match asker(&state, &headers, OWN).await {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    let key = match done.aviso.as_deref() {
        Some("enviado") => Some("opac-ill-sent"),
        Some("desistencia") => Some("opac-ill-gave-up"),
        Some("nota") => Some("opac-ill-note-saved"),
        _ => None,
    };
    let notice = key.map(|key| ok(state.inner.i18n.get(key)));
    list_page(&state, &asker, (notice, None)).await
}

/// What the address of the form starts with (item 49).
#[derive(Deserialize)]
pub(super) struct Start {
    registro: Option<String>,
    titulo: Option<String>,
}

/// `GET /conta/pedidos-a-outras-bibliotecas/nova` (items 48 and 49).
pub(super) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    here: Uri,
    Query(start): Query<Start>,
) -> Response {
    let address = here.path_and_query().map_or(OWN, |here| here.as_str());
    let asker = match asker(&state, &headers, address).await {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    let Ok(record) = crate::opac_suggestions::record_of(start.registro.as_deref()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let sent = match record {
        Some(id) => {
            let viewer = crate::opac_rules::Viewer::of(Some(asker.id()), &headers);
            match crate::opac_suggestions::from_record(&state, viewer, id).await {
                Ok(fields) => Sent::asking_for(fields),
                Err(response) => return response,
            }
        }
        None => Sent::asking_for(SuggestionFields {
            title: start.titulo.unwrap_or_default().chars().take(500).collect(),
            ..SuggestionFields::default()
        }),
    };
    form_page(&state, &asker, sent, Why::Nothing).await
}

/// Why the form is shown again.
enum Why {
    Nothing,
    Refused(String),
    Found(Vec<OpacIllFound>),
}

async fn form_page(state: &AppState, asker: &Asker, sent: Sent, why: Why) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(codes)) = tokio::task::spawn_blocking(move || catalog.codes()).await else {
        return failed();
    };
    let t = &state.inner.i18n;
    let standing = asker.standing;
    let chosen = sent.branch().unwrap_or(standing.branch);
    let warns = !matches!(why, Why::Nothing);
    let (notice, found) = match (standing.bar, why) {
        (Some(bar), _) => (Some(refused(bar_text(t, bar))), Vec::new()),
        (None, Why::Refused(why)) => (Some(refused(why)), Vec::new()),
        (None, Why::Found(found)) => (None, found),
        (None, Why::Nothing) => (None, Vec::new()),
    };
    let status = match &notice {
        _ if standing.bar.is_some() => StatusCode::FORBIDDEN,
        Some(_) => StatusCode::UNPROCESSABLE_ENTITY,
        None => StatusCode::OK,
    };
    let mut response = no_store(render(&OpacIllForm {
        t,
        csrf: &asker.session.csrf,
        url: OWN,
        // A refusal has already said it.
        over: standing
            .reached
            .filter(|_| notice.is_none())
            .map(|limit| over_text(t, limit, standing.past_limit_waits)),
        notice,
        barred: standing.bar.is_some(),
        found,
        confirmed: sent.confirms(),
        terms: sent.terms(t, "opac-ill-terms-accept"),
        typed: sent.typed(None),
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

/// What may make the request needless: one of the patron's own, or what the library has. For
/// a copy, the journal or the book it is in (item 50).
///
/// Koha: `Koha::ILL::Request::Workflow::HistoryCheck` and `::Availability`.
async fn found(
    state: &AppState,
    asker: &Asker,
    (kind, details): (RequestKind, &RequestDetails),
) -> Result<Vec<OpacIllFound>, Response> {
    let (t, work, patron) = (&state.inner.i18n, &details.work, asker.id());
    let own = with(&asker.port, move |port| port.own_requests(patron)).await;
    let own = own.map_err(|_| failed())?;
    let mut found: Vec<OpacIllFound> = asked_already(&own, work)
        .map(|one| OpacIllFound {
            text: t.get("opac-ill-found-own"),
            title: one.work.title.clone(),
            url: OWN.to_owned(),
        })
        .into_iter()
        .collect();
    let said = |text: &str| Some(text.trim().to_owned()).filter(|text| !text.is_empty());
    let looked_for = match kind {
        RequestKind::Loan => said(&work.title).map(|title| SuggestionFields {
            title,
            author: said(&work.author),
            isbn: said(&work.number),
            ..SuggestionFields::default()
        }),
        RequestKind::Copy => said(&work.container).map(|title| SuggestionFields {
            title,
            ..SuggestionFields::default()
        }),
    };
    if let Some(fields) = looked_for
        && let Some(record) = crate::opac_suggestions::duplicate(state, &fields).await?
    {
        found.push(OpacIllFound {
            text: t.get("opac-ill-found-here"),
            title: record.title,
            url: record.url,
        });
    }
    Ok(found)
}

/// `POST /conta/pedidos-a-outras-bibliotecas/nova` (items 48 to 52).
pub(super) async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut sent): Form<Sent>,
) -> Response {
    let asker = match asker(&state, &headers, OWN).await {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    if !tokens_match(&asker.session.csrf, sent.csrf()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(details) = sent.details() else {
        let why = Why::Refused(t.get("ill-refused-no-day"));
        return form_page(&state, &asker, sent, why).await;
    };
    let kind = sent.kind();
    if !sent.confirms() && asker.standing.bar.is_none() && !details.work.title.trim().is_empty() {
        match found(&state, &asker, (kind, &details)).await {
            Ok(found) if found.is_empty() => {}
            Ok(found) => return form_page(&state, &asker, sent, Why::Found(found)).await,
            Err(response) => return response,
        }
    }
    let command = OwnCommand::Ask {
        patron: Some(asker.id()),
        kind,
        details: Box::new(details),
        on: today(&state),
        terms: sent.accepted(),
    };
    match with(&asker.port, move |port| port.write_own(command)).await {
        Ok(_) => Redirect::to(&format!("{OWN}?aviso=enviado")).into_response(),
        Err(RequestError::Refused(refusal)) => {
            let why = Why::Refused(refusal_text(t, &refusal));
            if let RequestRefusal::TermsToAccept(terms) = refusal {
                sent.asks_for(terms);
            }
            form_page(&state, &asker, sent, why).await
        }
        Err(_) => failed(),
    }
}

/// What the forms of the list send.
#[derive(Deserialize)]
pub(super) struct Said {
    csrf: String,
    #[serde(default)]
    nota: String,
}

/// `POST /conta/pedidos-a-outras-bibliotecas/{request}/desistir` (item 54).
pub(super) async fn give_up(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(said): Form<Said>,
) -> Response {
    let (on, at) = (today(&state), Some(crate::patrons::now(&state)));
    write(&state, &headers, (said, None), "desistencia", |patron| {
        OwnCommand::GiveUp {
            patron,
            request: RequestId(number),
            on,
            at,
        }
    })
    .await
}

/// `POST /conta/pedidos-a-outras-bibliotecas/{request}/nota` (item 55).
pub(super) async fn say(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(said): Form<Said>,
) -> Response {
    let (request, note) = (RequestId(number), said.nota.clone());
    let at = Some(crate::patrons::now(&state));
    write(&state, &headers, (said, Some(request)), "nota", |patron| {
        OwnCommand::Say {
            patron,
            request,
            note,
            at,
        }
    })
    .await
}

async fn write(
    state: &AppState,
    headers: &HeaderMap,
    (said, noted): (Said, Option<RequestId>),
    done: &str,
    command: impl FnOnce(Option<PatronId>) -> OwnCommand,
) -> Response {
    let asker = match asker(state, headers, OWN).await {
        Ok(asker) => asker,
        Err(response) => return *response,
    };
    if !tokens_match(&asker.session.csrf, &said.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = command(Some(asker.id()));
    match with(&asker.port, move |port| port.write_own(command)).await {
        Ok(_) => Redirect::to(&format!("{OWN}?aviso={done}")).into_response(),
        Err(RequestError::Refused(RequestRefusal::Unknown)) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Err(RequestError::Refused(refusal)) => {
            let why = refused(refusal_text(&state.inner.i18n, &refusal));
            let typed = noted.map(|request| (request, said.nota));
            list_page(state, &asker, (Some(why), typed)).await
        }
        Err(_) => failed(),
    }
}

impl Sent {
    /// A form that starts with what a record or a search says.
    fn asking_for(fields: SuggestionFields) -> Self {
        Self::starting([
            fields.title,
            fields.author.unwrap_or_default(),
            fields.publisher.unwrap_or_default(),
            fields
                .year
                .map_or_else(String::new, |year| year.to_string()),
            fields.isbn.unwrap_or_default(),
        ])
    }

    fn branch(&self) -> Option<BranchId> {
        self.unit().parse().ok().map(BranchId)
    }
}
