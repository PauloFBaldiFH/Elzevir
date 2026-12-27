// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/emprestimo-entre-bibliotecas/lotes`: requests followed together
//! (docs/specs/circulation/interlibrary-loan.md, section 13).

use std::sync::Arc;

use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::interlibrary::batches::{
    BATCHES_PAGE_SIZE, Batch, BatchCommand, BatchDetails, BatchError, BatchId, BatchRefusal,
    Batches, Filling, MAX_BATCH_NAME_CHARS, MAX_BATCH_NOTE_CHARS, MAX_WORKS,
};
use elzevir_app::interlibrary::partners::PartnerId;
use elzevir_app::interlibrary::requests::{Asker, Next, RequestError, RequestRefusal, WorkAsked};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::interlibrary::{Direction, RequestKind};
use elzevir_web_templates::{
    I18n, IllBatchPage, IllBatchRow, IllBatchesPage, IllFillPage, IllTab, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::requests::{
    HANDLES, Port as Requests, SEES, Sent, answered, branches, choices, failed, go, left, opened,
    with as with_requests,
};
use super::{BATCHES, REQUESTS, words};
use crate::circulation::{ok, refused};
use crate::patron_trail::TrailQuery;
use crate::patrons::today;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

type Port = Arc<dyn Batches>;

/// The page of a batch.
pub(super) fn address(batch: BatchId) -> String {
    format!("{BATCHES}/{}", batch.0)
}

/// The queue with the requests of `batch` alone.
fn queue_of(batch: BatchId, next: Option<Next>) -> String {
    let step = next.map_or("", |next| words::tab(next).0);
    format!("{REQUESTS}?passo={step}&lote={}", batch.0)
}

/// The session, the requests and the batches, for who has one of `needed`; else the answer to
/// who has none.
fn entered(
    state: &AppState,
    headers: &HeaderMap,
    needed: &[Permission],
) -> Result<(ActiveSession, Requests, Port), Box<Response>> {
    let (session, requests) = opened(state, headers, needed)?;
    let Some(port) = state.modules.request_batches().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok((session, requests, port))
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    port: &Port,
    what: impl FnOnce(&dyn Batches) -> Result<T, BatchError> + Send + 'static,
) -> Result<T, BatchError> {
    let port = Arc::clone(port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(BatchError::Unavailable(error.to_string())))
}

/// The answer to what the person did not get wrong.
fn broken(error: &BatchError) -> Response {
    match error {
        BatchError::Denied => crate::refusal::lacks(&HANDLES),
        // Not told from one that is not there (item 107).
        BatchError::Elsewhere => StatusCode::NOT_FOUND.into_response(),
        BatchError::Refused(_) | BatchError::Busy | BatchError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// The batch, or the answer when it is not there, or not for this account.
async fn there(
    port: &Port,
    session: &ActiveSession,
    batch: BatchId,
) -> Result<Batch, Box<Response>> {
    let actor = session.identity.id;
    match with(port, move |port| port.batch(actor, batch)).await {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Err(error) => Err(Box::new(broken(&error))),
    }
}

/// The name of `batch`, for the queue that shows it alone; the answer when it is not there.
pub(super) async fn named(
    state: &AppState,
    session: &ActiveSession,
    batch: BatchId,
) -> Result<String, Box<Response>> {
    let Some(port) = state.modules.request_batches().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    there(&port, session, batch)
        .await
        .map(|batch| batch.details.name)
}

/// What the address of the list asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Asked {
    q: String,
    pagina: Option<usize>,
}

/// `GET …/lotes`.
pub(super) async fn all(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, _, port) = match entered(&state, &headers, &SEES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    let page = asked.pagina.unwrap_or(1).max(1);
    let typed: String = asked.q.trim().chars().take(200).collect();
    let (actor, query) = (session.identity.id, typed.clone());
    let offset = (page - 1).saturating_mul(BATCHES_PAGE_SIZE);
    let read = match with(&port, move |port| port.batches(actor, &query, offset)).await {
        Ok(read) => read,
        Err(error) => return broken(&error),
    };
    let t = &state.inner.i18n;
    let at = |page: usize| format!("{BATCHES}?q={}&pagina={page}", url_encode(&typed));
    let more = page.saturating_mul(BATCHES_PAGE_SIZE) < read.total;
    let total = u64::try_from(read.total).unwrap_or(u64::MAX);
    render(&IllBatchesPage {
        t,
        notice: left(&state, &headers, &session, BATCHES).pop(),
        handles: super::handles_requests(&state, &session),
        total: t.get_numbers("ill-batches-total", &[("count", total)]),
        rows: read
            .rows
            .into_iter()
            .map(|one| IllBatchRow {
                href: address(one.id),
                name: one.name,
                branch: one.branch,
                open: one.open,
                ended: one.ended,
            })
            .collect(),
        previous: (page > 1).then(|| at(page - 1)),
        next: more.then(|| at(page + 1)),
        asked: typed,
    })
}

/// `GET …/lotes/novo`.
pub(super) async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match entered(&state, &headers, &HANDLES) {
        Ok((session, ..)) => page(&state, &session, None, (Vec::new(), None)).await,
        Err(response) => *response,
    }
}

/// `GET …/lotes/{batch}`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, _, port) = match entered(&state, &headers, &SEES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    match there(&port, &session, BatchId(number)).await {
        Ok(batch) => {
            let said = left(&state, &headers, &session, &address(batch.id));
            page(&state, &session, Some(&batch), (said, None)).await
        }
        Err(response) => *response,
    }
}

