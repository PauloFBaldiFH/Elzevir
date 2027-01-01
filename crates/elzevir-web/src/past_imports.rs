// SPDX-License-Identifier: GPL-3.0-or-later
//! The imports already made: the list of them, what one did, and undoing it
//! (docs/specs/catalog/undoing-an-import.md, items 28 to 35).

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::catalog::{CatalogReadError, CatalogRefusal};
use elzevir_app::editing::EditFailed;
use elzevir_app::import::past::{
    IMPORT_PAGE, ImportLine, ImportView, LEFT_PAGE, LeftRecords, PastImportReader, SameFile,
    WouldUndo,
};
use elzevir_app::import::register::ImportSource;
use elzevir_app::import::undoing::undo_import;
use elzevir_app::staff::Permission;
use elzevir_domain::bin_period::BinPeriod;
use elzevir_domain::catalog::BatchId;
use elzevir_web_templates::{
    I18n, PastImport, PastImportGoOn, PastImportLeft, PastImportListed, PastImportProgress,
    PastImportUndo, PastImports, RecordBatchLeft,
};
use jiff::Timestamp;
use serde::Deserialize;

use crate::editing::family_page;
use crate::record_batches::unavailable;
use crate::record_batches_done::{counted, who};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of the imports; the page of one is under it.
pub(crate) const PATH: &str = "/equipe/acervo/importacoes";

/// How long the button waits for the undoing before it shows how far it is (item 33).
const WAIT: Duration = Duration::from_secs(5);

/// What the server has for these pages.
#[derive(Clone, Default)]
pub(crate) struct PastImportPorts {
    /// Reads the imports already made; without it nobody is offered the list.
    pub(crate) reader: Option<Arc<dyn PastImportReader>>,
    /// The ones being undone.
    pub(crate) undoing: Undoing,
}

/// The imports being undone by this server, so that a page tells one that goes on from one
/// that stopped.
#[derive(Debug, Clone, Default)]
pub(crate) struct Undoing(Arc<Mutex<BTreeSet<BatchId>>>);

/// An undoing that goes on, until dropped.
struct GoingOn {
    all: Undoing,
    batch: BatchId,
}

impl Undoing {
    fn has(&self, batch: BatchId) -> bool {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .contains(&batch)
    }

    /// Marks `batch` as going on; `None` when it already is.
    fn start(&self, batch: BatchId) -> Option<GoingOn> {
        let new = self
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(batch);
        new.then(|| GoingOn {
            all: self.clone(),
            batch,
        })
    }
}

impl Drop for GoingOn {
    fn drop(&mut self) {
        self.all
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.batch);
    }
}

/// The addresses of the imports already made.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/importacoes", get(list))
        .route("/equipe/acervo/importacoes/{number}", get(show))
        .route(
            "/equipe/acervo/importacoes/{number}/desfazer",
            get(ask).post(undo),
        )
}

/// Whether `session` sees the imports (item 35).
pub(crate) fn sees(state: &AppState, session: &ActiveSession) -> bool {
    state.batches.imports.reader.is_some() && session.identity.can(Permission::Cataloguing)
}

/// Whether `session` may undo one: that deletes the records it created (item 26).
pub(crate) fn undoes(state: &AppState, session: &ActiveSession) -> bool {
    state.batches.imports.reader.is_some() && session.identity.can(Permission::DeleteRecords)
}

/// The session and the reader, for who `may`; else the answer to who may not.
fn opened(
    state: &AppState,
    headers: &HeaderMap,
    may: fn(&AppState, &ActiveSession) -> bool,
    needs: Permission,
) -> Result<(ActiveSession, Arc<dyn PastImportReader>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let reader = state.batches.imports.reader.clone();
    let reader = reader.ok_or_else(|| Box::new(unavailable()))?;
    if may(state, &session) {
        Ok((session, reader))
    } else {
        Err(Box::new(crate::refusal::lacks(&[needs])))
    }
}

