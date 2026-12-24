// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of the assistant beside the staff screens (docs/specs/interface/
//! assistant.md, sections 3 to 5). Every answer is drawn here: the browser receives
//! finished HTML, and nothing the model wrote is anything but text.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Form, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, middleware};
use elzevir_app::assistant::MAX_QUESTION;
use elzevir_app::assistant::host::{AssistantHost, Destination, TurnRefusal};
use elzevir_app::capture_usage::LimitOf;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{AssistantLog, AssistantNoKey, AssistantPanel, AssistantPiece, I18n};

use crate::editing::CSRF_HEADER;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, own_key, render};

mod answering;
mod deposit;
mod edit;
mod guide;
mod name;
mod patron;
mod proposal;
mod renewal;
mod station;
mod talk;

pub(crate) use edit::{failed_edit, subject_detail};
pub use station::AssistantStation;
pub(crate) use talk::Talk;

use answering::{Asker, Open, Question};
use talk::NotStarted;

/// How long one request waits for the answer. A tunnel or a proxy may drop a longer one,
/// so the page asks again.
const WAIT: Duration = Duration::from_secs(25);
/// The question in a form, where a character takes up to twelve bytes, the record or the
/// screen, and who the panel said would answer.
const BODY: usize = MAX_QUESTION * 12 + 512 + MAX_DESTINATION;
/// Names of a provider and of a model in a form, each of up to 256 characters.
const MAX_DESTINATION: usize = 2 * 256 * 12 + 64;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/ia/assistente",
            get(panel).post(ask).layer(DefaultBodyLimit::max(BODY)),
        )
        .route("/equipe/ia/assistente/resposta", get(answered))
        .route("/equipe/ia/assistente/nova", post(start_again))
        .route("/equipe/ia/assistente/leitores", post(patron::search))
        .route("/equipe/ia/assistente/leitor/{n}", get(patron::card))
        .route(
            "/equipe/ia/assistente/proposta/{n}",
            get(proposal::card).post(proposal::confirm),
        )
        .route(
            "/equipe/ia/assistente/proposta/{n}/descartar",
            post(proposal::discard),
        )
        .route("/equipe/ia/assistente/parar", post(stop))
        .layer(middleware::map_response(async |mut response: Response| {
            let never = HeaderValue::from_static("no-store");
            response.headers_mut().insert(header::CACHE_CONTROL, never);
            response
        }))
}

/// Whether the AI button of the bar opens the conversation for this operator.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    session.identity.can(Permission::Assistant)
        && (state.assistant.offers_own_keys()
            || state.assistant.host(session.identity.id).is_some())
}

struct Opened {
    asker: Asker,
    host: Arc<dyn AssistantHost>,
    /// The token of the session's forms.
    csrf: String,
}

impl Opened {
    /// The conversation of the session, if it has one that goes on. One that ended is
    /// forgotten here, and the second value says so.
    fn talk(&self, state: &AppState) -> Result<(Option<Arc<Talk>>, bool), Box<Response>> {
        state
            .inner
            .sessions
            .with_talk(&self.asker.session, &self.asker.identity, |held| {
                let ended = held.take_if(|talk| !talk.goes_on(&self.host));
                (held.clone(), ended.is_some_and(|talk| !talk.is_empty()))
            })
            .ok_or_else(|| gone(state, StatusCode::FORBIDDEN, "assistant-failed-permission").into())
    }
}

fn gone(state: &AppState, status: StatusCode, key: &str) -> Response {
    (status, state.inner.i18n.get(key)).into_response()
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let refused = |status, key| Box::new(gone(state, status, key));
    let signed_out = || refused(StatusCode::UNAUTHORIZED, "assistant-signed-out");
    let session = current_session(state, headers).ok_or_else(signed_out)?;
    let id = cookie(headers, SESSION_COOKIE).ok_or_else(signed_out)?;
    let token = headers
        .get(CSRF_HEADER)
        .and_then(|token| token.to_str().ok())
        .unwrap_or_default();
    if !tokens_match(&session.csrf, token) {
        return Err(signed_out());
    }
    if !session.identity.can(Permission::Assistant) {
        return Err(refused(
            StatusCode::FORBIDDEN,
            "assistant-failed-permission",
        ));
    }
    let host = state.assistant.host(session.identity.id).ok_or_else(|| {
        if own_key::offered(state, &session) && state.assistant.offers_own_keys() {
            refused(StatusCode::PRECONDITION_FAILED, "assistant-no-key")
        } else {
            refused(StatusCode::NOT_FOUND, "assistant-closed")
        }
    })?;
    Ok(Opened {
        asker: Asker {
            session: id,
            branch: session.branch,
            identity: session.identity,
        },
        host,
        csrf: session.csrf,
    })
}

