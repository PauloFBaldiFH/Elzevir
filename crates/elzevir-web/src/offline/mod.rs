// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/offline`: what the desks did while the server or the network was out
//! (docs/specs/circulation/offline.md, items 27 to 33).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::Router;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::offline::{
    LineState, LinesAsked, OfflineDesk, OfflineError, OfflineFileView, OfflineLineView,
};
use elzevir_app::offline_file::MAX_OFFLINE_BYTES;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{
    I18n, LoanLine, Notice, OfflineFileRow, OfflinePage, OfflineTurn, OfflineWaitingRow,
};
use jiff::Zoned;
use serde::Deserialize;

use crate::active_branch::{branches, institution_branches};
use crate::patron_sight::work_at;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

mod applying;
mod file;
mod line;
mod send;
mod window;
mod words;

/// The first page; the others are under it.
pub(crate) const PATH: &str = "/equipe/circulacao/offline";
/// Lines of a page of a list.
const LINES: usize = 50;
/// Files of a page of their list.
const FILES: usize = 20;
/// Most pages asked for; a list is far shorter.
const MAX_PAGE: usize = 100_000;

/// The offline desks of this server.
#[derive(Clone)]
pub(crate) struct Desks {
    port: Arc<dyn OfflineDesk>,
    /// The files read and not confirmed yet.
    previews: send::Previews,
    /// The branches whose lines are being applied.
    applying: applying::Applying,
}

impl Desks {
    pub(crate) fn new(port: Arc<dyn OfflineDesk>) -> Self {
        Self {
            port,
            previews: send::Previews::default(),
            applying: applying::Applying::default(),
        }
    }
}

/// The addresses of the offline desks.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            PATH,
            get(list)
                .post(send::check)
                .layer(DefaultBodyLimit::max(MAX_OFFLINE_BYTES + 64 * 1024)),
        )
        .route(
            "/equipe/circulacao/offline/conferir",
            get(send::preview).post(send::confirm),
        )
        .route(
            "/equipe/circulacao/offline/arquivos/{file}",
            get(file::show).post(file::go_on),
        )
        .route(
            "/equipe/circulacao/offline/linhas/{line}",
            get(line::show).post(line::decide),
        )
        .route("/equipe/circulacao/offline/planilha", get(words::blank))
        .route("/equipe/circulacao/offline/janela", get(window::answer))
}

/// Whether the operator sends offline operations and decides what waits (item 28).
pub(crate) fn sends(state: &AppState, session: &ActiveSession) -> bool {
    state.modules.offline().is_some() && session.identity.can(Permission::OfflineOperations)
}

/// The session and the desks, for who may; else the answer to who may not.
fn opened(state: &AppState, headers: &HeaderMap) -> Result<(ActiveSession, Desks), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(desks) = state.modules.offline().cloned() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if sends(state, &session) {
        Ok((session, desks))
    } else {
        Err(Box::new(crate::refusal::lacks(&[
            Permission::OfflineOperations,
        ])))
    }
}

/// Does `what` with the port away from the async threads.
async fn with<T: Send + 'static>(
    desks: &Desks,
    what: impl FnOnce(&dyn OfflineDesk) -> Result<T, OfflineError> + Send + 'static,
) -> Result<T, OfflineError> {
    let port = Arc::clone(&desks.port);
    tokio::task::spawn_blocking(move || what(&*port))
        .await
        .unwrap_or_else(|error| Err(OfflineError::Unavailable(error.to_string())))
}

