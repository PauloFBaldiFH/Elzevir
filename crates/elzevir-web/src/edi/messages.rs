// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of vendors: receiving a file, the list, and each message
//! (docs/specs/acquisitions/edifact.md, items 29 to 36).

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{
    EdiCommand, EdiError, EdiMessage, EdiMessageId, EdiOutput, EdiRefusal, LineSeen, MAX_FILE,
    MESSAGE_PAGE_SIZE, MessageSeen, ReceivedFile, Standing,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_web_templates::{
    EdiLineRow, EdiMessagePage, EdiMessageRow, EdiMessagesPage, EdiTab, I18n, Notice,
};
use serde::Deserialize;

use super::{MESSAGES, PATH, Port, connects, failed, opened, with, words};
use crate::AppState;
use crate::after_post::Kept;
use crate::cash::{answered, counted, go, notice};
use crate::circulation::{ok, refused};
use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::patron_trail::TrailQuery;
use crate::patrons::shown;
use crate::security::tokens_match;
use crate::session::ActiveSession;

const NEEDED: Permission = Permission::EdiMessages;

/// The ways a message stands: as the address says it, as it is stored, and its name.
const STANDINGS: [(&str, &str, &str); 3] = [
    ("esperando", "waiting", "edi-standing-waiting"),
    ("feitas", "done", "edi-standing-done"),
    ("separadas", "set_aside", "edi-standing-set-aside"),
];

/// What the address of the list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    situacao: String,
    pagina: Option<usize>,
}

/// The address of a message.
fn address(message: EdiMessageId) -> String {
    format!("{MESSAGES}/{}", message.0)
}

/// `GET /equipe/aquisicao/edi`.
pub(super) async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let kept = match crate::after_post::take(&state, &headers, &session, PATH) {
        Some(Kept::Notices(notices)) => notices,
        _ => Vec::new(),
    };
    page(&state, (&session, &port), &asked, kept).await
}

/// The list, with what was said first, and the messages left out after it.
async fn page(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    asked: &Asked,
    said: Vec<Notice>,
) -> Response {
    let t = &state.inner.i18n;
    let [waiting, ..] = STANDINGS;
    let (here, stored, _) = (STANDINGS.into_iter())
        .find(|(address, ..)| *address == asked.situacao)
        .unwrap_or(waiting);
    let at = asked.pagina.unwrap_or(1).max(1);
    let offset = (at - 1).saturating_mul(MESSAGE_PAGE_SIZE);
    let read = match with(port, move |port| port.messages(stored, offset)).await {
        Ok(read) => read,
        Err(error) => return failed(&error, NEEDED),
    };
    let to = |page: usize| format!("{PATH}?situacao={here}&pagina={page}");
    let mut said = said.into_iter();
    let notice = said.next();
    let warns = notice.as_ref().is_some_and(|notice| notice.refused);
    let page = EdiMessagesPage {
        t,
        csrf: &session.csrf,
        notice,
        left: said.map(|notice| notice.text).collect(),
        receives: true,
        connects: connects(state, session),
        tabs: (STANDINGS.into_iter())
            .map(|(address, _, name)| EdiTab {
                href: format!("{PATH}?situacao={address}"),
                name: t.get(name),
                here: address == here,
            })
            .collect(),
        total: counted(t, "edi-message-count", read.total),
        rows: read.rows.iter().map(|message| row(t, message)).collect(),
        previous: (at > 1).then(|| to(at - 1)),
        next: (offset.saturating_add(MESSAGE_PAGE_SIZE) < read.total).then(|| to(at + 1)),
    };
    answered(&page, warns)
}

fn row(t: &I18n, message: &EdiMessage) -> EdiMessageRow {
    let mut marks = Vec::new();
    if message.test {
        marks.push(t.get("edi-is-test"));
    }
    if message.warnings > 0 {
        marks.push(t.get_numbers("edi-warnings", &[("count", message.warnings)]));
    }
    if let Some(reason) = message.standing.reason() {
        marks.push(reason.to_owned());
    }
    EdiMessageRow {
        href: address(message.id),
        name: words::heading(t, message.kind, &message.number),
        marks,
        vendor: message.vendor_name.clone(),
        lines: message.lines,
        received: shown(t, message.received_on),
    }
}

