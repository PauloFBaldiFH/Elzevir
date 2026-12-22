// SPDX-License-Identifier: GPL-3.0-or-later
//! The panel of the assistant beside the staff screens (docs/specs/interface/
//! assistant.md, sections 3 to 5). Every answer is drawn here: the browser receives
//! finished HTML, and nothing the model wrote is anything but text.

use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Form, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Router, middleware};
use elzevir_app::assistant::MAX_QUESTION;
use elzevir_app::assistant::host::{AssistantHost, TurnRefusal};
use elzevir_app::capture_usage::LimitOf;
use elzevir_app::staff::Permission;
use elzevir_web_templates::{AssistantLog, AssistantPanel, I18n};

use crate::editing::CSRF_HEADER;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::{SESSION_COOKIE, cookie, current_session};
use crate::{AppState, render};

mod answering;
mod station;
mod talk;

pub use station::AssistantStation;
pub(crate) use talk::Talk;

use answering::{Asker, Question};
use talk::NotStarted;

/// How long one request waits for the answer. A tunnel or a proxy may drop a longer one,
/// so the page asks again.
const WAIT: Duration = Duration::from_secs(25);
/// The question in a form, where a character takes up to twelve bytes.
const BODY: usize = MAX_QUESTION * 12 + 64;

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/ia/assistente",
            get(panel).post(ask).layer(DefaultBodyLimit::max(BODY)),
        )
        .route("/equipe/ia/assistente/resposta", get(answered))
        .route("/equipe/ia/assistente/nova", post(start_again))
        .layer(middleware::map_response(async |mut response: Response| {
            let never = HeaderValue::from_static("no-store");
            response.headers_mut().insert(header::CACHE_CONTROL, never);
            response
        }))
}

/// Whether the AI button of the bar opens the conversation for this operator.
pub(crate) fn offered(state: &AppState, session: &ActiveSession) -> bool {
    state.assistant.is_open() && session.identity.can(Permission::Assistant)
}

struct Opened {
    asker: Asker,
    host: Arc<dyn AssistantHost>,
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
            .ok_or_else(|| gone(state, StatusCode::FORBIDDEN, "assistant-failed-permission"))
    }
}

fn gone(state: &AppState, status: StatusCode, key: &str) -> Box<Response> {
    Box::new((status, state.inner.i18n.get(key)).into_response())
}

fn open(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let refused = |status, key| gone(state, status, key);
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
    let host = state
        .assistant
        .host()
        .ok_or_else(|| refused(StatusCode::NOT_FOUND, "assistant-closed"))?;
    Ok(Opened {
        asker: Asker {
            session: id,
            identity: session.identity,
        },
        host,
    })
}

fn log<'a>(t: &'a I18n, talk: Option<&Talk>, ended: bool) -> AssistantLog<'a> {
    AssistantLog {
        t,
        ended,
        turns: talk.map(Talk::turns).unwrap_or_default(),
    }
}

/// `GET /equipe/ia/assistente`: the whole panel, with the conversation of the session.
async fn panel(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers).and_then(|opened| shown(&state, &opened)) {
        Ok(response) | Err(response) => *response,
    }
}

fn shown(state: &AppState, opened: &Opened) -> Result<Box<Response>, Box<Response>> {
    let (talk, ended) = opened.talk(state)?;
    let t = &state.inner.i18n;
    let destination = opened.host.destination();
    Ok(Box::new(render(&AssistantPanel {
        t,
        provider: &destination.provider,
        model: &destination.model,
        log: log(t, talk.as_deref(), ended),
    })))
}

/// `POST /equipe/ia/assistente/nova`: forgets the conversation.
async fn start_again(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let begin = || {
        let opened = open(&state, &headers)?;
        let (talk, _) = opened.talk(&state)?;
        if talk.is_some_and(|talk| talk.is_running()) {
            return Err(gone(&state, StatusCode::CONFLICT, "assistant-busy"));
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
}

/// `POST /equipe/ia/assistente`: takes a question. The answer comes from [`answered`].
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(asked): Form<Asked>,
) -> Response {
    match start(&state, &headers, asked.pergunta.trim()).await {
        Ok(response) | Err(response) => *response,
    }
}

async fn start(
    state: &AppState,
    headers: &HeaderMap,
    question: &str,
) -> Result<Box<Response>, Box<Response>> {
    let opened = open(state, headers)?;
    let t = &state.inner.i18n;
    if question.is_empty() {
        return Err(gone(
            state,
            StatusCode::UNPROCESSABLE_ENTITY,
            "assistant-empty",
        ));
    }
    if question.chars().count() > MAX_QUESTION {
        let limit = MAX_QUESTION.to_string();
        let text = t.get_with("assistant-too-long", "limit", &limit);
        return Err(Box::new(
            (StatusCode::UNPROCESSABLE_ENTITY, text).into_response(),
        ));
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
    ));
    match begun.await {
        Ok(Ok(())) => {}
        Ok(Err(NotStarted::Busy)) => {
            return Err(gone(state, StatusCode::CONFLICT, "assistant-busy"));
        }
        Ok(Err(NotStarted::Refused(refusal))) => return Err(refused(t, refusal)),
        Err(_) => return Err(refused(t, TurnRefusal::Unavailable)),
    }
    let page = render(&log(t, Some(&talk), ended));
    Ok(Box::new((StatusCode::ACCEPTED, page).into_response()))
}

/// Authorizes the question and leaves its answer being made.
async fn begin(
    state: AppState,
    asker: Asker,
    talk: Arc<Talk>,
    text: String,
) -> Result<(), NotStarted> {
    let (number, model) = talk.begin(&text)?;
    let host = Arc::clone(talk.host());
    let actor = asker.identity.id;
    // Committed before anything leaves this server.
    let authorized = tokio::task::spawn_blocking(move || host.authorize(actor))
        .await
        .unwrap_or(Err(TurnRefusal::Unavailable));
    let authorization = match authorized {
        Ok(authorization) => authorization,
        Err(refusal) => {
            talk.withdraw(number, model);
            return Err(NotStarted::Refused(refusal));
        }
    };
    let kept = Arc::clone(&talk);
    state
        .inner
        .sessions
        .with_talk(&asker.session, &asker.identity, |held| *held = Some(kept));
    let question = Question {
        number,
        text,
        authorization,
    };
    tokio::spawn(answering::run(state, asker, talk, model, question));
    Ok(())
}

/// `GET /equipe/ia/assistente/resposta`: the conversation once nothing in it waits, or
/// "still waiting" (202) after [`WAIT`].
async fn answered(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let begin = || {
        let opened = open(&state, &headers)?;
        opened.talk(&state)
    };
    let (talk, ended) = match begin() {
        Ok(held) => held,
        Err(response) => return *response,
    };
    if let Some(talk) = &talk
        && !talk.answered(WAIT).await
    {
        return StatusCode::ACCEPTED.into_response();
    }
    render(&log(&state.inner.i18n, talk.as_deref(), ended))
}

fn refused(t: &I18n, refusal: TurnRefusal) -> Box<Response> {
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
    Box::new((status, text).into_response())
}
