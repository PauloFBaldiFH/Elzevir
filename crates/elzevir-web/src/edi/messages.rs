// SPDX-License-Identifier: GPL-3.0-or-later
//! The messages of vendors: receiving a file, the list, and each message
//! (docs/specs/acquisitions/edifact.md, items 29 to 36).

use axum::Form;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::edi::{
    EdiCommand, EdiConnectionId, EdiError, EdiKind, EdiMessage, EdiMessageId, EdiOutput,
    EdiRefusal, LineSeen, MAX_FILE, MESSAGE_PAGE_SIZE, MessageSeen, ReceivedFile, Standing,
    is_marc, marc_extension,
};
use elzevir_app::staff::Permission;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_web_templates::{
    BarBranch, EdiLineRow, EdiMessagePage, EdiMessageRow, EdiMessagesPage, EdiTab, I18n, Notice,
};
use serde::Deserialize;

use super::apply::{self, LineSaid, Plan, Typed};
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
    let read = with(port, move |port| {
        Ok((port.messages(stored, offset)?, port.connections()?))
    });
    let (read, connections) = match read.await {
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
        senders: (connections.into_iter())
            .filter(|one| one.details.on && one.details.kinds.contains(&EdiKind::Quote))
            .map(|one| BarBranch {
                id: one.id.0,
                selected: false,
                name: one.details.description,
            })
            .collect(),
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
        name: words::document(t, message),
        marks,
        vendor: message.vendor_name.clone(),
        lines: message.lines,
        received: shown(t, message.received_on),
    }
}

/// What the form that sends a file brings.
struct Upload {
    csrf: String,
    name: String,
    /// The file; `None` when it is too large.
    file: Option<Vec<u8>>,
    /// The connection said, which only a MARC file needs.
    of: Option<EdiConnectionId>,
}

/// A file that was sent, or the answer to a form that cannot be read.
async fn sent(form: &mut Multipart) -> Result<Upload, StatusCode> {
    let (mut csrf, mut name, mut file) = (None, String::new(), None);
    let mut of = None;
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
            Some("conexao") => {
                let text = bytes(field, MAX_TOKEN_FIELD).await;
                let text = text.and_then(|text| String::from_utf8(text).ok());
                of = text.and_then(|text| text.parse().ok().map(EdiConnectionId));
            }
            _ => {}
        }
    }
    match (csrf, file) {
        (Some(csrf), Some(file)) => Ok(Upload {
            csrf,
            name,
            file,
            of,
        }),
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
    let Upload {
        csrf,
        name,
        file,
        of,
    } = match sent(&mut form).await {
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
        let file = if is_marc(&file) {
            ReceivedFile::of_marc(&name, file, of.ok_or(EdiRefusal::MarcOfWhom)?)?
        } else {
            ReceivedFile::read(&name, file)?
        };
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

/// A message, and what applying it does.
struct Found {
    message: EdiMessage,
    seen: MessageSeen,
    plan: Plan,
}

/// The message `number`, with what the operator `typed` to apply it.
async fn found(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    number: i64,
    typed: &Typed,
) -> Result<Found, Response> {
    let terms = apply::terms(state).await.map_err(|response| *response)?;
    let (id, session, typed) = (EdiMessageId(number), session.clone(), typed.clone());
    let found = with(port, move |port| {
        let Some((message, seen)) = port.message(id)? else {
            return Ok(None);
        };
        let plan = apply::plan(port, &message, &session, (&typed, &terms))?;
        Ok(Some(Found {
            message,
            seen,
            plan,
        }))
    });
    match found.await {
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
    let typed = Typed::default();
    match found(&state, (&session, &port), number, &typed).await {
        Ok(found) => {
            let said = notice(&state, &headers, &session, &address(found.message.id));
            one((&state, &session), &found, (said, None), &typed).await
        }
        Err(response) => response,
    }
}

/// The page of a message, with the reason that was typed and refused, and what was `typed`
/// to apply it.
async fn one(
    (state, session): (&AppState, &ActiveSession),
    found: &Found,
    (notice, reason): (Option<Notice>, Option<String>),
    typed: &Typed,
) -> Response {
    let t = &state.inner.i18n;
    let (message, seen, plan) = (&found.message, &found.seen, &found.plan);
    let today = crate::patrons::today(state);
    let form = match apply::form((state, session), (plan, typed), today).await {
        Ok(form) => form,
        Err(response) => return *response,
    };
    let mut troubles = Vec::new();
    if message.test {
        troubles.push(t.get("edi-is-test-long"));
    }
    if seen.for_another {
        troubles.push(t.get_with("edi-for-another", "code", &seen.recipient));
    }
    troubles.extend(seen.troubles.iter().map(|one| words::trouble(t, one)));
    troubles.extend(apply::troubles(t, plan));
    let warns = reason.is_some();
    let wrong = notice.as_ref().is_some_and(|notice| notice.refused);
    let may = apply::may(session, message.kind);
    let page = EdiMessagePage {
        t,
        csrf: &session.csrf,
        heading: words::document(t, message),
        action: address(message.id),
        notice,
        troubles,
        facts: facts(t, message, (seen, apply::rule(plan))),
        row_version: message.row_version,
        acts: !message.applied,
        hint: apply::hint(t, message, (may, form.is_some())),
        made: apply::made(t, message.made),
        apply: form,
        waits: message.standing == Standing::Waiting,
        reason: reason.unwrap_or_default(),
        warns,
        total: counted(t, "edi-line-count", seen.lines.len()),
        lines: (seen.lines.iter().enumerate())
            .map(|(at, line)| {
                let does = apply::line(t, state, (plan, typed), at);
                line_row(t, (line, does), &seen.currency)
            })
            .collect(),
    };
    answered(&page, wrong)
}

fn facts(
    t: &I18n,
    message: &EdiMessage,
    (seen, rule): (&MessageSeen, Option<&str>),
) -> Vec<(String, String)> {
    let mut facts = vec![
        ("edi-standing", words::standing(t, &message.standing)),
        ("edi-vendor", message.vendor_name.clone()),
        ("edi-kind", words::kind(t, message.kind)),
    ];
    facts.extend(rule.map(|rule| ("edi-rule", rule.to_owned())));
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
            if seen.marc {
                String::new()
            } else {
                format!("{} / {}", seen.interchange, seen.reference)
            },
        ),
    ]);
    (facts.into_iter())
        .filter(|(_, value)| !value.is_empty())
        .map(|(key, value)| (t.get(key), value))
        .collect()
}