/// Reads what a page shows away from the async threads.
async fn read<T: Send + 'static>(
    reader: Arc<dyn PastImportReader>,
    what: impl FnOnce(&dyn PastImportReader) -> Result<T, CatalogReadError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(move || what(&*reader)).await {
        Ok(Ok(found)) => Ok(found),
        _ => Err(unavailable()),
    }
}

/// "The file acervo.mrc, from koha.example".
fn from(t: &I18n, source: &ImportSource) -> String {
    let way = format!("past-import-way-{}", source.way.code());
    let what = source
        .name
        .as_deref()
        .map_or_else(|| t.get(&way), |name| format!("{}: {name}", t.get(&way)));
    match &source.origin {
        Some(origin) => t.get_texts(
            "past-import-origin",
            &[("what", &what), ("origin", origin.as_str())],
        ),
        None => what,
    }
}

/// That a file came in before, the words of the link and the page of its import
/// (docs/specs/catalog/import.md, item 16).
pub(crate) fn same_file(state: &AppState, t: &I18n, import: &SameFile) -> (String, String, String) {
    let zone = state.inner.config.time_zone.clone();
    let when = crate::return_when::moment(t, import.started.to_zoned(zone).datetime());
    let number = import.batch.0.to_string();
    let wrote = counted(t, "import-same-file-wrote", import.changed);
    (
        t.get_texts(
            "import-same-file",
            &[("when", &when), ("number", &number), ("wrote", &wrote)],
        ),
        t.get_with("import-same-file-open", "number", &number),
        format!("{PATH}/{number}"),
    )
}

/// Who imported and when; an import by the server's own command has no account.
fn made(state: &AppState, line: &ImportLine) -> String {
    if line.author.is_empty() {
        moment(state, "past-import-by-command", line.started)
    } else {
        who(state, "record-batch-who", &line.author, line.started)
    }
}

fn moment(state: &AppState, key: &str, at: Timestamp) -> String {
    let t = &state.inner.i18n;
    let zone = state.inner.config.time_zone.clone();
    let when = crate::return_when::moment(t, at.to_zoned(zone).datetime());
    t.get_with(key, "when", &when)
}

/// The page asked for, from 1.
#[derive(Debug, Deserialize)]
struct PageQuery {
    pagina: Option<usize>,
}

impl PageQuery {
    fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }
}

/// The addresses of the pages beside `page` of `url`, which has `total` rows in all.
fn beside(url: &str, page: usize, total: usize, size: usize) -> (Option<String>, Option<String>) {
    let to = |page: usize| format!("{url}?pagina={page}");
    (
        (page > 1).then(|| to(page - 1)),
        (page < total.div_ceil(size)).then(|| to(page + 1)),
    )
}

/// `GET /equipe/acervo/importacoes` (items 28 and 29).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let (_, reader) = match opened(&state, &headers, sees, Permission::Cataloguing) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.page();
    let (lines, total) = match read(reader, move |reader| reader.past_imports(page)).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = beside(PATH, page, total, IMPORT_PAGE);
    render(&PastImports {
        t,
        summary: counted(t, "past-imports-found", total),
        rows: lines.iter().map(|line| listed(&state, line)).collect(),
        previous_url,
        next_url,
    })
}

fn listed(state: &AppState, line: &ImportLine) -> PastImportListed {
    let t = &state.inner.i18n;
    let key = match (
        &line.undone,
        state.batches.imports.undoing.has(line.batch),
        &line.finished,
    ) {
        (Some(_), _, _) => "past-import-state-undone",
        (None, true, _) => "past-import-state-undoing",
        (None, false, Some(_)) => "past-import-state-done",
        (None, false, None) => "past-import-state-open",
    };
    PastImportListed {
        href: format!("{PATH}/{}", line.batch.0),
        number: line.batch.0,
        from: from(t, &line.source),
        who: made(state, line),
        state: counted(t, key, line.changed),
    }
}