/// The answer to what neither the person nor the file got wrong.
fn failed(error: &OfflineError) -> Response {
    match error {
        OfflineError::Denied => crate::refusal::lacks(&[Permission::OfflineOperations]),
        OfflineError::Refused(_) | OfflineError::Busy | OfflineError::Unavailable(_) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

/// How many lines wait at `branch`, for the Circulation hub (item 32).
pub(crate) async fn opening_count(state: &AppState, branch: Option<BranchId>) -> Option<u64> {
    let desks = state.modules.offline()?;
    let read = with(desks, move |port| {
        port.offline_lines(LinesAsked {
            branch,
            file: None,
            states: &[LineState::Waiting],
            offset: 0,
            most: 0,
        })
    });
    u64::try_from(read.await.ok()?.1).ok()
}

/// `loans` of `patron`, each one that a desk made without the server saying so (item 34).
/// Without the module, or when it cannot be read, no loan says anything.
pub(crate) async fn on_record(
    state: &AppState,
    patron: PatronId,
    mut loans: Vec<LoanLine>,
) -> Vec<LoanLine> {
    let Some(desks) = state.modules.offline().filter(|_| !loans.is_empty()) else {
        return loans;
    };
    let Ok(made) = with(desks, move |port| port.made_offline(patron)).await else {
        return loans;
    };
    let t = &state.inner.i18n;
    for loan in &mut loans {
        let sent = made.iter().find(|(item, _)| item.0 == loan.item);
        loan.offline =
            sent.map(|(_, sent)| t.get_with("loan-made-offline", "when", &stored_moment(t, sent)));
    }
    loans
}

/// A moment as the store keeps it, in the words of the page.
fn stored_moment(t: &I18n, stored: &str) -> String {
    stored.parse::<Zoned>().map_or_else(
        |_| stored.to_owned(),
        |at| crate::patrons::moment_text(t, at.datetime()),
    )
}

/// A count as the messages take it.
fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

fn counted(t: &I18n, key: &str, count: u64) -> String {
    t.get_numbers(key, &[("count", count)])
}

/// The barcode of a line, or how much was paid.
fn what(t: &I18n, line: &OfflineLineView) -> String {
    match line.amount {
        Some(amount) => crate::circulation::money(t, amount),
        None => line.barcode.clone(),
    }
}

fn act(t: &I18n, line: &OfflineLineView) -> String {
    t.get(&format!("offline-act-{}", line.act.as_str()))
}

fn waits(t: &I18n, line: &OfflineLineView) -> Vec<String> {
    line.waits
        .iter()
        .map(|wait| t.get(&format!("offline-wait-{}", wait.as_str())))
        .collect()
}

/// "Sent on … by …".
fn sent(t: &I18n, file: &OfflineFileView) -> String {
    let when = stored_moment(t, &file.sent_at);
    match &file.sent_by {
        Some(who) => t.get_texts("offline-sent-who", &[("when", &when), ("who", who)]),
        None => t.get_with("offline-sent-unknown", "when", &when),
    }
}

/// The page `page` of `total` in lists of `each`, never past the last one.
fn within(page: usize, total: usize, each: usize) -> usize {
    page.clamp(1, total.div_ceil(each).max(1))
}

/// The addresses beside `page`.
fn beside(
    page: usize,
    total: usize,
    each: usize,
    address: impl Fn(usize) -> String,
) -> OfflineTurn {
    OfflineTurn {
        previous_url: (page > 1).then(|| address(page - 1)),
        next_url: (page < total.div_ceil(each)).then(|| address(page + 1)),
    }
}

/// What the address of the first page asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Asked {
    /// The branch, or empty for every one.
    biblioteca: String,
    /// The page of what waits.
    pagina: Option<usize>,
    /// The page of the files.
    arquivos: Option<usize>,
}

impl Asked {
    fn address(branch: Option<BranchId>, lines: usize, files: usize) -> String {
        let branch = branch.map_or_else(String::new, |branch| branch.0.to_string());
        format!("{PATH}?biblioteca={branch}&pagina={lines}&arquivos={files}")
    }
}

/// `GET /equipe/circulacao/offline`.
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(asked): Query<Asked>,
) -> Response {
    let (session, desks) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let notice = notice(&state, &headers, &session, PATH);
    first_page(&state, &session, &desks, &asked, notice).await
}

/// What the last operation left for `page`.
fn notice(
    state: &AppState,
    headers: &HeaderMap,
    session: &ActiveSession,
    page: &str,
) -> Option<Notice> {
    match crate::after_post::take(state, headers, session, page) {
        Some(crate::after_post::Kept::Notices(notices)) => notices.into_iter().next(),
        _ => None,
    }
}