/// A file that was sent, or the answer to a form that cannot be read.
async fn sent(form: &mut Multipart) -> Result<(String, String, Option<Vec<u8>>), StatusCode> {
    let (mut csrf, mut name, mut file) = (None, String::new(), None);
    while let Some(field) = (form.next_field().await).map_err(|_| StatusCode::PAYLOAD_TOO_LARGE)? {
        match field.name() {
            Some("csrf") => {
                let text = bytes(field, MAX_TOKEN_FIELD).await;
                csrf = text.and_then(|text| String::from_utf8(text).ok());
            }
            Some("arquivo") => {
                field.file_name().unwrap_or_default().clone_into(&mut name);
                // One byte past the limit is refused by its own words.
                file = Some(bytes(field, MAX_FILE).await);
            }
            _ => {}
        }
    }
    match (csrf, file) {
        (Some(csrf), Some(file)) => Ok((csrf, name, file)),
        _ => Err(StatusCode::BAD_REQUEST),
    }
}

/// `POST /equipe/aquisicao/edi`: keeps the messages of a file.
pub(super) async fn receive(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (csrf, name, file) = match sent(&mut form).await {
        Ok(sent) => sent,
        Err(status) => return status.into_response(),
    };
    if !tokens_match(&session.csrf, &csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let Some(file) = file else {
        let notice = refused(t.get("edi-refused-file-too-large"));
        return page(&state, (&session, &port), &Asked::default(), vec![notice]).await;
    };
    let actor = session.identity.id;
    let received = with(&port, move |port| {
        let file = ReceivedFile::read(&name, file)?;
        port.change_edi(actor, EdiCommand::Receive(file))
    });
    let (mut notices, left) = match received.await {
        Ok(EdiOutput::Received { kept, left }) => {
            (vec![ok(counted(t, "edi-received", kept.len()))], left)
        }
        Err(EdiError::Refused(refusal)) => {
            let notice = refused(words::said(t, &refusal));
            let left = match refusal {
                EdiRefusal::NothingToKeep(left) => left,
                _ => Vec::new(),
            };
            (vec![notice], left)
        }
        Ok(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(error) => return failed(&error, NEEDED),
    };
    let kept_any = notices.first().is_some_and(|notice| !notice.refused);
    notices.extend(left.iter().map(|one| refused(words::left(t, one))));
    if !kept_any {
        return page(&state, (&session, &port), &Asked::default(), notices).await;
    }
    let kept = Kept::Notices(notices);
    match crate::after_post::see_other(&state, (&headers, &session), (PATH, PATH), kept) {
        Ok(response) => response,
        Err(Kept::Notices(notices)) => {
            page(&state, (&session, &port), &Asked::default(), notices).await
        }
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// The message `number`.
async fn found(port: &Port, number: i64) -> Result<(EdiMessage, MessageSeen), Response> {
    match with(port, move |port| port.message(EdiMessageId(number))).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(StatusCode::NOT_FOUND.into_response()),
        Err(error) => Err(failed(&error, NEEDED)),
    }
}

/// `GET /equipe/aquisicao/edi/mensagens/{message}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    match found(&port, number).await {
        Ok(message) => {
            let said = notice(&state, &headers, &session, &address(message.0.id));
            one(&state, &session, &message, (said, None))
        }
        Err(response) => response,
    }
}

/// The page of a message, with the reason that was typed and refused.
fn one(
    state: &AppState,
    session: &ActiveSession,
    (message, seen): &(EdiMessage, MessageSeen),
    (notice, typed): (Option<Notice>, Option<String>),
) -> Response {
    let t = &state.inner.i18n;
    let mut troubles = Vec::new();
    if message.test {
        troubles.push(t.get("edi-is-test-long"));
    }
    if seen.for_another {
        troubles.push(t.get_with("edi-for-another", "code", &seen.recipient));
    }
    troubles.extend(seen.troubles.iter().map(|one| words::trouble(t, one)));
    let warns = typed.is_some();
    let page = EdiMessagePage {
        t,
        csrf: &session.csrf,
        heading: words::heading(t, message.kind, &message.number),
        action: address(message.id),
        notice,
        troubles,
        facts: facts(t, message, seen),
        row_version: message.row_version,
        acts: true,
        waits: message.standing == Standing::Waiting,
        reason: typed.unwrap_or_default(),
        warns,
        total: counted(t, "edi-line-count", seen.lines.len()),
        lines: (seen.lines.iter())
            .map(|line| line_row(t, line, &seen.currency))
            .collect(),
    };
    answered(&page, warns)
}

fn facts(t: &I18n, message: &EdiMessage, seen: &MessageSeen) -> Vec<(String, String)> {
    let mut facts = vec![
        ("edi-standing", words::standing(t, &message.standing)),
        ("edi-vendor", message.vendor_name.clone()),
        ("edi-kind", words::kind(t, message.kind)),
    ];
    facts.extend(
        words::function(t, message.kind, &seen.function).map(|said| ("edi-function", said)),
    );
    facts.extend(seen.day.map(|day| ("edi-day", shown(t, day))));
    let order = message.order_number.clone();
    facts.extend(order.map(|number| ("edi-order-number", number)));
    facts.extend([
        ("edi-received-on", shown(t, message.received_on)),
        ("edi-file-name", message.file_name.clone()),
        ("edi-sender", seen.sender.clone()),
        ("edi-recipient", seen.recipient.clone()),
        (
            "edi-reference",
            format!("{} / {}", seen.interchange, seen.reference),
        ),
    ]);
    (facts.into_iter())
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| (t.get(key), value))
        .collect()
}