/// `GET …/lotes/{batch}/historico`.
pub(super) async fn history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<TrailQuery>,
) -> Response {
    let (session, _, port) = match entered(&state, &headers, &SEES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    let actor = session.identity.id;
    // One that was deleted still says what was done to it.
    match with(&port, move |port| port.batch(actor, BatchId(number))).await {
        Ok(_) => crate::entity_trail::of_request_batch(&state, &headers, number, &query).await,
        Err(error) => broken(&error),
    }
}

/// How many of the requests wait for each thing, all of them first; none for what nobody
/// waits for.
fn tabs(t: &I18n, batch: &Batch) -> Vec<IllTab> {
    let tab = |next: Option<Next>, count: u64| IllTab {
        url: queue_of(batch.id, next),
        label: t.get(next.map_or("ill-tab-open", |next| words::tab(next).1)),
        count,
        current: false,
    };
    let each = || Next::ALL.into_iter().zip(batch.counts);
    let open = each()
        .filter(|(next, _)| *next != Next::Finished)
        .map(|(_, count)| count)
        .sum();
    let mut tabs = vec![tab(None, open)];
    tabs.extend(
        each()
            .filter(|(_, count)| *count > 0)
            .map(|(next, count)| tab(Some(next), count)),
    );
    tabs
}

/// The page of a batch, or the form of a new one, with what was typed and not saved.
async fn page(
    state: &AppState,
    session: &ActiveSession,
    batch: Option<&Batch>,
    (notices, typed): (Vec<elzevir_web_templates::Notice>, Option<Written>),
) -> Response {
    let t = &state.inner.i18n;
    let refused = notices.iter().any(|notice| notice.refused);
    let warns = typed.is_some();
    let typed = typed.unwrap_or_else(|| {
        batch.map_or_else(Written::default, |batch| Written {
            nome: batch.details.name.clone(),
            unidade: batch.details.branch.0.to_string(),
            nota: batch.details.note.clone(),
            ..Written::default()
        })
    });
    let chosen = typed.unidade.parse().ok().map(BranchId);
    let page = IllBatchPage {
        t,
        csrf: &session.csrf,
        url: batch.map_or_else(|| format!("{BATCHES}/novo"), |batch| address(batch.id)),
        notices,
        title: batch.map(|batch| batch.details.name.clone()),
        branch: batch.map_or_else(String::new, |batch| batch.branch.clone()),
        kept_note: batch.map_or_else(String::new, |batch| batch.details.note.clone()),
        row_version: batch.map_or(0, |batch| batch.row_version),
        tabs: batch.map_or_else(Vec::new, |batch| tabs(t, batch)),
        handles: super::handles_requests(state, session),
        branches: branches(state, session, chosen, true).await,
        name: typed.nome,
        note: typed.nota,
        most_name: MAX_BATCH_NAME_CHARS,
        most_note: MAX_BATCH_NOTE_CHARS,
        warns,
    };
    answered(&page, refused)
}

/// What a person wrote of a batch.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct Written {
    csrf: String,
    /// `salvar` or `apagar`.
    acao: String,
    versao: i64,
    nome: String,
    unidade: String,
    nota: String,
}