/// Leaves `said` for the page at `address` and goes there.
fn go(
    state: &AppState,
    (headers, session): (&HeaderMap, &ActiveSession),
    address: &str,
    said: Vec<Notice>,
) -> Response {
    let kept = crate::after_post::Kept::Notices(said);
    // The session may end meanwhile; what was done stays done, and the page asks to sign in.
    crate::after_post::see_other(state, (headers, session), (address, address), kept)
        .unwrap_or_else(|_| Redirect::to(address).into_response())
}

async fn first_page(
    state: &AppState,
    session: &ActiveSession,
    desks: &Desks,
    asked: &Asked,
    notice: Option<Notice>,
) -> Response {
    let chosen = asked.biblioteca.trim().parse().ok().map(BranchId);
    let at = match work_at(state, session, chosen, Permission::OfflineOperations).await {
        Ok(at) => at,
        Err(response) => return response,
    };
    let branch = at.branch;
    let page = |asked: Option<usize>| asked.unwrap_or(1).clamp(1, MAX_PAGE);
    let (lines_page, files_page) = (page(asked.pagina), page(asked.arquivos));
    let read = with(desks, move |port| {
        let waiting = |offset, most| {
            port.offline_lines(LinesAsked {
                branch,
                file: None,
                states: &[LineState::Waiting],
                offset,
                most,
            })
        };
        // A line decided meanwhile may leave the page asked for past the last one.
        let lines_page = within(lines_page, waiting(0, 0)?.1, LINES);
        let lines = waiting((lines_page - 1) * LINES, LINES)?;
        let files_page = within(files_page, port.offline_files(branch, 0, 0)?.1, FILES);
        let files = port.offline_files(branch, (files_page - 1) * FILES, FILES)?;
        Ok(((lines_page, lines), (files_page, files)))
    });
    let ((lines_page, (lines, waiting)), (files_page, (files, sent_files))) = match read.await {
        Ok(read) => read,
        Err(error) => return failed(&error),
    };
    let t = &state.inner.i18n;
    let within_reach = branches(state, session).await;
    let options = within_reach
        .iter()
        .map(|branch| elzevir_app::catalog::Named {
            id: BranchId(branch.id),
            name: branch.name.clone(),
        })
        .collect();
    let names = institution_branches(state).await;
    let status = if notice.as_ref().is_some_and(|notice| notice.refused) {
        StatusCode::UNPROCESSABLE_ENTITY
    } else {
        StatusCode::OK
    };
    let mut response = render(&OfflinePage {
        t,
        csrf: &session.csrf,
        notice,
        every: at.every(),
        at: at.options(options),
        branches: within_reach,
        status: counted(t, "offline-waiting-total", number(waiting)),
        rows: lines.iter().map(|line| waiting_row(t, line)).collect(),
        turn: beside(lines_page, waiting, LINES, |page| {
            Asked::address(branch, page, files_page)
        }),
        files_status: counted(t, "offline-files-total", number(sent_files)),
        files: files.iter().map(|file| file_row(t, file, &names)).collect(),
        files_turn: beside(files_page, sent_files, FILES, |page| {
            Asked::address(branch, lines_page, page)
        }),
    });
    *response.status_mut() = status;
    response
}

fn waiting_row(t: &I18n, line: &OfflineLineView) -> OfflineWaitingRow {
    OfflineWaitingRow {
        href: line::address(line.id),
        when: crate::patrons::moment_text(t, line.made_at),
        act: act(t, line),
        card: line.card.clone(),
        what: what(t, line),
        waits: waits(t, line),
    }
}

fn file_row(t: &I18n, file: &OfflineFileView, names: &BTreeMap<i64, String>) -> OfflineFileRow {
    let (waiting, received) = (
        file.count(LineState::Waiting),
        file.count(LineState::Received),
    );
    OfflineFileRow {
        href: file::address(file.id),
        number: file.id.0,
        sent: sent(t, file),
        branch: names.get(&file.branch.0).cloned().unwrap_or_default(),
        read: file.read,
        state: if waiting + received > 0 {
            t.get_numbers(
                "offline-file-open",
                &[("waiting", waiting), ("received", received)],
            )
        } else {
            t.get("offline-file-done")
        },
    }
}