fn line_row(t: &I18n, line: &LineSeen, currency: &str) -> EdiLineRow {
    let amount = |millionths: i64| {
        let amount = Amount::from_millionths(millionths).ok()?;
        let amount = crate::budgets::amount_text(t, amount);
        Some(format!("{currency} {amount}").trim().to_owned())
    };
    let price = (line.price.as_ref())
        .and_then(|(code, millionths)| Some(words::price(t, code, &amount(*millionths)?)));
    let mut said: Vec<String> = words::action(t, &line.action).into_iter().collect();
    said.extend(line.answers.iter().map(|answer| words::answer(t, answer)));
    let day = line.available_on.map(|day| shown(t, day));
    said.extend(day.map(|day| t.get_with("edi-available-on", "day", &day)));
    said.extend(line.notes.iter().cloned());
    EdiLineRow {
        number: line.number.clone(),
        title: if line.title.is_empty() {
            t.get("edi-line-untitled")
        } else {
            line.title.clone()
        },
        author: line.author.clone(),
        products: line.products.clone(),
        order_line: (line.order_line.as_ref())
            .map(|number| t.get_with("edi-order-line", "number", number)),
        copies: (line.quantities.iter())
            .map(|quantity| words::copies(t, quantity))
            .collect(),
        price: price.unwrap_or_default(),
        said,
    }
}

/// What the form of a message sends.
#[derive(Debug, Deserialize)]
pub(super) struct StandForm {
    csrf: String,
    versao: i64,
    acao: String,
    #[serde(default)]
    motivo: String,
}

/// `POST /equipe/aquisicao/edi/mensagens/{message}`: says what was done with it.
pub(super) async fn stand(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(form): Form<StandForm>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let (standing, done) = match form.acao.as_str() {
        "feito" => (Standing::Done, "edi-dealt-with"),
        "voltar" => (Standing::Waiting, "edi-taken-back"),
        "separar" => (
            Standing::SetAside(form.motivo.clone()),
            "edi-set-aside-done",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let typed = standing.reason().map(str::to_owned);
    let t = &state.inner.i18n;
    let (actor, message) = (session.identity.id, EdiMessageId(number));
    let command = EdiCommand::Stand {
        message,
        row_version: form.versao,
        standing,
    };
    let refusal = match with(&port, move |port| port.change_edi(actor, command)).await {
        Ok(_) => {
            let to = address(message);
            return go(&state, (&headers, &session), &to, ok(t.get(done)));
        }
        Err(EdiError::Refused(EdiRefusal::UnknownMessage)) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(EdiError::Refused(refusal)) => refused(words::said(t, &refusal)),
        Err(error) => return failed(&error, NEEDED),
    };
    match found(&port, number).await {
        Ok(message) => {
            let typed = Some(typed.unwrap_or_default());
            one(&state, &session, &message, (Some(refusal), typed))
        }
        Err(response) => response,
    }
}

/// `GET /equipe/aquisicao/edi/mensagens/{message}/arquivo`: the file as it came.
pub(super) async fn file(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let port = match opened(&state, &headers, NEEDED) {
        Ok((_, port)) => port,
        Err(response) => return *response,
    };
    match with(&port, move |port| port.file_of(EdiMessageId(number))).await {
        // The name it came with is on the page; a name of a vendor's choosing is no header.
        Ok(Some((_, bytes))) => crate::report_download::attachment(
            "application/octet-stream",
            &format!("edifact-{number}.edi"),
            bytes,
        ),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => failed(&error, NEEDED),
    }
}

/// `GET /equipe/aquisicao/edi/mensagens/{message}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    if let Err(response) = opened(&state, &headers, NEEDED) {
        return *response;
    }
    crate::entity_trail::of_edi_message(&state, &headers, number, &query).await
}