/// The records left: how many for each reason, and the ones of the page.
fn left(t: &I18n, left: &LeftRecords, paged: bool) -> PastImportLeft {
    let total = left.total();
    let reason = |name: &str| {
        t.get(&format!(
            "past-import-why-{}",
            name.replace(['_', ':'], "-")
        ))
    };
    PastImportLeft {
        counts: left
            .counts
            .iter()
            .map(|(why, count)| format!("{}: {count}", reason(&why.name())))
            .collect(),
        shown: (!paged && left.shown.len() < total).then(|| {
            t.get_numbers(
                "past-import-shown",
                &[("shown", left.shown.len() as u64), ("count", total as u64)],
            )
        }),
        records: left
            .shown
            .iter()
            .map(|left| RecordBatchLeft {
                href: left.family.map(family_page),
                title: left.title.clone().unwrap_or_else(|| {
                    t.get_with(
                        "record-batch-number",
                        "number",
                        &left.instance.0.to_string(),
                    )
                }),
                why: reason(&left.obstacle.name()),
            })
            .collect(),
    }
}

/// Since when an import can no longer be undone, or for how long the bin keeps what goes.
async fn kept_for(state: &AppState, line: &ImportLine) -> Option<String> {
    if line.undone.is_some() {
        return None;
    }
    if let Some(at) = line.emptied {
        return Some(moment(state, "record-batch-emptied", at));
    }
    let t = &state.inner.i18n;
    let period = crate::bin_period::in_force(state)
        .await?
        .bin_period_in_force();
    (period != BinPeriod::ForEver).then(|| {
        let value = crate::bin_period::period_text(t, period);
        t.get_with("record-batch-kept", "value", &value)
    })
}

/// `GET /equipe/acervo/importacoes/{number}`: what an import did, and its undoing (items 30
/// and 33).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let (session, reader) = match opened(&state, &headers, sees, Permission::Cataloguing) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let batch = BatchId(number);
    // Asked before reading: one that ends in between shows as going on once more.
    let going_on = state.batches.imports.undoing.has(batch);
    let page = query.page();
    let view = match read(reader, move |reader| reader.past_import(batch, page)).await {
        Ok(Some(view)) => view,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let url = format!("{PATH}/{number}");
    let total = view.left.total();
    let (previous_url, next_url) = beside(&url, page, total, LEFT_PAGE);
    let looked_at = view.back + total;
    let some = |key: &str, number: usize| (number > 0).then(|| counted(t, key, number));
    render(&PastImport {
        t,
        title: t.get_with("past-import-title", "number", &number.to_string()),
        from: from(t, &view.line.source),
        who: made(&state, &view.line),
        did: [
            some("past-import-created", view.created),
            some("past-import-written-over", view.written_over),
            some("past-import-read", view.line.read),
        ]
        .into_iter()
        .flatten()
        .collect(),
        stopped: stopped(t, &view, going_on),
        go_on: go_on(&state, &session, &view).await,
        progress: going_on.then_some(PastImportProgress {
            done: looked_at,
            of: looked_at + view.waiting,
        }),
        undone: view
            .line
            .undone
            .as_ref()
            .map(|(at, login)| who(&state, "past-import-undone-who", login, *at)),
        back: (view.line.undone.is_some() || view.midway())
            .then(|| counted(t, "past-import-back", view.back)),
        undo_url: (view.undoable() && !going_on && undoes(&state, &session))
            .then(|| format!("{url}/desfazer")),
        kept: kept_for(&state, &view.line).await,
        left: left(t, &view.left, true),
        previous_url,
        next_url,
        url,
    })
}

/// How far an import of everything that did not end went, and who goes on with it and where
/// (item 30a). One whose undoing began has nothing to go on with.
async fn go_on(
    state: &AppState,
    session: &ActiveSession,
    view: &ImportView,
) -> Option<PastImportGoOn> {
    if !view.undoable() || view.midway() {
        return None;
    }
    let unfinished = view.line.unfinished.as_ref()?;
    let t = &state.inner.i18n;
    let own = session.identity.id.0 == unfinished.actor;
    let url = if own {
        crate::importing::go_on_url(state, session, &unfinished.staged).await
    } else {
        None
    };
    let why_not = match (own, &url) {
        (_, Some(_)) => None,
        (true, None) => Some(t.get("past-import-go-on-gone")),
        (false, None) => Some(t.get("past-import-go-on-other")),
    };
    Some(PastImportGoOn {
        written: crate::importing::written_of(t, unfinished.done, unfinished.of),
        url,
        why_not,
    })
}