fn log<'a>(t: &'a I18n, talk: Option<&Talk>, ended: bool, csrf: &'a str) -> AssistantLog<'a> {
    AssistantLog {
        t,
        csrf,
        ended,
        turns: talk.map(|talk| talk.turns(t)).unwrap_or_default(),
    }
}

/// `GET /equipe/ia/assistente`: the whole panel, with the conversation of the session.
async fn panel(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers).and_then(|opened| shown(&state, &opened)) {
        // No key answers this person, who may register one: the panel says so.
        Err(response) if response.status() == StatusCode::PRECONDITION_FAILED => {
            let t = &state.inner.i18n;
            render(&AssistantNoKey { t })
        }
        Ok(response) | Err(response) => *response,
    }
}

/// What the panel says of who answers, so that a question goes nowhere else.
fn shown_as(to: &Destination) -> String {
    let whose = if to.own_key { "own" } else { "library" };
    format!("{whose} {} {}", to.provider, to.model)
}

fn shown(state: &AppState, opened: &Opened) -> Result<Box<Response>, Box<Response>> {
    let (talk, ended) = opened.talk(state)?;
    let t = &state.inner.i18n;
    let destination = opened.host.destination();
    Ok(Box::new(render(&AssistantPanel {
        t,
        provider: &destination.provider,
        model: &destination.model,
        own_key: destination.own_key,
        own_offered: state.assistant.offers_own_keys(),
        patrons: patron::accepted(state, opened),
        destination: shown_as(&destination),
        log: log(t, talk.as_deref(), ended, &opened.csrf),
    })))
}

/// `POST /equipe/ia/assistente/nova`: forgets the conversation.
async fn start_again(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let begin = || {
        let opened = open(&state, &headers)?;
        let (talk, _) = opened.talk(&state)?;
        if talk.is_some_and(|talk| talk.is_running()) {
            return Err(gone(&state, StatusCode::CONFLICT, "assistant-busy").into());
        }
        state
            .inner
            .sessions
            .with_talk(&opened.asker.session, &opened.asker.identity, |held| {
                *held = None;
            });
        shown(&state, &opened)
    };
    match begin() {
        Ok(response) | Err(response) => *response,
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    pergunta: String,
    /// Whose key, which provider and which model the panel showed.
    destino: Option<String>,
    /// The record open on the screen, unless the person took it off.
    registro: Option<i64>,
    /// Otherwise the screen, by its route in the registry.
    tela: Option<String>,
    /// The patron the person chose, or the one whose record is open.
    leitor: Option<i64>,
}

/// `POST /equipe/ia/assistente`: takes a question. The answer comes from [`answered`].
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(asked): Form<Asked>,
) -> Response {
    match start(&state, &headers, &asked).await {
        Ok(response) | Err(response) => *response,
    }
}

async fn start(
    state: &AppState,
    headers: &HeaderMap,
    asked: &Asked,
) -> Result<Box<Response>, Box<Response>> {
    let opened = open(state, headers)?;
    let question = asked.pergunta.trim();
    let t = &state.inner.i18n;
    if question.is_empty() {
        return Err(gone(state, StatusCode::UNPROCESSABLE_ENTITY, "assistant-empty").into());
    }
    if question.chars().count() > MAX_QUESTION {
        let limit = MAX_QUESTION.to_string();
        let text = t.get_with("assistant-too-long", "limit", &limit);
        return Err(Box::new(
            (StatusCode::UNPROCESSABLE_ENTITY, text).into_response(),
        ));
    }
    // A key changed since the panel was drawn: nobody's question goes out by an account
    // that the panel did not name (item 2.11).
    if asked.destino.as_deref() != Some(&shown_as(&opened.host.destination())) {
        let key = "assistant-destination-changed";
        return Err(gone(state, StatusCode::PRECONDITION_FAILED, key).into());
    }
    if asked.leitor.is_some() {
        patron::check(state, &opened)?;
    }
    let (held, ended) = opened.talk(state)?;
    let talk = held.unwrap_or_else(|| Arc::new(Talk::new(Arc::clone(&opened.host))));
    // Apart from this request: whoever leaves the page still finds the answer, and a
    // request dropped halfway leaves no conversation that waits for ever.
    let begun = tokio::spawn(begin(
        state.clone(),
        opened.asker,
        Arc::clone(&talk),
        question.to_owned(),
        (
            asked.registro.map(InstanceId),
            asked.tela.clone(),
            asked.leitor.map(PatronId),
        ),
    ));
    match begun.await {
        Ok(Ok(())) => {}
        Ok(Err(NotStarted::Busy)) => {
            return Err(gone(state, StatusCode::CONFLICT, "assistant-busy").into());
        }
        Ok(Err(NotStarted::Refused(refusal))) => return Err(refused(t, refusal).into()),
        Err(_) => return Err(refused(t, TurnRefusal::Unavailable).into()),
    }
    let page = render(&log(t, Some(&talk), ended, &opened.csrf));
    Ok(Box::new((StatusCode::ACCEPTED, page).into_response()))
}

