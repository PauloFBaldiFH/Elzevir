// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages about and to a patron: on the record, where the staff write and end them,
//! and on the patron's own account (docs/specs/circulation/patron-messages.md).

use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::patron_messages::{
    Audience, EARLIER_PAGE, EarlierMessages, MAX_TEXT, MessageCommand, MessageEnd, PatronMessage,
    PatronMessageId,
};
use elzevir_app::patrons::{Patron, PatronCommand, PatronDeskError};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    EndedMessageRow, I18n, MessageDraft, MessageRow, MessagesPanel, OpacMessageRow, PatronSection,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::AppState;
use crate::circulation::{Outcome, answer, desk_at, now, ok, open, refused};
use crate::patron_login::current_patron;
use crate::patrons::{failed, shown};
use crate::security::tokens_match;

/// What the record shows of the messages besides the open ones.
#[derive(Default)]
pub(crate) struct Shown {
    /// The page of ended messages; 0 reads as the first.
    page: usize,
    draft: MessageDraft,
}

impl Shown {
    /// The page the address asks for; anything else is the first.
    pub(crate) fn page(asked: Option<&str>) -> Self {
        Self {
            page: asked.and_then(|page| page.parse().ok()).unwrap_or(1),
            draft: MessageDraft::default(),
        }
    }
}

/// `at` as shown: the day and the time, in the library's time zone.
fn moment(state: &AppState, at: Timestamp) -> String {
    let at = at.to_zoned(state.inner.config.time_zone.clone());
    format!(
        "{} {}",
        shown(&state.inner.i18n, at.date()),
        at.strftime("%H:%M")
    )
}