impl Written {
    fn details(&self) -> BatchDetails {
        BatchDetails {
            name: self.nome.clone(),
            // One that is no number is a branch that is not there.
            branch: BranchId(self.unidade.parse().unwrap_or(0)),
            note: self.nota.clone(),
        }
    }
}

/// `POST …/lotes/novo`.
pub(super) async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(sent): Form<Written>,
) -> Response {
    act(&state, &headers, None, sent).await
}

/// `POST …/lotes/{batch}`.
pub(super) async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(sent): Form<Written>,
) -> Response {
    act(&state, &headers, Some(BatchId(number)), sent).await
}

async fn act(
    state: &AppState,
    headers: &HeaderMap,
    batch: Option<BatchId>,
    sent: Written,
) -> Response {
    let (session, _, port) = match entered(state, headers, &HANDLES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let row_version = sent.versao;
    let (command, done) = match (sent.acao.as_str(), batch) {
        ("salvar", None) => (BatchCommand::Add(sent.details()), "ill-batch-added"),
        ("salvar", Some(batch)) => {
            let details = sent.details();
            let change = BatchCommand::Change {
                batch,
                row_version,
                details,
            };
            (change, "ill-batch-saved")
        }
        ("apagar", Some(batch)) => (
            BatchCommand::Delete { batch, row_version },
            "ill-batch-deleted",
        ),
        _ => return (StatusCode::BAD_REQUEST, "unknown action").into_response(),
    };
    let deletes = matches!(command, BatchCommand::Delete { .. });
    let (actor, t) = (session.identity.id, &state.inner.i18n);
    let refusal = match with(&port, move |port| port.change_batch(actor, command)).await {
        Ok(batch) => {
            let to = if deletes {
                BATCHES.to_owned()
            } else {
                address(batch)
            };
            return go(state, (headers, &session), &to, vec![ok(t.get(done))]);
        }
        Err(BatchError::Refused(refusal)) => refusal,
        Err(error) => return broken(&error),
    };
    let why = vec![refused(said(t, Direction::Ours, &refusal))];
    if refusal == BatchRefusal::Unknown {
        return go(state, (headers, &session), BATCHES, why);
    }
    // Read again, with the version of now: somebody may have changed it meanwhile.
    let kept = match batch {
        None => None,
        Some(batch) => match there(&port, &session, batch).await {
            Ok(kept) => Some(kept),
            Err(response) => return *response,
        },
    };
    page(
        state,
        &session,
        kept.as_ref(),
        (why, (!deletes).then_some(sent)),
    )
    .await
}

/// Which form it is: of a patron, or of a partner.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(super) struct From {
    de: String,
}

