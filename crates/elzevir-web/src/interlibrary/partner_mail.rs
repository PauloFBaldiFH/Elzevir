// SPDX-License-Identifier: GPL-3.0-or-later
//! `…/{request}/pedir-por-email`: partner libraries asked by e-mail for a book or a copy
//! (docs/specs/circulation/interlibrary-loan.md, section 8).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::interlibrary::partner_mail::{
    AskMail, AskMessage, AskedByMail, NotMailed, PartnerMail, ask_by_mail,
};
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{RequestId, RequestRefusal, WorkAsked};
use elzevir_app::registries::BranchContact;
use elzevir_app::serial_claims::Recipient;
use elzevir_domain::interlibrary::{RequestKind, Step, after};
use elzevir_domain::notice_text::{NoticeText, NoticeTextKind, checked_message, fill, fill_lines};
use elzevir_web_templates::{I18n, IllMailPage, IllMailed, Notice};
use jiff::civil::Date;

use super::requests::{HANDLES, Port, address, answered, failed, go, opened, with};
use super::words;
use crate::AppState;
use crate::circulation::{ok, refused};
use crate::patrons::{shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// What the message says of a request; who asked is not here, and never goes (item 71).
pub(crate) struct About<'a> {
    pub(crate) number: i64,
    pub(crate) kind: RequestKind,
    pub(crate) work: &'a WorkAsked,
    pub(crate) needed_by: Option<Date>,
}

impl About<'_> {
    /// `text` filled in for the branch named `library`. A line whose placeholders all have
    /// nothing to say is left out, and the subject stays one line.
    pub(crate) fn written(
        &self,
        t: &I18n,
        (library, contact): (&str, &BranchContact),
        text: &NoticeText,
    ) -> NoticeText {
        let number = self.number.to_string();
        let kind = words::kind(t, self.kind);
        let work = described(t, self.work);
        let date = self.needed_by.map_or_else(String::new, |day| shown(t, day));
        let given = |value: &Option<String>| value.clone().unwrap_or_default();
        let (street, phone) = (given(&contact.address), given(&contact.phone));
        let (email, site) = (given(&contact.email), given(&contact.url));
        let values = |work| {
            [
                ("library", library),
                ("address", &street),
                ("phone", &phone),
                ("email", &email),
                ("site", &site),
                ("number", &number),
                ("kind", &kind),
                ("work", work),
                ("date", &date),
            ]
        };
        NoticeText {
            subject: fill(&text.subject, &values(&work.replace('\n', "; "))),
            body: fill_lines(&text.body, &values(&work)),
        }
    }
}

/// What was described, a line for each thing that was said.
pub(super) fn described(t: &I18n, work: &WorkAsked) -> String {
    [
        ("ill-work-title", &work.title),
        ("ill-author", &work.author),
        ("ill-container", &work.container),
        ("ill-publisher", &work.publisher),
        ("ill-year", &work.year),
        ("ill-edition", &work.edition),
        ("ill-volume", &work.volume),
        ("ill-issue", &work.issue),
        ("ill-pages-asked", &work.pages),
        ("ill-number", &work.number),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .map(|(label, value)| {
        t.get_texts(
            "notice-partner-request-line",
            &[("label", &t.get(label)), ("value", value.trim())],
        )
    })
    .collect::<Vec<_>>()
    .join("\n")
}

/// The built-in text, written after Koha's `ILL_PARTNER_REQ`, with what that one leaves out:
/// the number, the kind, and how to reach the branch.
pub(crate) fn built_in_text(t: &I18n) -> NoticeText {
    let placeholders: Vec<(&str, String)> = NoticeTextKind::PartnerRequest
        .placeholders()
        .iter()
        .map(|name| (*name, format!("{{{name}}}")))
        .collect();
    let values: Vec<(&str, &str)> = placeholders
        .iter()
        .map(|(name, value)| (*name, value.as_str()))
        .collect();
    NoticeText {
        subject: t.get_texts("notice-partner-request-subject", &values),
        body: t.get_texts("notice-partner-request-body", &values),
    }
}

/// What the page says when it is opened: in the language of the library, which its partners
/// read, whatever the language of who asks.
fn proposed(state: &AppState, mail: &PartnerMail) -> NoticeText {
    let t = state.library_texts();
    let asked = About {
        number: mail.request.row.id.0,
        kind: mail.request.row.kind,
        work: &mail.request.details.work,
        needed_by: mail.request.row.needed_by,
    };
    let text = mail.text.clone().unwrap_or_else(|| built_in_text(t));
    asked.written(t, (&mail.request.row.branch, &mail.contact), &text)
}

/// Whether a partner can be asked now; else why not.
pub(super) fn may_ask(mail: &PartnerMail) -> Result<(), RequestRefusal> {
    let row = &mail.request.row;
    match after((row.direction, row.kind), row.state, Step::Ask) {
        Some(_) => Ok(()),
        None => Err(RequestRefusal::NotNow {
            step: Step::Ask,
            state: row.state,
        }),
    }
}

/// The session, the requests and the mail server, or the answer to who cannot come here.
fn ready(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Port, Arc<dyn AskMail>), Box<Response>> {
    let (session, port) = opened(state, headers, &HANDLES)?;
    match state.ask_mail.clone() {
        Some(mail) => Ok((session, port, mail)),
        None => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
    }
}

/// What the message is written from, or the answer when the request is not there.
pub(super) async fn read(
    port: &Port,
    session: &ActiveSession,
    request: RequestId,
) -> Result<PartnerMail, Box<Response>> {
    let actor = session.identity.id;
    match with(port, move |port| port.partner_mail(actor, request)).await {
        Ok(Some(mail)) => Ok(mail),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(failed(&error))),
    }
}

