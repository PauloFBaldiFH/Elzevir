// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/emprestimo-entre-bibliotecas`: the requests between libraries
//! (docs/specs/circulation/interlibrary-loan.md, items 16 to 30).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::batches::BatchId;
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{
    Act, Arrival, Arrived, AskMade, Asker, AskerSeen, CommentMade, Next, Place, QueueQuery,
    REQUESTS_PAGE_SIZE, Request, RequestCommand, RequestDetails, RequestError, RequestId,
    RequestRefusal, RequestRow, Requests, WorkAsked,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, PolicyId};
use elzevir_domain::interlibrary::{Direction, RequestKind, RequestState, Step, steps};
use elzevir_domain::interlibrary_notices::Reach;
use elzevir_domain::interlibrary_terms::{Accepted, Terms};
use elzevir_web_templates::{
    I18n, IllArrival, IllAsk, IllAsks, IllChoice, IllComment, IllDay, IllFact, IllFormPage,
    IllQueuePage, IllRequestPage, IllRow, IllStep, IllTab, IllTerms, IllTyped, Notice, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::partner_told::{self, Reached};
use super::sendings::{self, Stage, Tried};
use super::{REQUESTS, costs, words};
use crate::after_post::{self, Kept};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::patrons::{sees_patrons, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Who sees the requests: whoever handles them, too (item 26).
pub(super) const SEES: [Permission; 2] = [
    Permission::InterlibraryView,
    Permission::InterlibraryRequests,
];
pub(super) const HANDLES: [Permission; 1] = [Permission::InterlibraryRequests];

pub(super) type Port = Arc<dyn Requests>;

pub(super) fn address(request: RequestId) -> String {
    format!("{REQUESTS}/{}", request.0)
}

/// The session and the requests, for who has one of `needed`; else the answer to who has
/// none.
pub(super) fn opened(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Port), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(port) = state.modules.requests().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if needed.iter().any(|one| session.identity.can(*one)) {
        Ok((session, port))
    } else {
        Err(Box::new(crate::refusal::lacks(needed)))
    }
}

/// Does `what` with the port away from the async threads.
pub(super) async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn Requests) -> Result<T, RequestError> + Send + 'static,
) -> Result<T, RequestError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(RequestError::Unavailable(error.to_string())))
}