/// `GET …/lotes/{batch}/pedir`.
pub(super) async fn fill_form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(from): Query<From>,
) -> Response {
    let (session, requests, port) = match entered(&state, &headers, &HANDLES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    match there(&port, &session, BatchId(number)).await {
        Ok(batch) => {
            let sent = Sent::of_batch(from.de);
            filling(&state, (&session, &requests), &batch, (sent, None)).await
        }
        Err(response) => *response,
    }
}

/// The form of several requests, with what was typed; `why` it was refused.
async fn filling(
    state: &AppState,
    (session, requests): (&ActiveSession, &Requests),
    batch: &Batch,
    (mut sent, why): (Sent, Option<String>),
) -> Response {
    let t = &state.inner.i18n;
    let partners = if sent.is_theirs() {
        match with_requests(requests, |port| port.partners_for(None)).await {
            Ok(partners) => choices(partners, sent.partner()),
            Err(error) => return failed(&error),
        }
    } else {
        Vec::new()
    };
    let warns = why.is_some();
    let page = IllFillPage {
        t,
        csrf: &session.csrf,
        url: format!("{}/pedir", address(batch.id)),
        back: address(batch.id),
        name: batch.details.name.clone(),
        notice: why.map(refused),
        theirs: sent.is_theirs(),
        confirms: sent.confirms().then(|| t.get("ill-save-anyway")),
        terms: sent.terms(t, "ill-terms-accept"),
        works: sent.take_works(),
        typed: sent.typed(None),
        partners,
        most: MAX_WORKS,
        warns,
    };
    answered(&page, warns)
}

/// Why the lines were not read.
enum Unread {
    /// The line that has more columns than there are.
    TooWide(usize),
}

/// The works pasted, each with the number of its line. The columns are those of a
/// spreadsheet, or have a vertical bar between them (item 105).
fn works(pasted: &str, kind: RequestKind) -> Result<Vec<(usize, WorkAsked)>, Unread> {
    let mut works = Vec::new();
    for (number, line) in (1..).zip(pasted.lines()) {
        if line.trim().is_empty() {
            continue;
        }
        let between = if line.contains('\t') { '\t' } else { '|' };
        let mut columns = line.split(between).map(|column| column.trim().to_owned());
        let mut next = || columns.next().unwrap_or_default();
        let work = match kind {
            RequestKind::Loan => WorkAsked {
                title: next(),
                author: next(),
                publisher: next(),
                year: next(),
                edition: next(),
                number: next(),
                ..WorkAsked::default()
            },
            RequestKind::Copy => WorkAsked {
                title: next(),
                author: next(),
                container: next(),
                year: next(),
                volume: next(),
                issue: next(),
                pages: next(),
                number: next(),
                ..WorkAsked::default()
            },
        };
        if columns.any(|column| !column.is_empty()) {
            return Err(Unread::TooWide(number));
        }
        works.push((number, work));
    }
    Ok(works)
}

/// `POST …/lotes/{batch}/pedir`.
pub(super) async fn fill(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(mut sent): Form<Sent>,
) -> Response {
    let (session, requests, port) = match entered(&state, &headers, &HANDLES) {
        Ok(entered) => entered,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, sent.csrf()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let batch = match there(&port, &session, BatchId(number)).await {
        Ok(batch) => batch,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let written = write((&session, &requests, &port), batch.id, &sent, today(&state));
    let why = match written.await {
        Ok(count) => {
            let count = u64::try_from(count).unwrap_or(u64::MAX);
            let said = t.get_numbers("ill-batch-filled", &[("count", count)]);
            return go(
                &state,
                (&headers, &session),
                &address(batch.id),
                vec![ok(said)],
            );
        }
        Err(Failed::Answer(response)) => return *response,
        Err(Failed::NoDay) => t.get("ill-refused-no-day"),
        Err(Failed::TooWide(line)) => {
            sent.confirms_not();
            t.get_with("ill-batch-refused-columns", "line", &line.to_string())
        }
        Err(Failed::Refused(refusal)) => {
            let direction = sent.direction();
            let why = said(t, direction, &refusal);
            match refusal {
                BatchRefusal::Asked(why) => match *why {
                    // What was confirmed before stays so.
                    RequestRefusal::TermsToAccept(terms) => sent.asks_for(terms),
                    _ => sent.confirms_not(),
                },
                // Sending them again confirms this, and nothing else that comes up later.
                BatchRefusal::Line { why, .. } if matches!(*why, RequestRefusal::OverLimit(_)) => {
                    sent.confirms_now();
                }
                _ => sent.confirms_not(),
            }
            why
        }
    };
    filling(&state, (&session, &requests), &batch, (sent, Some(why))).await
}

/// Why the requests were not made.
enum Failed {
    /// The day is not one of the calendar.
    NoDay,
    /// A line has more columns than there are.
    TooWide(usize),
    /// The library or its rules say no.
    Refused(BatchRefusal),
    /// It is not for the person to put right.
    Answer(Box<Response>),
}

/// Makes the requests, and says how many.
async fn write(
    (session, requests, port): (&ActiveSession, &Requests, &Port),
    batch: BatchId,
    sent: &Sent,
    on: Date,
) -> Result<usize, Failed> {
    let kind = sent.kind();
    let needed_by = sent.needed_by().map_err(|_| Failed::NoDay)?;
    let works = works(sent.works(), kind).map_err(|Unread::TooWide(line)| Failed::TooWide(line))?;
    let lines: Vec<usize> = works.iter().map(|(line, _)| *line).collect();
    let actor = session.identity.id;
    let asker = if sent.is_theirs() {
        Asker::Partner(PartnerId(sent.partner().parse().unwrap_or(0)))
    } else {
        let card = sent.card().to_owned();
        let patron = with_requests(requests, move |port| port.patron_of_card(actor, &card));
        Asker::Patron(
            patron
                .await
                .map_err(|error: RequestError| Failed::Answer(Box::new(failed(&error))))?,
        )
    };
    let filling = Filling {
        asker,
        kind,
        works: works.into_iter().map(|(_, work)| work).collect(),
        needed_by,
        on,
        past_limit: sent.confirms(),
        terms: sent.accepted(),
    };
    let command = BatchCommand::Fill { batch, filling };
    match with(port, move |port| port.change_batch(actor, command)).await {
        Ok(_) => Ok(lines.len()),
        // The person counts the empty lines too.
        Err(BatchError::Refused(BatchRefusal::Line { line, why })) => {
            let at = line.checked_sub(1).and_then(|at| lines.get(at));
            let line = at.copied().unwrap_or(line);
            Err(Failed::Refused(BatchRefusal::Line { line, why }))
        }
        Err(BatchError::Refused(refusal)) => Err(Failed::Refused(refusal)),
        Err(error) => Err(Failed::Answer(Box::new(broken(&error)))),
    }
}

/// Why a batch was not written, or its requests not made.
fn said(t: &I18n, direction: Direction, refusal: &BatchRefusal) -> String {
    let most = |key: &str, most: usize| t.get_with(key, "most", &most.to_string());
    match refusal {
        BatchRefusal::Unknown => t.get("ill-batch-refused-unknown"),
        BatchRefusal::Stale => t.get("ill-batch-refused-stale"),
        BatchRefusal::NoName => t.get("ill-batch-refused-no-name"),
        BatchRefusal::BadName => most("ill-batch-refused-name", MAX_BATCH_NAME_CHARS),
        BatchRefusal::BadNote => most("ill-batch-refused-note", MAX_BATCH_NOTE_CHARS),
        BatchRefusal::Repeated(name) => t.get_with("ill-batch-refused-repeated", "name", name),
        BatchRefusal::UnknownBranch => t.get("ill-refused-branch"),
        BatchRefusal::OtherBranch => t.get("ill-batch-refused-other-branch"),
        BatchRefusal::NoWork => t.get("ill-batch-refused-no-work"),
        BatchRefusal::TooMany(count) => t.get_texts(
            "ill-batch-refused-too-many",
            &[
                ("count", &count.to_string()),
                ("most", &MAX_WORKS.to_string()),
            ],
        ),
        BatchRefusal::Line { line, why } => t.get_texts(
            "ill-batch-refused-line",
            &[
                ("line", &line.to_string()),
                ("why", &words::refusal(t, direction, why)),
            ],
        ),
        BatchRefusal::Asked(why) => words::refusal(t, direction, why),
    }
}

/// What a command did, for the History, which names no patron.
pub(super) fn logged(t: &I18n, command: &BatchCommand) -> String {
    match command {
        BatchCommand::Add(details) => {
            t.get_with("trail-ill-batch-added", "name", details.name.trim())
        }
        BatchCommand::Change { details, .. } => {
            t.get_with("trail-ill-batch-changed", "name", details.name.trim())
        }
        BatchCommand::Delete { .. } => t.get("trail-ill-batch-deleted"),
        BatchCommand::Fill { filling, .. } => {
            let count = u64::try_from(filling.works.len()).unwrap_or(u64::MAX);
            t.get_numbers("trail-ill-batch-filled", &[("count", count)])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_a_work_and_its_columns_what_is_said_of_it() {
        let pasted = "Livro A\tAutora\t\t2001\r\n\nLivro B | Autor | Editora | 1999 | 2 | 123 |\n";
        let read = works(pasted, RequestKind::Loan).ok().unwrap();
        let lines: Vec<usize> = read.iter().map(|(line, _)| *line).collect();
        assert_eq!(lines, [1, 3]);
        let (first, second) = (&read[0].1, &read[1].1);
        assert_eq!((&*first.title, &*first.year), ("Livro A", "2001"));
        assert_eq!((&*second.edition, &*second.number), ("2", "123"));

        let copy = works(
            "Artigo|Autora|Revista|2001|3|4|10-12|0000",
            RequestKind::Copy,
        );
        let copy = &copy.ok().unwrap()[0].1;
        assert_eq!((&*copy.container, &*copy.pages), ("Revista", "10-12"));
        assert!(matches!(
            works("a\nb|b|b|b|b|b|b", RequestKind::Loan),
            Err(Unread::TooWide(2))
        ));
    }
}