/// `GET …/{request}/pedir-por-email`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port, _) = match ready(&state, &headers) {
        Ok(ready) => ready,
        Err(response) => return *response,
    };
    let mail = match read(&port, &session, RequestId(number)).await {
        Ok(mail) => mail,
        Err(response) => return *response,
    };
    if may_ask(&mail).is_err() {
        // Its page says where the request is, and the steps that fit.
        return Redirect::to(&address(mail.request.row.id)).into_response();
    }
    let typed = Typed {
        text: proposed(&state, &mail),
        partners: Vec::new(),
        row_version: mail.request.row_version,
    };
    page(&state, &session, &mail, (typed, Vec::new()))
}

/// What a person sent.
struct Typed {
    text: NoticeText,
    partners: Vec<PartnerId>,
    row_version: i64,
}

impl Typed {
    /// The fields of the form; a box for each partner has the same name.
    fn of(pairs: Vec<(String, String)>) -> (Self, String) {
        let mut typed = Self {
            text: NoticeText {
                subject: String::new(),
                body: String::new(),
            },
            partners: Vec::new(),
            row_version: 0,
        };
        let mut csrf = String::new();
        for (name, value) in pairs {
            match name.as_str() {
                "csrf" => csrf = value,
                "versao" => typed.row_version = value.parse().unwrap_or(0),
                // One that is no number is a partner that is not there.
                "parceira" => typed.partners.push(PartnerId(value.parse().unwrap_or(0))),
                "assunto" => typed.text.subject = value,
                "texto" => typed.text.body = value,
                _ => {}
            }
        }
        (typed, csrf)
    }
}

/// `POST …/{request}/pedir-por-email`: sends to each partner chosen, and keeps those whose
/// message went (items 68 and 69).
pub(super) async fn send(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port, server) = match ready(&state, &headers) {
        Ok(ready) => ready,
        Err(response) => return *response,
    };
    let (typed, csrf) = Typed::of(pairs);
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let request = RequestId(number);
    let mail = match read(&port, &session, request).await {
        Ok(mail) => mail,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let why =
        |refusal: &RequestRefusal| refused(words::refusal(t, mail.request.row.direction, refusal));
    if let Err(refusal) = may_ask(&mail) {
        let said = vec![why(&refusal)];
        return go(&state, (&headers, &session), &address(request), said);
    }
    let messages = match messages(&mail, &typed) {
        Ok(messages) => messages,
        Err(refusal) => {
            let said = vec![why(&refusal)];
            return page(&state, &session, &mail, (typed, said));
        }
    };
    let (actor, on) = (session.identity.id, today(&state));
    let sent = tokio::task::spawn_blocking(move || {
        ask_by_mail((&*port, &*server), (actor, request, on), &messages)
    })
    .await;
    let Ok(done) = sent else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let said = told(t, &done);
    if done.asked.is_empty() && done.not_kept.is_empty() {
        return page(&state, &session, &mail, (typed, said));
    }
    go(&state, (&headers, &session), &address(request), said)
}

/// A message to each partner chosen, or why none goes.
fn messages(
    mail: &PartnerMail,
    typed: &Typed,
) -> Result<Vec<(PartnerId, AskMessage)>, RequestRefusal> {
    if typed.row_version != mail.request.row_version {
        return Err(RequestRefusal::Stale);
    }
    let chosen = mail.chosen(&typed.partners)?;
    let text = checked_message(&typed.text).map_err(RequestRefusal::MailText)?;
    let messages = chosen.into_iter().map(|one| {
        let to = Recipient {
            name: one.name.clone(),
            email: one.email.clone(),
        };
        let message = AskMessage {
            to,
            reply_to: mail.reply_to.clone(),
            text: text.clone(),
        };
        (one.id, message)
    });
    Ok(messages.collect())
}

/// What became of the messages.
fn told(t: &I18n, done: &AskedByMail) -> Vec<Notice> {
    let said = |key: &str, names: &[String]| {
        (!names.is_empty()).then(|| t.get_with(key, "partners", &names.join(", ")))
    };
    [
        said("ill-mail-asked", &done.asked).map(ok),
        said("ill-mail-not-sent", &done.not_sent).map(refused),
        said("ill-mail-not-kept", &done.not_kept).map(refused),
        said("ill-mail-not-tried", &done.not_tried).map(refused),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    mail: &PartnerMail,
    (typed, notices): (Typed, Vec<Notice>),
) -> Response {
    let t = &state.inner.i18n;
    let request = &mail.request;
    let (mut partners, mut left_out) = (Vec::new(), Vec::new());
    for one in &mail.suppliers {
        let key = match one.not_mailed {
            None => {
                partners.push(IllMailed {
                    id: one.id.0,
                    name: one.name.clone(),
                    email: one.email.clone(),
                    ticked: typed.partners.contains(&one.id),
                });
                continue;
            }
            Some(NotMailed::NoAddress) => "ill-mail-no-address",
            Some(NotMailed::StillWaits) => "ill-mail-waits",
        };
        left_out.push(t.get_with(key, "partner", &one.name));
    }
    let refused = !notices.is_empty();
    let page = IllMailPage {
        t,
        csrf: &session.csrf,
        url: format!("{}/pedir-por-email", address(request.row.id)),
        back: address(request.row.id),
        notices,
        title: request.row.title.clone(),
        about: words::about(t, &request.row),
        row_version: request.row_version,
        partners,
        left_out,
        subject: typed.text.subject,
        body: typed.text.body,
        warns: refused,
    };
    answered(&page, refused)
}