/// The request, or the answer when it is not there, or not for this account (item 27).
async fn there(
    port: &Port,
    session: &ActiveSession,
    request: RequestId,
) -> Result<Request, Box<Response>> {
    let actor = session.identity.id;
    match with(port, move |port| port.request(actor, request)).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// The answer to what the person did not get wrong.
pub(super) fn failed(error: &RequestError) -> Response {
    match error {
        RequestError::Denied => crate::refusal::lacks(&HANDLES),
        RequestError::Refused(_) | RequestError::Busy | RequestError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// What the last operation left for `page`.
pub(crate) fn left(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Vec<Notice> {
    match after_post::take(state, headers, session, page) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    }
}

/// Leaves `said` for the page at `address` and goes there.
pub(crate) fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Vec<Notice>,
) -> Response {
    let kept = Kept::Notices(said);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    after_post::see_other(state, (headers, session), (address, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

/// The page, with the status of a refusal when it says one.
pub(crate) fn answered(page: &impl askama::Template, refused: bool) -> Response {
    let mut response = render(page);
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The branches the account works at, with `chosen`, or the one it is at, selected.
pub(crate) async fn branches(
    state: &AppState,
    session: &ActiveSession,
    chosen: Option<BranchId>,
    at_active: bool,
) -> Vec<IllChoice> {
    crate::active_branch::branches(state, session)
        .await
        .into_iter()
        .map(|one| IllChoice {
            selected: chosen.map_or(at_active && one.selected, |chosen| chosen.0 == one.id),
            id: one.id,
            name: one.name,
        })
        .collect()
}

/// What the address of the queue asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    passo: String,
    q: String,
    unidade: String,
    /// The batch whose requests are shown alone.
    lote: String,
    /// Anything, for those alone with news of a partner nobody saw.
    novidades: String,
    pagina: Option<usize>,
}

/// `GET /equipe/circulacao/emprestimo-entre-bibliotecas`.
pub(super) async fn queue(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let next = Next::ALL
        .into_iter()
        .find(|next| words::tab(*next).0 == asked.passo);
    let typed: String = asked.q.trim().chars().take(200).collect();
    let branch = asked.unidade.parse().ok().map(BranchId);
    let batch = asked.lote.parse().ok().map(BatchId);
    let of_batch = match batch {
        None => None,
        Some(batch) => match super::batches::named(&state, &session, batch).await {
            Ok(name) => Some((super::batches::address(batch), name)),
            Err(response) => return *response,
        },
    };
    let page = asked.pagina.unwrap_or(1).max(1);
    let query = QueueQuery {
        asked_by: session.identity.id,
        next,
        words: typed.clone(),
        branch,
        batch,
        news: !asked.novidades.is_empty(),
        offset: (page - 1).saturating_mul(REQUESTS_PAGE_SIZE),
    };
    let read = match with(&port, move |port| port.queue(&query)).await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let place = branch.map_or_else(String::new, |branch| branch.0.to_string());
    let step = next.map_or("", |next| words::tab(next).0);
    let lot = batch.map_or_else(String::new, |batch| batch.0.to_string());
    let news = if asked.novidades.is_empty() {
        ""
    } else {
        "&novidades=1"
    };
    let at = |step: &str, page: usize| {
        let words = url_encode(&typed);
        format!("{REQUESTS}?passo={step}&q={words}&unidade={place}&lote={lot}{news}&pagina={page}")
    };
    let mut tabs = vec![IllTab {
        url: at("", 1),
        label: t.get("ill-tab-open"),
        count: read.total(None),
        current: next.is_none(),
    }];
    tabs.extend(Next::ALL.into_iter().map(|of| {
        let (step, label) = words::tab(of);
        IllTab {
            url: at(step, 1),
            label: t.get(label),
            count: read.total(Some(of)),
            current: next == Some(of),
        }
    }));
    let total = read.total(next);
    let shown_so_far = page.saturating_mul(REQUESTS_PAGE_SIZE);
    let more = u64::try_from(shown_so_far).is_ok_and(|shown| shown < total);
    let (names, day) = (sees_patrons(&session), today(&state));
    render(&IllQueuePage {
        t,
        notice: left(&state, &headers, &session, REQUESTS).pop(),
        handles: super::handles_requests(&state, &session),
        tabs,
        step: step.to_owned(),
        of_batch,
        batch: lot.clone(),
        batches: state.modules.request_batches().is_some(),
        filtered: !typed.is_empty() || branch.is_some() || !news.is_empty(),
        news: (super::messages::may_arrive(&state).await || !news.is_empty())
            .then_some(!news.is_empty()),
        branches: branches(&state, &session, branch, false).await,
        total: t.get_numbers("ill-total", &[("count", total)]),
        rows: read
            .rows
            .iter()
            .map(|one| row(t, one, names, day))
            .collect(),
        previous: (page > 1).then(|| at(step, page - 1)),
        next: more.then(|| at(step, page + 1)),
        asked: typed,
    })
}

/// Whether what was asked for is no longer of use, and still waits.
fn late(row: &RequestRow, day: Date) -> bool {
    if row.due.is_some() {
        return sendings::late(row.state, row.due, day);
    }
    row.state.is_open() && row.needed_by.is_some_and(|needed| needed < day)
}

/// The day the queue is in the order of: when our book should be back, or until when what
/// was asked for is of use.
fn row_day(t: &I18n, row: &RequestRow, day: Date) -> String {
    match row.due {
        Some(due) => {
            let key = if late(row, day) {
                "ill-ours-late"
            } else {
                "ill-ours-due"
            };
            t.get_with(key, "day", &shown(t, due))
        }
        None => needed_by(t, row, day),
    }
}

fn needed_by(t: &I18n, row: &RequestRow, day: Date) -> String {
    row.needed_by.map_or_else(String::new, |needed| {
        let key = if late(row, day) {
            "ill-needed-late"
        } else {
            "ill-needed-until"
        };
        t.get_with(key, "day", &shown(t, needed))
    })
}

fn row(t: &I18n, row: &RequestRow, names: bool, day: Date) -> IllRow {
    IllRow {
        href: address(row.id),
        number: row.id.0,
        title: row.title.clone(),
        author: row.author.clone(),
        kind: words::kind(t, row.kind),
        asker: words::asker(t, &row.asker, names),
        partner: row.partner.clone().unwrap_or_default(),
        branch: row.branch.clone(),
        asked_on: shown(t, row.asked_on),
        needed_by: row_day(t, row, day),
        late: late(row, day),
        state: words::state(t, row.direction, (row.state, row.place)),
        marks: marks(t, row),
    }
}

/// The library's own name for where the request is (item 97), and what the staff should know
/// of one made on the OPAC (item 56).
fn marks(t: &I18n, row: &RequestRow) -> Vec<String> {
    let portal = &row.portal;
    let open = row.state.is_open();
    let label = Some(row.label.name.clone()).filter(|name| !name.is_empty());
    [
        row.news.then(|| t.get("ill-mark-news")),
        label,
        (row.batch.as_ref()).map(|(_, name)| t.get_with("ill-mark-batch", "name", name)),
        portal.asked.then(|| t.get("ill-mark-portal")),
        (open && portal.over_limit).then(|| t.get("ill-mark-over-limit")),
        portal.given_up_on.map(|day| {
            let key = if open {
                "ill-mark-given-up"
            } else {
                "ill-mark-gave-up"
            };
            t.get_with(key, "day", &shown(t, day))
        }),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Which form a new request has.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct From {
    de: String,
}

/// `GET /equipe/circulacao/emprestimo-entre-bibliotecas/nova`.
pub(super) async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(from): Query<From>,
) -> Response {
    match opened(&state, &headers, &HANDLES) {
        Ok((session, port)) => {
            let sent = Sent {
                de: from.de,
                ..Sent::default()
            };
            form(&state, (&session, &port), None, (sent, None)).await
        }
        Err(response) => *response,
    }
}

/// `GET /equipe/circulacao/emprestimo-entre-bibliotecas/{request}/alterar`.
pub(super) async fn edit(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &HANDLES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let kept = match there(&port, &session, RequestId(number)).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let sent = Sent::of(&kept);
    form(&state, (&session, &port), Some(&kept), (sent, None)).await
}

/// The form with what was typed, or with what the request says; `why` it was refused.
async fn form(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: Option<&Request>,
    (sent, why): (Sent, Option<String>),
) -> Response {
    let t = &state.inner.i18n;
    let theirs = kept.map_or(sent.is_theirs(), |kept| {
        kept.row.direction == Direction::Theirs
    });
    let partners = if theirs && kept.is_none() {
        match with(port, |port| port.partners_for(None)).await {
            Ok(partners) => choices(partners, sent.parceira.trim()),
            Err(error) => return failed(&error),
        }
    } else {
        Vec::new()
    };
    let (chosen, warns) = (sent.unidade.parse().ok().map(BranchId), why.is_some());
    let page = IllFormPage {
        t,
        csrf: &session.csrf,
        url: kept.map_or_else(
            || format!("{REQUESTS}/nova"),
            |kept| format!("{}/alterar", address(kept.row.id)),
        ),
        back: kept.map_or_else(|| REQUESTS.to_owned(), |kept| address(kept.row.id)),
        notice: why.map(refused),
        heading: t.get(match (kept, theirs) {
            (Some(_), _) => "ill-change",
            (None, false) => "ill-new-ours",
            (None, true) => "ill-new-theirs",
        }),
        is_new: kept.is_none(),
        theirs,
        row_version: kept.map_or(0, |kept| kept.row_version),
        confirms: sent.confirms().then(|| t.get("ill-save-anyway")),
        terms: sent.terms(t, "ill-terms-accept"),
        typed: sent.typed(kept.map(|kept| kept.row.kind)),
        partners,
        branches: branches(state, session, chosen, true).await,
        warns,
    };
    answered(&page, warns)
}

pub(super) fn choices(partners: Vec<(PartnerId, String)>, chosen: &str) -> Vec<IllChoice> {
    partners
        .into_iter()
        .map(|(id, name)| IllChoice {
            id: id.0,
            name,
            selected: id.0.to_string() == chosen,
        })
        .collect()
}

/// What a person sent of a request.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Sent {
    csrf: String,
    versao: i64,
    /// `parceira` when a partner asks.
    de: String,
    cartao: String,
    parceira: String,
    /// `livro` or `copia`.
    tipo: String,
    titulo: String,
    autor: String,
    editora: String,
    ano: String,
    edicao: String,
    numero: String,
    volume: String,
    em: String,
    fasciculo: String,
    paginas: String,
    unidade: String,
    ate: String,
    nota: String,
    /// Filled when what the page warned of was read, and it is sent all the same.
    confirmar: String,
    /// The terms that were read.
    termos: String,
    /// What was answered to them.
    resposta: String,
    /// The works of a batch, one on each line.
    obras: String,
    /// The terms the library asks to accept now; no form sends it.
    #[serde(skip)]
    asked: Option<Terms>,
}

impl Sent {
    /// A form with a title, an author, a publisher, a year and a number.
    pub(super) fn starting([titulo, autor, editora, ano, numero]: [String; 5]) -> Self {
        Self {
            titulo,
            autor,
            editora,
            ano,
            numero,
            ..Self::default()
        }
    }

    pub(super) fn csrf(&self) -> &str {
        &self.csrf
    }

    /// The branch, as the address of its option says it.
    pub(super) fn unit(&self) -> &str {
        &self.unidade
    }

    pub(super) fn confirms(&self) -> bool {
        !self.confirmar.is_empty()
    }

    /// The form of several requests, asked for by whom `de` says.
    pub(super) fn of_batch(de: String) -> Self {
        Self {
            de,
            ..Self::default()
        }
    }

    /// Whether a partner asks.
    pub(super) fn is_theirs(&self) -> bool {
        self.de == "parceira"
    }

    pub(super) fn direction(&self) -> Direction {
        if self.is_theirs() {
            Direction::Theirs
        } else {
            Direction::Ours
        }
    }

    pub(super) fn partner(&self) -> &str {
        self.parceira.trim()
    }

    pub(super) fn card(&self) -> &str {
        self.cartao.trim()
    }

    pub(super) fn works(&self) -> &str {
        &self.obras
    }

    pub(super) fn take_works(&mut self) -> String {
        std::mem::take(&mut self.obras)
    }

    /// Sending the form again goes past what the page warned of.
    pub(super) fn confirms_now(&mut self) {
        "1".clone_into(&mut self.confirmar);
    }

    pub(super) fn confirms_not(&mut self) {
        self.confirmar.clear();
    }

    /// Until which day it is of use; an error when what was typed is not a day.
    pub(super) fn needed_by(&self) -> Result<Option<Date>, jiff::Error> {
        match self.ate.trim() {
            "" => Ok(None),
            day => day.parse().map(Some),
        }
    }

    /// What was accepted, when it was.
    pub(super) fn accepted(&self) -> Option<Accepted> {
        (!self.resposta.trim().is_empty()).then(|| Accepted {
            text: self.termos.clone(),
            answer: self.resposta.clone(),
        })
    }

    /// The form asks for `terms`, whatever was answered before.
    pub(super) fn asks_for(&mut self, terms: Terms) {
        self.resposta.clear();
        self.asked = Some(terms);
    }

    /// The terms in the form: those to accept, with `accept` beside the box, or what was
    /// answered already.
    pub(super) fn terms(&self, t: &I18n, accept: &str) -> Option<IllTerms> {
        if let Some(terms) = &self.asked {
            return Some(IllTerms {
                text: terms.text().to_owned(),
                answers: terms.answers().to_vec(),
                accept: t.get(accept),
                given: None,
            });
        }
        self.accepted().map(|given| IllTerms {
            text: given.text,
            answers: Vec::new(),
            accept: String::new(),
            given: Some(given.answer),
        })
    }

    /// What the form shows of a request that is there.
    fn of(kept: &Request) -> Self {
        let RequestDetails {
            work,
            branch,
            needed_by,
            note,
        } = kept.details.clone();
        Self {
            titulo: work.title,
            autor: work.author,
            editora: work.publisher,
            ano: work.year,
            edicao: work.edition,
            numero: work.number,
            volume: work.volume,
            em: work.container,
            fasciculo: work.issue,
            paginas: work.pages,
            unidade: branch.0.to_string(),
            ate: needed_by.map_or_else(String::new, |day| day.to_string()),
            nota: note,
            ..Self::default()
        }
    }

    pub(super) fn kind(&self) -> RequestKind {
        if self.tipo == "copia" {
            RequestKind::Copy
        } else {
            RequestKind::Loan
        }
    }

    pub(super) fn typed(self, kept: Option<RequestKind>) -> IllTyped {
        IllTyped {
            copy: kept.unwrap_or_else(|| self.kind()) == RequestKind::Copy,
            card: self.cartao,
            title: self.titulo,
            author: self.autor,
            publisher: self.editora,
            year: self.ano,
            edition: self.edicao,
            number: self.numero,
            container: self.em,
            volume: self.volume,
            issue: self.fasciculo,
            pages: self.paginas,
            needed_by: self.ate,
            note: self.nota,
        }
    }

    /// What it says; `None` when the day is not one, which the field of a browser never
    /// sends.
    pub(super) fn details(&self) -> Option<RequestDetails> {
        let needed_by = self.needed_by().ok()?;
        Some(RequestDetails {
            work: WorkAsked {
                title: self.titulo.clone(),
                author: self.autor.clone(),
                publisher: self.editora.clone(),
                year: self.ano.clone(),
                edition: self.edicao.clone(),
                number: self.numero.clone(),
                container: self.em.clone(),
                volume: self.volume.clone(),
                issue: self.fasciculo.clone(),
                pages: self.paginas.clone(),
            },
            // One that is no number is a branch that is not there.
            branch: BranchId(self.unidade.parse().unwrap_or(0)),
            needed_by,
            note: self.nota.clone(),
        })
    }
}

/// `POST /equipe/circulacao/emprestimo-entre-bibliotecas/nova`.
pub(super) async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(mut sent): Form<Sent>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &HANDLES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let past_limit = sent.confirms();
    let Some(details) = sent.details() else {
        let why = t.get("ill-refused-no-day");
        return form(&state, (&session, &port), None, (sent, Some(why))).await;
    };
    let (actor, kind, on) = (session.identity.id, sent.kind(), today(&state));
    let partner = sent
        .is_theirs()
        .then(|| PartnerId(sent.partner().parse().unwrap_or(0)));
    let direction = partner.map_or(Direction::Ours, |_| Direction::Theirs);
    let (card, terms) = (sent.cartao.trim().to_owned(), sent.accepted());
    let done = with(&port, move |port| {
        let asker = match partner {
            Some(partner) => Asker::Partner(partner),
            None => Asker::Patron(port.patron_of_card(actor, &card)?),
        };
        port.write_request(
            actor,
            RequestCommand::Create {
                asker,
                kind,
                details,
                on,
                past_limit,
                terms,
            },
        )
    });
    match done.await {
        Ok(request) => {
            let said = vec![ok(t.get("ill-created"))];
            go(&state, (&headers, &session), &address(request), said)
        }
        Err(RequestError::Refused(refusal)) => {
            let why = words::refusal(t, direction, &refusal);
            match refusal {
                // What was confirmed before stays so.
                RequestRefusal::TermsToAccept(terms) => sent.asks_for(terms),
                // Sending it again confirms this, and nothing else that comes up later.
                RequestRefusal::OverLimit(_) => sent.confirms_now(),
                _ => sent.confirms_not(),
            }
            form(&state, (&session, &port), None, (sent, Some(why))).await
        }
        Err(error) => failed(&error),
    }
}

/// `POST /equipe/circulacao/emprestimo-entre-bibliotecas/{request}/alterar`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Sent>,
) -> Response {
    let request = RequestId(number);
    let (session, port) = match opened(&state, &headers, &HANDLES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let (actor, row_version) = (session.identity.id, sent.versao);
    let done = match sent.details() {
        Some(details) => {
            let command = RequestCommand::Change {
                request,
                row_version,
                details,
            };
            with(&port, move |port| port.write_request(actor, command))
                .await
                .map_err(|error| (Some(error), String::new()))
        }
        None => Err((None, t.get("ill-refused-no-day"))),
    };
    let why = match done {
        Ok(_) => {
            let said = vec![ok(t.get("ill-saved"))];
            return go(&state, (&headers, &session), &address(request), said);
        }
        Err((Some(RequestError::Refused(refusal)), _)) => Err(refusal),
        Err((Some(error), _)) => return failed(&error),
        Err((None, why)) => Ok(why),
    };
    // Read again, with the version of now: somebody may have changed it meanwhile.
    let kept = match there(&port, &session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let why = why.unwrap_or_else(|refusal| words::refusal(t, kept.row.direction, &refusal));
    form(&state, (&session, &port), Some(&kept), (sent, Some(why))).await
}

/// `GET /equipe/circulacao/emprestimo-entre-bibliotecas/{request}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let kept = match there(&port, &session, RequestId(number)).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let notices = left(&state, &headers, &session, &address(kept.row.id));
    page(&state, (&session, &port), &kept, (notices, Done::default())).await
}

/// `GET /equipe/circulacao/emprestimo-entre-bibliotecas/{request}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, port) = match opened(&state, &headers, &SEES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // One of a branch where the account does not work is not there for it (item 27).
    match there(&port, &session, RequestId(number)).await {
        Ok(_) => crate::entity_trail::of_request(&state, &headers, number, &query).await,
        Err(response) => *response,
    }
}

/// What a step asks for, and whether it leads to what was asked for.
const fn asks(step: Step) -> (IllAsks, bool) {
    match step {
        Step::Approve | Step::Make | Step::SendBack | Step::Deliver => (IllAsks::Nothing, true),
        Step::Receive => (IllAsks::Arrival, true),
        Step::Send => (IllAsks::Sending, true),
        Step::Ask => (IllAsks::Partner, true),
        Step::PartnerAccepts => (IllAsks::Reference, true),
        Step::PartnerRefuses | Step::Refuse | Step::Cancel | Step::Lose => (IllAsks::Reason, false),
        Step::Reopen => (IllAsks::Nothing, false),
    }
}

/// The steps that fit; with no patron left, only giving it up does, or sending the book
/// back (item 28). The book of the partner is sent back or given up when it is not lent.
fn fitting(t: &I18n, kept: &Request, reached: &Reached) -> Vec<IllStep> {
    let row = &kept.row;
    let forgotten = row.asker == AskerSeen::Forgotten;
    steps((row.direction, row.kind), row.state)
        .filter(|step| !forgotten || matches!(step, Step::Cancel | Step::SendBack))
        .filter(|_| row.place != Some(Place::Lent))
        .map(|step| {
            let ((act, label), (asks, forward)) = (words::step(step), asks(step));
            IllStep {
                act,
                label: t.get(label),
                asks,
                forward,
                tells: tells(step, row),
                partners: reached.with(t, kept, step),
                answers: Vec::new(),
                hint: (matches!(step, Step::Refuse | Step::Cancel)
                    && row.direction == Direction::Ours)
                    .then(|| t.get("ill-reason-hint")),
            }
        })
        .collect()
}

/// Whether the patron may be told of `step` (item 59). One who gave the request up knows it
/// ends, so for them the box starts empty.
fn tells(step: Step, row: &RequestRow) -> Option<bool> {
    let told = match step {
        Step::Receive => true,
        Step::Refuse | Step::Cancel => row.portal.given_up_on.is_none(),
        _ => return None,
    };
    (row.direction == Direction::Ours).then_some(told)
}

/// Why the patron is not told, when they are not (item 61).
fn unreached(t: &I18n, kept: &Request) -> Option<String> {
    Some(t.get(match kept.reach? {
        Reach::Reached => return None,
        Reach::Unwanted => "ill-tell-unwanted",
        Reach::NoAddress => "ill-tell-no-address",
    }))
}

/// The pages that ask `partners`, those left to ask, by e-mail and by their own systems.
async fn other_ways(
    state: &AppState,
    request: RequestId,
    partners: &[IllChoice],
) -> (Option<String>, Option<String>) {
    let by_mail = state.ask_mail.is_some() && !partners.is_empty();
    let by_system = super::system_ask::has_supplier(state, partners).await;
    let there = |way: &str| format!("{}/{way}", address(request));
    (
        by_mail.then(|| there("pedir-por-email")),
        by_system.then(|| there("pedir-pelo-sistema")),
    )
}

/// The partners left to ask, when one of `steps` asks one; that step is taken off once every
/// partner was asked and none has answered.
async fn left_to_ask(
    port: &Port,
    kept: &Request,
    steps: &mut Vec<IllStep>,
) -> Result<Vec<IllChoice>, RequestError> {
    if steps.iter().all(|step| step.asks != IllAsks::Partner) {
        return Ok(Vec::new());
    }
    let kind = kept.row.kind;
    let mut partners = with(port, move |port| port.partners_for(Some(kind))).await?;
    let any = !partners.is_empty();
    partners.retain(|(id, _)| !kept.waits_for(*id));
    if any && partners.is_empty() {
        steps.retain(|step| step.asks != IllAsks::Partner);
    }
    Ok(choices(partners, ""))
}

async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    kept: &Request,
    (notices, typed): (Vec<Notice>, Done),
) -> Response {
    let t = &state.inner.i18n;
    let (row, day) = (&kept.row, today(state));
    let handles = super::handles_requests(state, session);
    let reached = Reached::of(state, kept).await;
    let mut steps = if handles {
        fitting(t, kept, &reached)
    } else {
        Vec::new()
    };
    if typed.stage != Stage::Typing {
        for step in steps
            .iter_mut()
            .filter(|step| step.asks == IllAsks::Sending)
        {
            step.label = t.get("ill-do-send-anyway");
        }
    }
    for step in &mut steps {
        step.answers = answering(kept, step.act, &typed.parceira);
    }
    let partners = match left_to_ask(port, kept, &mut steps).await {
        Ok(partners) => partners,
        Err(error) => return failed(&error),
    };
    let arrival = if steps.iter().any(|step| step.asks == IllAsks::Arrival) {
        match arrival(port, kept, day, &typed).await {
            Ok(arrival) => Some(arrival),
            Err(error) => return failed(&error),
        }
    } else {
        None
    };
    let sending = if steps.iter().any(|step| step.asks == IllAsks::Sending) {
        match sendings::form(state, (session, port), (row.id, day), &typed).await {
            Ok(sending) => Some(sending),
            Err(Ok(error)) => return failed(&error),
            Err(Err(response)) => return response,
        }
    } else {
        None
    };
    let (by_mail, by_system) = other_ways(state, row.id, &partners).await;
    let refused = notices.iter().any(|notice| notice.refused);
    let page = IllRequestPage {
        t,
        csrf: &session.csrf,
        url: address(row.id),
        notices,
        title: row.title.clone(),
        about: words::about(t, row),
        state: words::state(t, row.direction, (row.state, row.place)),
        late: late(row, day).then(|| {
            t.get(if row.due.is_some() {
                "ill-ours-late-hint"
            } else {
                "ill-late"
            })
        }),
        forgotten: row.asker == AskerSeen::Forgotten && row.state.is_open(),
        row_version: kept.row_version,
        facts: facts(t, session, kept, day),
        note: kept.details.note.clone(),
        marks: marks(t, row),
        patron_note: kept.patron_note.clone(),
        cost: costs::shown(t, session, kept, handles.then_some(&typed)),
        terms: kept.terms.as_ref().map(|terms| {
            let said = words::terms_kept(t, terms.on, &terms.answer);
            (said, terms.text.clone())
        }),
        steps,
        partners,
        names: if handles { own_names(kept) } else { Vec::new() },
        batches: if handles { batches(kept) } else { Vec::new() },
        handles,
        change: (handles && row.state.is_open()).then(|| format!("{}/alterar", address(row.id))),
        typed: typed.motivo,
        arrival,
        sending,
        day: if handles { book_day(t, kept) } else { None },
        way_back: sendings::way_back(kept),
        by_mail,
        by_system,
        still_waits: still_waits(t, kept),
        asks: kept.asks.iter().map(|ask| ask_made(t, ask)).collect(),
        messages: super::messages::section(t, kept, handles),
        tells: reached.section(t, kept).filter(|_| handles),
        reached: kept.reach == Some(Reach::Reached),
        unreached: unreached(t, kept).filter(|_| row.state.is_open()),
        typed_comment: typed.texto,
        comments: kept.comments.iter().map(|one| comment(t, one)).collect(),
    };
    answered(&page, refused)
}

/// The library's own names, with the one the request has (item 97), even when it left the
/// list.
fn own_names(kept: &Request) -> Vec<(String, bool)> {
    let has = &kept.row.label.name;
    let gone = (!has.is_empty() && !kept.names.contains(has)).then_some(has);
    (kept.names.iter().chain(gone))
        .map(|name| (name.clone(), name == has))
        .collect()
}

/// The batches, with the one the request is in, even when it is of a branch where the account
/// does not work.
fn batches(kept: &Request) -> Vec<IllChoice> {
    let of = kept.row.batch.as_ref();
    let elsewhere = of.filter(|(id, _)| kept.batches.iter().all(|(other, _)| other != id));
    (kept.batches.iter().chain(elsewhere))
        .map(|(id, name)| IllChoice {
            id: id.0,
            name: name.clone(),
            selected: of.is_some_and(|(of, _)| of == id),
        })
        .collect()
}

/// The partners one of which the step `act` is an answer of; none when there is only one it
/// can be (item 72).
fn answering(kept: &Request, act: &str, chosen: &str) -> Vec<IllChoice> {
    let is = |step| words::step(step).0 == act;
    if !is(Step::PartnerAccepts) && !is(Step::PartnerRefuses) {
        return Vec::new();
    }
    // The one that promised it can still say that it cannot.
    let promised = (kept.row.state == RequestState::Promised)
        .then(|| {
            kept.asks.iter().rev().find(|ask| {
                ask.answer.is_some_and(|(_, yes)| yes)
                    && kept.row.partner.as_ref() == Some(&ask.partner)
            })
        })
        .flatten();
    let may = (promised.into_iter().chain(kept.waiting()))
        .map(|ask| (ask.id, ask.partner.clone()))
        .collect::<Vec<_>>();
    if may.len() < 2 {
        return Vec::new();
    }
    choices(may, chosen.trim())
}

/// Once one promised it, the partners that were asked too and have not answered.
fn still_waits(t: &I18n, kept: &Request) -> Option<String> {
    let names: Vec<&str> = kept.waiting().map(|ask| ask.partner.as_str()).collect();
    (kept.row.state != RequestState::Sent && !names.is_empty())
        .then(|| t.get_with("ill-still-waits", "partners", &names.join(", ")))
}

/// The form of the book that arrives, with what was typed or what is proposed (item 31).
async fn arrival(
    port: &Port,
    kept: &Request,
    day: Date,
    typed: &Done,
) -> Result<IllArrival, RequestError> {
    let request = kept.row.id;
    let (policies, (days, last)) = with(port, move |port| {
        Ok((port.policies()?, port.proposed(request)?))
    })
    .await?;
    let again = !typed.codigo.is_empty();
    let chosen: Option<i64> = typed.politica.parse().ok();
    // What the partner said of this book is more than what it does in general.
    let (due, label) = super::messages::proposed(kept);
    let in_general = days.and_then(|days| day.checked_add(jiff::Span::new().days(days)).ok());
    Ok(IllArrival {
        barcode: if again {
            typed.codigo.clone()
        } else {
            label.unwrap_or_else(|| Arrival::proposed_barcode(request))
        },
        policies: policies
            .into_iter()
            .map(|(id, name)| IllChoice {
                selected: chosen.or(last.map(|last| last.0)) == Some(id.0),
                id: id.0,
                name,
            })
            .collect(),
        wanted_back: if again {
            typed.devolver.clone()
        } else {
            due.or(in_general)
                .map_or_else(String::new, |back| back.to_string())
        },
        reference: typed.referencia.clone(),
    })
}

/// The day the book of the request goes back to whose it is, to be changed: the one the
/// partner said, with what that does to a loan under way (item 37), or ours (item 46).
fn book_day(t: &I18n, kept: &Request) -> Option<IllDay> {
    let Some(book) = kept.arrived.as_ref().filter(|book| book.item.is_some()) else {
        return sendings::day(t, kept);
    };
    let day = book.wanted_back;
    Some(IllDay {
        label: t.get("ill-wanted-back"),
        day: day.map_or_else(String::new, |day| day.to_string()),
        note: book
            .due_on
            .map(|due| t.get_with("ill-day-lent", "day", &shown(t, due))),
        required: false,
    })
}

/// What the page says of a request; what nobody said is left out.
fn facts(t: &I18n, session: &ActiveSession, kept: &Request, day: Date) -> Vec<IllFact> {
    let (row, work, names) = (&kept.row, &kept.details.work, sees_patrons(session));
    let ours = row.direction == Direction::Ours;
    let to_patron = match &row.asker {
        AskerSeen::Patron { id, .. } if names => Some(format!("/equipe/leitores/{}", id.0)),
        _ => None,
    };
    let plain = |label: &str, value: String| IllFact {
        label: t.get(label),
        value,
        href: None,
    };
    let mut facts = vec![IllFact {
        href: to_patron,
        ..plain("ill-asker", words::asker(t, &row.asker, names))
    }];
    let branch = if ours {
        "ill-branch-pickup"
    } else {
        "ill-branch-answers"
    };
    let said = [
        ("ill-partner-asked", row.partner.clone().unwrap_or_default()),
        ("ill-reference", kept.reference.clone()),
        ("ill-author", work.author.clone()),
        ("ill-publisher", work.publisher.clone()),
        ("ill-year", work.year.clone()),
        ("ill-edition", work.edition.clone()),
        ("ill-number", work.number.clone()),
        ("ill-container", work.container.clone()),
        ("ill-volume", work.volume.clone()),
        ("ill-issue", work.issue.clone()),
        ("ill-pages-asked", work.pages.clone()),
        (branch, row.branch.clone()),
        ("ill-asked-on", shown(t, row.asked_on)),
        ("ill-needed-by", needed_by(t, row, day)),
        (
            "ill-finished-on",
            kept.finished_on.map_or_else(String::new, |on| shown(t, on)),
        ),
        ("ill-reason", kept.reason.clone()),
    ];
    facts.extend(
        said.into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(label, value)| plain(label, value)),
    );
    if let Some((batch, name)) = &row.batch {
        let seen = kept.batches.iter().any(|(id, _)| id == batch);
        facts.push(IllFact {
            href: seen.then(|| super::batches::address(*batch)),
            ..plain("ill-batch", name.clone())
        });
    }
    if let Some(book) = &kept.arrived {
        facts.extend(book_facts(t, book));
    }
    if let Some(book) = &kept.sent {
        facts.extend(sendings::facts(t, book));
    }
    facts
}

/// What the page says of the book of the partner.
fn book_facts(t: &I18n, book: &Arrived) -> Vec<IllFact> {
    let to_book = book
        .item
        .map(|_| format!("/equipe/acervo?q={}", url_encode(&book.barcode)));
    let day = |day: Option<Date>| day.map(|day| shown(t, day));
    [
        ("ill-book", Some(book.barcode.clone()), to_book),
        ("ill-received-on", day(Some(book.received_on)), None),
        ("ill-wanted-back", day(book.wanted_back), None),
        ("ill-due-on", day(book.due_on), None),
    ]
    .into_iter()
    .filter_map(|(label, value, href)| {
        value.map(|value| IllFact {
            label: t.get(label),
            value,
            href,
        })
    })
    .collect()
}

fn ask_made(t: &I18n, ask: &AskMade) -> IllAsk {
    IllAsk {
        partner: ask.partner.clone(),
        asked_on: if !ask.system_number.is_empty() {
            let day = shown(t, ask.asked_on);
            let said = [("day", day.as_str()), ("number", &ask.system_number)];
            t.get_texts("ill-asked-by-system", &said)
        } else if ask.mailed_to.is_empty() {
            shown(t, ask.asked_on)
        } else {
            let day = shown(t, ask.asked_on);
            let said = [("day", day.as_str()), ("address", &ask.mailed_to)];
            t.get_texts("ill-asked-by-mail", &said)
        },
        reference: ask.reference.clone(),
        answer: match ask.answer {
            None => t.get("ill-answer-none"),
            Some((on, false)) if ask.reason.is_empty() => {
                t.get_with("ill-answer-never", "day", &shown(t, on))
            }
            Some((on, true)) => t.get_with("ill-answer-yes", "day", &shown(t, on)),
            Some((on, false)) => t.get_texts(
                "ill-answer-no",
                &[("day", &shown(t, on)), ("reason", &ask.reason)],
            ),
        },
    }
}

fn comment(t: &I18n, one: &CommentMade) -> IllComment {
    let day = shown(t, one.on);
    IllComment {
        when: match &one.by {
            Some(by) => format!("{day} · {by}"),
            None => day,
        },
        text: one.text.clone(),
        told: one.told,
    }
}

/// A step, or a comment.
#[derive(Default, Deserialize)]
#[serde(default)]
pub(super) struct Done {
    csrf: String,
    pub(super) versao: i64,
    pub(super) acao: String,
    parceira: String,
    referencia: String,
    pub(super) motivo: String,
    texto: String,
    /// Filled when the patron is told of the step.
    avisar: String,
    pub(super) codigo: String,
    politica: String,
    pub(super) devolver: String,
    /// The library's own name for where it is.
    nome: String,
    /// The batch it goes in; empty for none.
    lote: String,
    /// The last message of a partner on the page.
    ate: i64,
    /// Filled when the partners are told of the step by their systems.
    contar: String,
    /// What a partner is told by itself, and of which of the times it was asked.
    conta: String,
    vez: i64,
    /// What it costs, and what was paid.
    pub(super) custo: String,
    pub(super) pago: String,
    /// The barcode whose reasons the desk read and confirms.
    pub(super) confirmado: String,
    /// Anything, when the form has the fields of an exception.
    pub(super) excecao: String,
    pub(super) exception_reason: String,
    pub(super) exception_note: String,
    pub(super) authorizer_login: String,
    pub(super) authorizer_password: String,
    /// What the page asks of our book next; no form sends it.
    #[serde(skip)]
    pub(super) stage: Stage,
}

impl Done {
    /// The day whose the book is wants it back, when one was given.
    ///
    /// # Errors
    ///
    /// One that is not in the calendar.
    fn day(&self) -> Result<Option<Date>, jiff::Error> {
        let day = self.devolver.trim();
        if day.is_empty() {
            Ok(None)
        } else {
            day.parse().map(Some)
        }
    }

    /// The act it asks for; `None` for one that is not there.
    fn act(&self) -> Option<Act> {
        let step = Step::ALL
            .into_iter()
            .find(|step| words::step(*step).0 == self.acao)?;
        let reason = || self.motivo.clone();
        let reference = || self.referencia.clone();
        let partner = || PartnerId(self.parceira.trim().parse().unwrap_or(0));
        // Who answered is asked only when it may be more than one.
        let said = || (!self.parceira.trim().is_empty()).then(partner);
        Some(match step {
            Step::Approve => Act::Approve,
            Step::Refuse => Act::Refuse { reason: reason() },
            Step::Ask => Act::Ask {
                partner: partner(),
                reference: reference(),
                by_mail: false,
                system_number: String::new(),
            },
            Step::PartnerAccepts => Act::PartnerAccepts {
                reference: reference(),
                partner: said(),
            },
            Step::PartnerRefuses => Act::PartnerRefuses {
                partner: said(),
                reason: reason(),
            },
            Step::Receive => Act::Receive(Arrival {
                barcode: self.codigo.clone(),
                policy: PolicyId(self.politica.trim().parse().unwrap_or(0)),
                wanted_back: self.day().ok()?,
                reference: reference(),
            }),
            Step::SendBack => Act::SendBack,
            // A book of ours is no act: it goes by the rules of the desk. A copy has its own page.
            Step::Send | Step::Lose | Step::Make => return None,
            Step::Deliver => Act::Deliver,
            Step::Cancel => Act::Cancel { reason: reason() },
            Step::Reopen => Act::Reopen,
        })
    }
}

/// `POST /equipe/circulacao/emprestimo-entre-bibliotecas/{request}`.
pub(super) async fn act(
    State(state): State<AppState>,
    parts: Parts,
    Path(number): Path<i64>,
    Form(done): Form<Done>,
) -> Response {
    let request = RequestId(number);
    let headers = &parts.headers;
    let (session, port) = match opened(&state, headers, &HANDLES) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &done.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if done.acao == "contar" {
        return tell_partner(&state, (headers, &session, &port), request, &done).await;
    }
    let (actor, on) = (session.identity.id, today(&state));
    let command = if done.acao == "comentar" {
        RequestCommand::Comment {
            request,
            text: done.texto.clone(),
            on,
        }
    } else if done.acao == "avisar" {
        RequestCommand::Tell {
            request,
            text: done.texto.clone(),
            at: crate::patrons::now(&state),
        }
    } else if let Some(seen) = super::messages::seen(&done.acao, request, done.ate) {
        seen
    } else if done.day().is_err() {
        return (StatusCode::BAD_REQUEST, "not a day").into_response();
    } else if done.acao == words::step(Step::Send).0 {
        return send(&state, (&parts, &session, &port), request, done).await;
    } else if let Some(lost) = sendings::lost(&state, request, &done) {
        lost
    } else if done.acao == "prazo" {
        RequestCommand::WantBack {
            request,
            row_version: done.versao,
            day: done.day().ok().flatten(),
        }
    } else if done.acao == "custo" {
        costs::price(request, &done)
    } else if done.acao == "nome" {
        RequestCommand::Name {
            request,
            row_version: done.versao,
            name: done.nome.clone(),
        }
    } else if done.acao == "lote" {
        // One that is no number is a batch that is not there.
        let batch = |typed: &str| BatchId(typed.parse().unwrap_or(0));
        RequestCommand::Place {
            request,
            row_version: done.versao,
            batch: Some(done.lote.trim())
                .filter(|typed| !typed.is_empty())
                .map(batch),
        }
    } else if let Some(act) = done.act() {
        RequestCommand::Act {
            request,
            row_version: done.versao,
            act,
            on,
            tell: (!done.avisar.is_empty()).then(|| crate::patrons::now(&state)),
        }
    } else {
        return (StatusCode::BAD_REQUEST, "unknown action").into_response();
    };
    let written = with(&port, move |port| port.write_request(actor, command)).await;
    let refusal = match written {
        Ok(_) => None,
        Err(RequestError::Refused(RequestRefusal::Unknown)) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(RequestError::Refused(refusal)) => Some(refusal),
        Err(error) => return failed(&error),
    };
    // Read again: the page says where it is now, whoever took it there.
    let kept = match there(&port, &session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let Some(refusal) = refusal else {
        let mut said = vec![ok(said(t, &done, &kept.row))];
        if !done.contar.is_empty() {
            match partner_told::with_step(&state, (&session, &port), &kept).await {
                Ok(told) => said.extend(told),
                Err(response) => return response,
            }
        }
        return go(&state, (headers, &session), &address(request), said);
    };
    let why = refused(words::refusal(t, kept.row.direction, &refusal));
    page(&state, (&session, &port), &kept, (vec![why], done)).await
}

/// Tells a partner by its system what the button is for (item 133).
async fn tell_partner(
    state: &AppState,
    (headers, session, port): (&HeaderMap, &ActiveSession, &Port),
    request: RequestId,
    done: &Done,
) -> Response {
    let kept = match there(port, session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let what = (done.vez, done.conta.as_str());
    match partner_told::alone(state, (session, port), &kept, what).await {
        Ok(said) => go(state, (headers, session), &address(request), said),
        Err(response) => response,
    }
}

/// Sends our book to the partner, or says what the desk still has to answer.
async fn send(
    state: &AppState,
    (parts, session, port): (&Parts, &ActiveSession, &Port),
    request: RequestId,
    done: Done,
) -> Response {
    let kept = match there(port, session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let day = done.day().ok().flatten();
    let tried = sendings::send(state, (parts, session, port), &kept, (&done, day)).await;
    // Read again: the page says where it is now, whoever took it there.
    let kept = match there(port, session, request).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    match tried {
        Ok(Tried::Went(told)) => {
            let mut said = vec![ok(said(&state.inner.i18n, &done, &kept.row))];
            said.extend(told);
            go(state, (&parts.headers, session), &address(request), said)
        }
        Ok(Tried::Stayed(why, next)) => {
            let done = Done {
                stage: next,
                ..done
            };
            page(state, (session, port), &kept, (why, done)).await
        }
        Err(error) => failed(&error),
    }
}

/// What was just done: a comment, or where the request is now.
fn said(t: &I18n, done: &Done, row: &RequestRow) -> String {
    if done.acao == "comentar" {
        return t.get("ill-commented");
    }
    if done.acao == "prazo" {
        return t.get("ill-day-changed");
    }
    if done.acao == "avisar" {
        return t.get("ill-told");
    }
    if done.acao == "custo" {
        return t.get("ill-cost-saved");
    }
    if done.acao == "nome" {
        return t.get("ill-name-saved");
    }
    if done.acao == "visto" {
        return t.get("ill-news-were-seen");
    }
    if done.acao == "lote" {
        return t.get("ill-batch-placed");
    }
    let state = words::state(t, row.direction, (row.state, row.place));
    t.get_with("ill-done", "state", &state)
}
