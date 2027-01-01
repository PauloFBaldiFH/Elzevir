// SPDX-License-Identifier: GPL-3.0-or-later
//! Our book that goes to a partner library, on the page of its request
//! (docs/specs/circulation/interlibrary-loan.md, section 5).

use axum::http::request::Parts;
use axum::response::Response;
use elzevir_app::desk_exceptions::DeskException;
use elzevir_app::interlibrary::requests::{
    Request, RequestCommand, RequestError, RequestId, RequestRefusal, Sending, Sent,
};
use elzevir_domain::checkout::Alert;
use elzevir_domain::interlibrary::{RequestState, Step};
use elzevir_web_templates::{I18n, IllDay, IllFact, IllSending, Notice, url_encode};
use jiff::civil::Date;

use super::requests::{Done, Port, with};
use super::words;
use crate::AppState;
use crate::circulation::{Pending, alert_notice, now, offered_reasons, pending, refused};
use crate::on_the_spot::PostedException;
use crate::patrons::shown;
use crate::session::ActiveSession;

/// What the desk still has to say of a book it tried to send.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Stage {
    /// Nothing was tried, or what was typed is wrong.
    #[default]
    Typing,
    /// The rules ask to confirm.
    Confirm,
    /// The rules ask for an exception, with why.
    Exception,
}

/// The form of the book, with what was typed or what is proposed (item 41).
pub(super) async fn form(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    (request, day): (RequestId, Date),
    typed: &Done,
) -> Result<IllSending, Result<RequestError, Response>> {
    let days = with(port, move |port| port.proposed(request))
        .await
        .map_err(Ok)?
        .0;
    let proposed = days
        .and_then(|days| day.checked_add(jiff::Span::new().days(days)).ok())
        .map_or_else(String::new, |day| day.to_string());
    let exception = if typed.stage == Stage::Exception {
        let reasons = offered_reasons(state).await.map_err(Err)?;
        Some(posted(typed).fields(state, session, reasons))
    } else {
        None
    };
    Ok(IllSending {
        barcode: typed.codigo.clone(),
        until: if typed.codigo.is_empty() {
            proposed
        } else {
            typed.devolver.clone()
        },
        confirms: typed.stage != Stage::Typing,
        exception,
    })
}

fn posted(typed: &Done) -> PostedException {
    PostedException {
        reason: typed.exception_reason.clone(),
        note: typed.exception_note.clone(),
        login: typed.authorizer_login.clone(),
        password: typed.authorizer_password.clone(),
    }
}

/// What became of a book the desk tried to send.
pub(super) enum Tried {
    /// It went, with what the desk is told besides.
    Went(Vec<Notice>),
    /// It did not, and why.
    Stayed(Vec<Notice>, Stage),
}

/// Sends the book, with the exception somebody opens at this desk when the form asks for one.
pub(super) async fn send(
    state: &AppState,
    (parts, session, port): (&Parts, &ActiveSession, &Port),
    kept: &Request,
    (done, until): (&Done, Option<Date>),
) -> Result<Tried, RequestError> {
    let exception = match exception(state, (parts, session), kept, done).await {
        Ok(exception) => exception,
        Err(why) => return Ok(Tried::Stayed(vec![refused(why)], Stage::Exception)),
    };
    let command = RequestCommand::Send {
        request: kept.row.id,
        row_version: done.versao,
        sending: Sending {
            barcode: done.codigo.clone(),
            until,
            // What was confirmed is this barcode, not one typed over it.
            confirmed: exception.is_some()
                || (!done.confirmado.is_empty() && done.confirmado == done.codigo.trim()),
            exception,
        },
        at: now(state),
    };
    let actor = session.identity.id;
    let t = &state.inner.i18n;
    match with(port, move |port| port.send_ours(actor, command)).await {
        Ok(alerts) => Ok(Tried::Went(told(t, &alerts))),
        Err(RequestError::Refused(RequestRefusal::NotLent(why))) => {
            let next = match pending(&why) {
                Some(Pending::Confirm) => Stage::Confirm,
                Some(Pending::Exception(_)) => Stage::Exception,
                None => Stage::Typing,
            };
            let lines = crate::loan_refusals::explained(state, session, &why).await;
            Ok(Tried::Stayed(lines, next))
        }
        Err(RequestError::Refused(RequestRefusal::Unknown)) => Err(RequestRefusal::Unknown.into()),
        Err(RequestError::Refused(refusal)) => {
            let why = words::refusal(t, kept.row.direction, &refusal);
            Ok(Tried::Stayed(vec![refused(why)], Stage::Typing))
        }
        Err(error) => Err(error),
    }
}

fn told(t: &I18n, alerts: &[Alert]) -> Vec<Notice> {
    alerts.iter().map(|alert| alert_notice(t, alert)).collect()
}

/// The exception of a form that asked for one; the words of why nobody authorized it.
async fn exception(
    state: &AppState,
    (parts, session): (&Parts, &ActiveSession),
    kept: &Request,
    done: &Done,
) -> Result<Option<DeskException>, String> {
    if done.excecao.is_empty() {
        return Ok(None);
    }
    let from = (crate::staff::origin(parts), Some(kept.details.branch));
    crate::on_the_spot::given(state, session, from, &posted(done))
        .await
        .map(Some)
}

/// The day we want our book back, to be changed while it is away (item 46).
pub(super) fn day(t: &I18n, kept: &Request) -> Option<IllDay> {
    let book = kept.sent.as_ref().filter(|book| book.away)?;
    Some(IllDay {
        label: t.get("ill-ours-until"),
        day: book.due_on.to_string(),
        note: None,
        required: true,
    })
}

/// Where the desk reads the book when it is back; no step does it (item 45).
pub(super) fn way_back(kept: &Request) -> Option<String> {
    let book = kept.sent.as_ref().filter(|book| book.away)?;
    let code = url_encode(&book.barcode);
    Some(format!("/equipe/circulacao/devolucao?codigo={code}"))
}

/// What the page says of our book.
pub(super) fn facts(t: &I18n, book: &Sent) -> Vec<IllFact> {
    let to_book = format!("/equipe/acervo?q={}", url_encode(&book.barcode));
    let plain = |label: &str, value: String, href: Option<String>| IllFact {
        label: t.get(label),
        value,
        href,
    };
    let said = match &book.title {
        Some(title) => format!("{} · {title}", book.barcode),
        None => book.barcode.clone(),
    };
    let mut facts = vec![
        plain("ill-ours-book", said, Some(to_book)),
        plain("ill-ours-sent-on", shown(t, book.sent_on), None),
    ];
    if book.away {
        facts.push(plain("ill-ours-until", shown(t, book.due_on), None));
    }
    facts
}

/// The command of the step that gives up a book the partner does not give back.
pub(super) fn lost(state: &AppState, request: RequestId, done: &Done) -> Option<RequestCommand> {
    (done.acao == words::step(Step::Lose).0).then(|| RequestCommand::Lose {
        request,
        row_version: done.versao,
        reason: done.motivo.clone(),
        at: now(state),
    })
}

/// Whether our book should be back already.
pub(super) fn late(state: RequestState, due: Option<Date>, day: Date) -> bool {
    state == RequestState::AtPartner && due.is_some_and(|due| due < day)
}