fn line_row(t: &I18n, (line, does): (&LineSeen, LineSaid), currency: &str) -> EdiLineRow {
    let amount = |millionths: i64| {
        let amount = Amount::from_millionths(millionths).ok()?;
        let amount = crate::budgets::amount_text(t, amount);
        Some(format!("{currency} {amount}").trim().to_owned())
    };
    let price = (line.price.as_ref())
        .and_then(|(code, millionths)| Some(words::price(t, code, &amount(*millionths)?)));
    let mut said: Vec<String> = words::action(t, &line.action).into_iter().collect();
    said.extend(words::of_line(t, line));
    let day = line.available_on.map(|day| shown(t, day));
    said.extend(day.map(|day| t.get_with("edi-available-on", "day", &day)));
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
        fates: does.fates,
        link: does.link,
        pick: does.pick,
    }
}

/// What the forms of a message send.
#[derive(Debug, Default)]
struct Sent {
    csrf: String,
    row_version: i64,
    act: String,
    reason: String,
    applies: Typed,
}

impl Sent {
    /// The form; `None` when it is none of this page.
    fn read(fields: Vec<(String, String)>) -> Option<Self> {
        let mut sent = Self::default();
        for (name, value) in fields {
            match name.as_str() {
                "csrf" => sent.csrf = value,
                "versao" => sent.row_version = value.parse().ok()?,
                "acao" => sent.act = value,
                "motivo" => sent.reason = value,
                other => sent.applies.read(other, &value)?,
            }
        }
        Some(sent)
    }
}

/// `POST /equipe/aquisicao/edi/mensagens/{message}`: applies it, or says what was done with
/// it.
pub(super) async fn act(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, port) = match opened(&state, &headers, NEEDED) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Some(sent) = Sent::read(fields) else {
        return (StatusCode::BAD_REQUEST, "unknown field").into_response();
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let asker = (&headers, &session, &port);
    match sent.act.as_str() {
        "aplicar" => respond(&state, asker, (number, sent.row_version)).await,
        "cesta" | "receber" => buy(&state, asker, number, sent).await,
        _ => stand(&state, asker, number, sent).await,
    }
}

/// Who asks, and the port.
type Asker<'a> = (&'a HeaderMap, &'a ActiveSession, &'a Port);

