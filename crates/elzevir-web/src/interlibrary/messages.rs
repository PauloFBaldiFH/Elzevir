// SPDX-License-Identifier: GPL-3.0-or-later
//! What the systems of the partner libraries say, and what they are told: the address where it arrives, and the page
//! of the request (docs/specs/circulation/interlibrary-loan.md, section 16).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use axum::Extension;
use axum::body::{Body, to_bytes};
use axum::extract::{ConnectInfo, State};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use elzevir_app::interlibrary::partner_answers::{
    AnswerDoor, MAX_LABEL_CHARS, MAX_MESSAGE_BYTES, MessageId, MessageKept, News, Said, WhyNot,
};
use elzevir_app::interlibrary::requests::{Request, RequestCommand, RequestId};
use elzevir_web_templates::{I18n, IllMessage, IllMessages};
use jiff::civil::Date;

use crate::AppState;
use crate::patron_login::WINDOW;
use crate::patrons::shown;

/// The door, when it exists now.
///
/// # Errors
///
/// When it cannot be read.
async fn opened(state: &AppState) -> Result<Option<Arc<dyn AnswerDoor>>, StatusCode> {
    let Some(door) = state.modules.answer_door().cloned() else {
        return Ok(None);
    };
    let asked = Arc::clone(&door);
    match tokio::task::spawn_blocking(move || asked.is_open()).await {
        Ok(Ok(open)) => Ok(open.then_some(door)),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

/// Whether a partner has a system, so that there may be news of it. When it cannot be read,
/// the queue goes without the filter.
pub(super) async fn may_arrive(state: &AppState) -> bool {
    matches!(opened(state).await, Ok(Some(_)))
}

/// `POST /iso18626`, the address of the answers (items 123, 124 and 128).
pub(super) async fn hear(
    State(state): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    method: Method,
    body: Body,
) -> Response {
    let door = match opened(&state).await {
        Ok(Some(door)) => door,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(status) => return status.into_response(),
    };
    if method != Method::POST {
        let allow = [(header::ALLOW, "POST")];
        return (StatusCode::METHOD_NOT_ALLOWED, allow).into_response();
    }
    // Where the address is not known, everybody shares one count.
    let from = peer.map_or_else(String::new, |peer| peer.0.0.ip().to_canonical().to_string());
    if state.inner.partner_numbers.locked(&from, Instant::now()) {
        let wait = [(header::RETRY_AFTER, HeaderValue::from(WINDOW.as_secs()))];
        return (StatusCode::TOO_MANY_REQUESTS, wait).into_response();
    }
    let Ok(message) = to_bytes(body, MAX_MESSAGE_BYTES).await else {
        return StatusCode::PAYLOAD_TOO_LARGE.into_response();
    };
    let at = crate::patrons::now(&state);
    let words = Arc::clone(&state.inner);
    let heard = tokio::task::spawn_blocking(move || {
        door.hear(&message, &at, &|reason| why(&words.i18n, reason))
    });
    match heard.await {
        Ok(Ok(reply)) => {
            if reply.wrong_number {
                state.inner.partner_numbers.failed(&from, Instant::now());
            }
            let kind = [(header::CONTENT_TYPE, "application/xml; charset=utf-8")];
            (kind, reply.document).into_response()
        }
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// Why a partner cannot, for the answer that is kept and for the page.
fn why(t: &I18n, reason: Option<WhyNot>) -> String {
    reason.map_or_else(
        || t.get("ill-why-none"),
        |reason| t.get(&format!("ill-why-{}", reason.as_str().replace('_', "-"))),
    )
}

/// What a partner said, in the words of the library.
pub(super) fn news(t: &I18n, news: News) -> String {
    t.get(&format!("ill-news-{}", news.as_str().replace('_', "-")))
}

/// What the partners said of a request and were told, for its page; `None` when nothing went
/// by their systems. Who `handles` it says that it was seen.
pub(super) fn section(t: &I18n, kept: &Request, handles: bool) -> Option<IllMessages> {
    let last = kept.messages.first()?;
    Some(IllMessages {
        last: (handles && kept.row.news).then_some(last.id.0),
        rows: kept.messages.iter().map(|one| message(t, one)).collect(),
    })
}

fn message(t: &I18n, one: &MessageKept) -> IllMessage {
    let day = |key: &str, day: Option<Date>| day.map(|day| t.get_with(key, "day", &shown(t, day)));
    let label = (!one.label.is_empty()).then(|| t.get_with("ill-news-label", "label", &one.label));
    let (who, says) = match one.said {
        Said::Partner(said) => (one.partner.clone(), news(t, said)),
        Said::Us(what) => (
            t.get_with("ill-told-to", "partner", &one.partner),
            super::partner_told::told(t, what),
        ),
    };
    IllMessage {
        when: format!("{} · {who}", shown(t, one.on)),
        says,
        why: one.why.map(|reason| why(t, Some(reason))),
        facts: [
            day("ill-news-due", one.due),
            day("ill-news-expected", one.expected),
            label,
        ]
        .into_iter()
        .flatten()
        .collect(),
        note: one.note.clone(),
        unseen: !one.seen,
    }
}

/// The day and the label the partner that sends the book gave last, for the form of its
/// arrival to propose (item 127). A label no Item takes is only on the page.
pub(super) fn proposed(kept: &Request) -> (Option<Date>, Option<String>) {
    let mut of = (kept.messages.iter())
        .filter(|one| kept.row.partner.as_ref() == Some(&one.partner))
        .fold((None, None), |(due, label), one| {
            (
                due.or(one.due),
                label.or_else(|| Some(one.label.clone()).filter(|label| !label.is_empty())),
            )
        });
    of.1 = of.1.filter(|label| {
        label.chars().count() <= elzevir_app::listing::MAX_CODE_CHARS.min(MAX_LABEL_CHARS)
            && !label.chars().any(char::is_whitespace)
    });
    of
}

/// The command of the button that says the news were seen, when `act` is it.
pub(super) fn seen(act: &str, request: RequestId, last: i64) -> Option<RequestCommand> {
    (act == "visto").then_some(RequestCommand::SeeNews {
        request,
        last: MessageId(last),
    })
}