/// That the import did not end, or that its undoing did not.
fn stopped(t: &I18n, view: &ImportView, going_on: bool) -> Vec<String> {
    let mut lines = Vec::new();
    if view.line.finished.is_none() && view.undoable() {
        lines.push(t.get("past-import-open"));
    }
    if view.midway() && !going_on {
        lines.push(counted(t, "past-import-midway", view.waiting));
    }
    lines
}

/// `GET /equipe/acervo/importacoes/{number}/desfazer`: what undoing would do, with nothing
/// written (item 31).
async fn ask(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, reader) = match opened(&state, &headers, undoes, Permission::DeleteRecords) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    asking(&state, &session, reader, BatchId(number), None).await
}

async fn asking(
    state: &AppState,
    session: &ActiveSession,
    reader: Arc<dyn PastImportReader>,
    batch: BatchId,
    problem: Option<String>,
) -> Response {
    let url = format!("{PATH}/{}", batch.0);
    if state.batches.imports.undoing.has(batch) {
        return Redirect::to(&url).into_response();
    }
    let found = read(reader, move |reader| {
        let Some(view) = reader.past_import(batch, 1)? else {
            return Ok(None);
        };
        let would = if view.undoable() {
            Some(reader.would_undo_import(batch)?)
        } else {
            None
        };
        Ok(Some((view.line, would)))
    });
    let (line, would): (ImportLine, Option<WouldUndo>) = match found.await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let Some(would) = would else {
        // Its page says who undid it, or since when nothing is kept of it.
        return Redirect::to(&url).into_response();
    };
    let t = &state.inner.i18n;
    let stopped = problem.is_some();
    let some = |key: &str, number: usize| (number > 0).then(|| counted(t, key, number));
    let mut page = render(&PastImportUndo {
        t,
        csrf: &session.csrf,
        title: t.get_with("past-import-undo-title", "number", &batch.0.to_string()),
        from: from(t, &line.source),
        who: made(state, &line),
        problem,
        does: [
            some("past-import-goes", would.gone),
            some("past-import-restores", would.restored),
        ]
        .into_iter()
        .flatten()
        .collect(),
        button: some("past-import-undo-do", would.gone + would.restored),
        endpoint: format!("{url}/desfazer"),
        import_url: url,
        left: left(t, &would.left, false),
    });
    if stopped && page.status() == StatusCode::OK {
        *page.status_mut() = StatusCode::SERVICE_UNAVAILABLE;
    }
    page
}

/// The button of the page.
#[derive(Debug, Deserialize)]
struct UndoForm {
    #[serde(default)]
    csrf: String,
}

/// `POST /equipe/acervo/importacoes/{number}/desfazer`. The undoing goes on whether or not
/// the browser waits for it (item 33).
async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
    Form(form): Form<UndoForm>,
) -> Response {
    let (session, reader) = match opened(&state, &headers, undoes, Permission::DeleteRecords) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let batch = BatchId(number);
    let to_import = || Redirect::to(&format!("{PATH}/{number}")).into_response();
    // A second click, or another person: the page shows the one that goes on.
    let Some(going_on) = state.batches.imports.undoing.start(batch) else {
        return to_import();
    };
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    let work = tokio::task::spawn_blocking(move || {
        let done = undo_import(&*editor, actor, batch, Timestamp::now());
        drop(going_on);
        done
    });
    match tokio::time::timeout(WAIT, work).await {
        // Done, still going on, or undone by someone meanwhile: its page says which.
        Err(_) | Ok(Ok(Ok(_) | Err(EditFailed::Refused(CatalogRefusal::ImportUndo(_))))) => {
            to_import()
        }
        Ok(_) => {
            let problem = state.inner.i18n.get("past-import-undo-stopped");
            asking(&state, &session, reader, batch, Some(problem)).await
        }
    }
}