/// Authorizes the question and leaves its answer being made.
async fn begin(
    state: AppState,
    asker: Asker,
    talk: Arc<Talk>,
    text: String,
    (record, screen, patron): (Option<InstanceId>, Option<String>, Option<PatronId>),
) -> Result<(), NotStarted> {
    let open = match (record, screen) {
        (Some(id), _) => still_there(&state, id).await,
        (None, Some(route)) => guide::named(&state, &route).map(Open::Screen),
        (None, None) => None,
    };
    let begun = talk.begin(&text, open.as_ref().map(Open::name), patron.is_some())?;
    let host = Arc::clone(talk.host());
    let actor = asker.identity.id;
    // Committed before anything leaves this server.
    let authorized = tokio::task::spawn_blocking(move || host.authorize(actor))
        .await
        .unwrap_or(Err(TurnRefusal::Unavailable));
    let authorization = match authorized {
        Ok(authorization) => authorization,
        Err(refusal) => {
            talk.withdraw(begun);
            return Err(NotStarted::Refused(refusal));
        }
    };
    let kept = Arc::clone(&talk);
    state
        .inner
        .sessions
        .with_talk(&asker.session, &asker.identity, |held| *held = Some(kept));
    let question = Question {
        text,
        open,
        patron,
        authorization,
    };
    tokio::spawn(answering::run(state, asker, talk, begun, question));
    Ok(())
}

/// The open record and its title. One that is gone, or cannot be read now, does not go
/// with the question.
async fn still_there(state: &AppState, id: InstanceId) -> Option<Open> {
    let state = state.clone();
    tokio::task::spawn_blocking(move || {
        let view = state.inner.opac.catalog.instance(id).ok()??;
        Some(Open::Record(view.id, view.title))
    })
    .await
    .ok()?
}

/// `POST /equipe/ia/assistente/parar`: stops the answer being made. It shows by
/// [`answered`], like any other end.
async fn stop(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers).and_then(|opened| opened.talk(&state)) {
        Ok((talk, _)) => {
            if let Some(talk) = talk {
                talk.stop();
            }
            StatusCode::NO_CONTENT.into_response()
        }
        Err(response) => *response,
    }
}

#[derive(serde::Deserialize)]
struct Seen {
    /// The piece of the answer the page has.
    #[serde(default)]
    visto: u64,
}

/// `GET /equipe/ia/assistente/resposta`: the conversation once nothing in it waits. Until
/// then (202), the answer as far as it is, or nothing when [`WAIT`] brings nothing newer.
async fn answered(
    State(state): State<AppState>,
    Query(Seen { visto }): Query<Seen>,
    headers: HeaderMap,
) -> Response {
    let begin = || {
        let opened = open(&state, &headers)?;
        opened.talk(&state).map(|held| (held, opened.csrf))
    };
    let ((talk, ended), csrf) = match begin() {
        Ok(held) => held,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    if let Some(talk) = &talk
        && let Err(live) = talk.answered(visto, WAIT, t).await
    {
        let piece = live.map(|live| render(&AssistantPiece { live }));
        return (StatusCode::ACCEPTED, piece.unwrap_or_default()).into_response();
    }
    render(&log(t, talk.as_deref(), ended, &csrf))
}

fn refused(t: &I18n, refusal: TurnRefusal) -> Response {
    let (status, text) = match refusal {
        TurnRefusal::NotPermitted => (StatusCode::FORBIDDEN, t.get("assistant-failed-permission")),
        TurnRefusal::Unavailable => (
            StatusCode::SERVICE_UNAVAILABLE,
            t.get("assistant-failed-server"),
        ),
        TurnRefusal::DailyLimit(reached) => {
            let key = match reached.of {
                LimitOf::Institution => "assistant-limit-institution",
                LimitOf::Operator => "assistant-limit-operator",
            };
            (
                StatusCode::TOO_MANY_REQUESTS,
                t.get_with(key, "limit", &reached.limit.to_string()),
            )
        }
    };
    (status, text).into_response()
}