/// The day, the author and the branch, those that are known.
fn about(state: &AppState, message: &PatronMessage) -> String {
    [
        Some(moment(state, message.written_at)),
        message.author.clone(),
        message.branch.clone(),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

const fn audience_key(audience: Audience) -> &'static str {
    match audience {
        Audience::Desk => "patron-message-for-desk",
        Audience::Patron => "patron-message-for-patron",
    }
}

/// An open message on the record; `signs_in` when the patron can open their account
/// (edge case 5).
fn open_row(state: &AppState, message: &PatronMessage, signs_in: bool) -> MessageRow {
    let (reading, end) = match message.audience {
        Audience::Desk => (None, "patron-message-resolve"),
        Audience::Patron if signs_in => (Some("patron-message-unread"), "patron-message-take-back"),
        Audience::Patron => (
            Some("patron-message-no-password"),
            "patron-message-take-back",
        ),
    };
    MessageRow {
        id: message.id.0,
        audience: audience_key(message.audience),
        text: message.text.clone(),
        about: about(state, message),
        reading,
        end,
    }
}

fn ended_row(state: &AppState, message: &PatronMessage) -> EndedMessageRow {
    let t = &state.inner.i18n;
    let ended = message
        .ended
        .as_ref()
        .map_or_else(String::new, |(at, end)| {
            let date = moment(state, *at);
            match end {
                MessageEnd::Read => t.get_with("patron-message-read-on", "date", &date),
                MessageEnd::Staff(Some(login)) => t.get_texts(
                    "patron-message-ended-by",
                    &[("login", login), ("date", &date)],
                ),
                MessageEnd::Staff(None) => t.get_with("patron-message-ended-on", "date", &date),
            }
        });
    EndedMessageRow {
        audience: audience_key(message.audience),
        text: message.text.clone(),
        about: about(state, message),
        ended,
    }
}

/// The messages of the record of `patron`; `None` without a store for them.
///
/// # Errors
/// The response to give when they cannot be read.
pub(crate) async fn panel(
    state: &AppState,
    patron: &Patron,
    shown: Shown,
) -> Result<Option<MessagesPanel>, Response> {
    let Some(port) = state.messages.clone() else {
        return Ok(None);
    };
    let id = patron.id;
    let asked = shown.page;
    let read = tokio::task::spawn_blocking(move || {
        Ok::<_, PatronDeskError>((port.open_messages(id)?, port.earlier_messages(id, asked)?))
    })
    .await;
    let (open, earlier) = match read {
        Ok(Ok(read)) => read,
        Ok(Err(error)) => return Err(failed(&error)),
        Err(_) => return Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    };
    let t = &state.inner.i18n;
    let signs_in = state.accounts.is_some() && patron.has_password;
    let (page_text, previous, next) = pages(t, id, &earlier);
    Ok(Some(MessagesPanel {
        open: open
            .iter()
            .map(|message| open_row(state, message, signs_in))
            .collect(),
        earlier_title: t.get_numbers(
            "patron-messages-earlier",
            &[("count", number(earlier.total))],
        ),
        earlier: earlier
            .messages
            .iter()
            .map(|message| ended_row(state, message))
            .collect(),
        page_text,
        previous,
        next,
        draft: shown.draft,
        max_text: MAX_TEXT,
    }))
}

fn number(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// "Page 2 of 3" and the addresses around it, when the ended messages take more than one
/// page.
fn pages(
    t: &I18n,
    patron: PatronId,
    earlier: &EarlierMessages,
) -> (Option<String>, Option<String>, Option<String>) {
    let pages = earlier.total.div_ceil(EARLIER_PAGE);
    if pages < 2 {
        return (None, None, None);
    }
    let page = earlier.page;
    let url = |page: usize| {
        format!(
            "/equipe/leitores/{}?secao={}&mensagens={page}#mensagens",
            patron.0,
            PatronSection::History.slug()
        )
    };
    (
        Some(t.get_numbers(
            "patron-messages-page",
            &[("page", number(page)), ("pages", number(pages))],
        )),
        (page > 1).then(|| url(page - 1)),
        (page < pages).then(|| url(page + 1)),
    )
}

/// The posted form: the button writes the message (`write`) or ends one (`end:7`).
#[derive(Deserialize)]
pub(crate) struct MessageForm {
    csrf: String,
    op: String,
    desk: Option<i64>,
    #[serde(default)]
    audience: String,
    #[serde(default)]
    text: String,
}

/// `POST /equipe/leitores/{id}/mensagens`: writes or ends a message, and shows the record
/// again (items 2 and 5).
///
/// Koha: `circ/add_message.pl` and `circ/del_message.pl`.
pub(crate) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<MessageForm>,
) -> Response {
    let (session, patrons, loans) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if state.messages.is_none() {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let patron = PatronId(id);
    let desk = form.desk.map(BranchId);
    let branch = desk_at(&state, &session, desk).await;
    let at = now(&state).timestamp();
    let ended = form.op.strip_prefix("end:").map(str::parse::<i64>);
    let (command, done) = match (ended, form.op.as_str()) {
        (Some(Ok(message)), _) => (
            MessageCommand::Close {
                patron,
                message: PatronMessageId(message),
                at,
            },
            "patron-message-ended",
        ),
        (None, "write") => {
            let Some(audience) = Audience::from_name(&form.audience) else {
                return (StatusCode::BAD_REQUEST, "unknown audience").into_response();
            };
            (
                MessageCommand::Write {
                    patron,
                    audience,
                    text: form.text.clone(),
                    branch,
                    at,
                },
                "patron-message-kept",
            )
        }
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let t = &state.inner.i18n;
    let mut outcome = Outcome {
        desk,
        ..Outcome::default()
    };
    let actor = session.identity.id;
    let writer = std::sync::Arc::clone(&patrons);
    let written =
        tokio::task::spawn_blocking(move || writer.apply(actor, PatronCommand::Message(command)))
            .await;
    match written {
        Ok(Ok(_)) => outcome.notices.push(ok(t.get(done))),
        Ok(Err(PatronDeskError::Refused(refusal))) => {
            outcome.notices.push(refused(t.get(refusal.message_key())));
            keep_draft(&mut outcome, &form);
        }
        Ok(Err(PatronDeskError::Busy)) => {
            outcome.notices.push(refused(t.get("circulation-busy")));
            keep_draft(&mut outcome, &form);
        }
        Ok(Err(error)) => return failed(&error),
        Err(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
    answer(
        &state,
        &session,
        &headers,
        (patrons, loans),
        patron,
        outcome,
    )
    .await
}

/// A message that was not kept stays in its form (edge case 1).
fn keep_draft(outcome: &mut Outcome, form: &MessageForm) {
    if form.op == "write" {
        outcome.messages.draft = MessageDraft {
            open: true,
            for_patron: form.audience == Audience::Patron.as_str(),
            text: form.text.clone(),
        };
    }
}

/// The patron's own messages, without their authors (item 4).
pub(crate) fn own_rows(state: &AppState, messages: &[PatronMessage]) -> Vec<OpacMessageRow> {
    messages
        .iter()
        .filter(|message| message.audience == Audience::Patron)
        .map(|message| {
            let day = shown(
                &state.inner.i18n,
                message
                    .written_at
                    .to_zoned(state.inner.config.time_zone.clone())
                    .date(),
            );
            OpacMessageRow {
                id: message.id.0,
                text: message.text.clone(),
                about: match &message.branch {
                    Some(branch) => format!("{day} · {branch}"),
                    None => day,
                },
            }
        })
        .collect()
}

/// The posted "I have read it".
#[derive(Deserialize)]
pub(crate) struct ReadForm {
    csrf: String,
    message: i64,
}

/// `POST /conta/mensagens`: the patron read a message, which ends it (item 4).
///
/// Koha: `opac/opac-dismiss-message.pl`.
pub(crate) async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReadForm>,
) -> Response {
    let Some(port) = state.messages.clone() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Some(session) = current_patron(&state, &headers) else {
        return Redirect::to("/conta/entrar").into_response();
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return (StatusCode::FORBIDDEN, "invalid form token").into_response();
    }
    let patron = session.identity.id;
    let message = PatronMessageId(form.message);
    let at = now(&state).timestamp();
    match tokio::task::spawn_blocking(move || port.read_message(patron, message, at)).await {
        Ok(Ok(Ok(()))) => Redirect::to("/conta?aviso=mensagem_lida").into_response(),
        // Ended meanwhile by the staff, or another patron's: the same answer, which tells
        // nothing of a message that is not theirs (edge case 3).
        Ok(Ok(Err(_))) => Redirect::to("/conta?aviso=mensagem_encerrada").into_response(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