/// Says what was done with the message (item 34).
async fn stand(
    state: &AppState,
    (headers, session, port): Asker<'_>,
    number: i64,
    sent: Sent,
) -> Response {
    let (standing, done) = match sent.act.as_str() {
        "feito" => (Standing::Done, "edi-dealt-with"),
        "voltar" => (Standing::Waiting, "edi-taken-back"),
        "separar" => (
            Standing::SetAside(sent.reason.clone()),
            "edi-set-aside-done",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let t = &state.inner.i18n;
    let (actor, message) = (session.identity.id, EdiMessageId(number));
    let command = EdiCommand::Stand {
        message,
        row_version: sent.row_version,
        standing,
    };
    let refusal = match with(port, move |port| port.change_edi(actor, command)).await {
        Ok(_) => {
            let to = address(message);
            return go(state, (headers, session), &to, ok(t.get(done)));
        }
        Err(EdiError::Refused(EdiRefusal::UnknownMessage)) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Err(EdiError::Refused(refusal)) => refused(words::said(t, &refusal)),
        Err(error) => return failed(&error, NEEDED),
    };
    again(
        state,
        (session, port),
        number,
        (refusal, Some(sent.reason)),
        &Typed::default(),
    )
    .await
}

/// The page again, with why nothing was done and what was typed.
async fn again(
    state: &AppState,
    (session, port): (&ActiveSession, &Port),
    number: i64,
    (refusal, reason): (Notice, Option<String>),
    typed: &Typed,
) -> Response {
    match found(state, (session, port), number, typed).await {
        Ok(found) => one((state, session), &found, (Some(refusal), reason), typed).await,
        Err(response) => response,
    }
}

/// Makes the basket of a quote, or receives by an invoice (items 58 and 69).
async fn buy(
    state: &AppState,
    (headers, session, port): Asker<'_>,
    number: i64,
    sent: Sent,
) -> Response {
    let t = &state.inner.i18n;
    let (act, typed) = (sent.act, sent.applies);
    let terms = match apply::terms(state).await {
        Ok(terms) => terms,
        Err(response) => return *response,
    };
    let (message, actor) = (EdiMessageId(number), session.identity.id);
    let command = apply::command(&act, (message, sent.row_version), &typed, terms);
    let needed = if act == "cesta" {
        Permission::Orders
    } else {
        Permission::ReceiveOrders
    };
    let refusal = match command {
        None => t.get("receipt-error-day"),
        Some(command) => match with(port, move |port| port.change_edi(actor, command)).await {
            Ok(output) => {
                let Some(done) = apply::done(t, &output) else {
                    return StatusCode::SERVICE_UNAVAILABLE.into_response();
                };
                return go(state, (headers, session), &address(message), ok(done));
            }
            Err(EdiError::Refused(EdiRefusal::UnknownMessage)) => {
                return StatusCode::NOT_FOUND.into_response();
            }
            Err(EdiError::Refused(refusal)) => words::said(t, &refusal),
            Err(error) => return failed(&error, needed),
        },
    };
    again(
        state,
        (session, port),
        number,
        (refused(refusal), None),
        &typed,
    )
    .await
}

/// Does to the orders what the response says (item 51).
async fn respond(
    state: &AppState,
    (headers, session, port): Asker<'_>,
    (number, row_version): (i64, i64),
) -> Response {
    let (t, typed) = (&state.inner.i18n, Typed::default());
    let before = match found(state, (session, port), number, &typed).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let message = EdiMessageId(number);
    let command = EdiCommand::Respond {
        message,
        row_version,
        said: words::said_of_lines(t, &before.seen),
    };
    let actor = session.identity.id;
    let refusal = match with(port, move |port| port.change_edi(actor, command)).await {
        Ok(EdiOutput::Responded {
            cancelled,
            noted,
            nothing,
            copies_kept,
            ..
        }) => {
            let mut said = vec![t.get("edi-applied")];
            for (key, count) in [
                ("edi-applied-cancelled", cancelled),
                ("edi-applied-noted", noted),
                ("edi-applied-nothing", nothing),
                ("edi-applied-copies-kept", copies_kept),
            ] {
                if count > 0 {
                    said.push(counted(t, key, count));
                }
            }
            return go(
                state,
                (headers, session),
                &address(message),
                ok(said.join(" ")),
            );
        }
        Ok(_) => return StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(EdiError::Refused(refusal)) => refused(words::said(t, &refusal)),
        Err(error) => return failed(&error, NEEDED),
    };
    again(state, (session, port), number, (refusal, None), &typed).await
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
            &marc_extension(&bytes).map_or_else(
                || format!("edifact-{number}.edi"),
                |extension| format!("marc-{number}.{extension}"),
            ),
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
