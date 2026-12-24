// SPDX-License-Identifier: GPL-3.0-or-later
//! The minimal record of the desk and the cataloger's list where it waits
//! (docs/specs/circulation/desk-record.md).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Form, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use elzevir_app::catalog::{CatalogOutput, CatalogReader, CatalogRefusal};
use elzevir_app::desk_record::{
    DESK_RECORDS_PER_PAGE, DeskDoubt, DeskDoubtKind, DeskRecord, DeskRecordRefusal,
    DeskRecordReview, StoredRecord, WaitingDeskRecord, WaitingDeskRecords,
};
use elzevir_app::editing::{Edit, EditFailed, FieldError};
use elzevir_app::listing::scanned_isbn;
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, InstanceId, PolicyId};
use elzevir_web_templates::{
    ContentChoice, DeskFinding, DeskRecordForm, DeskRecordPage, I18n, WaitingDeskRecordView,
    WaitingDeskRecordsPage,
};
use serde::Deserialize;

use crate::incomplete::named;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::titles_to_catalog::record_href;
use crate::{AppState, render};

/// The page of the desk.
const PAGE: &str = "/equipe/circulacao/registro-minimo";
/// The cataloger's list.
const LIST: &str = "/equipe/acervo/registros-minimos";

/// The addresses of the page and of the list.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(PAGE, get(form).post(create))
        .route(LIST, get(list).post(review))
}

/// Whether the operator creates minimal records (item 11).
pub(crate) fn creates(state: &AppState, session: &ActiveSession) -> bool {
    state.quality_rules.is_some() && session.identity.creates_desk_records()
}

/// Whether the operator reviews them (item 14).
pub(crate) fn reviews(state: &AppState, session: &ActiveSession) -> bool {
    state.quality_rules.is_some() && session.identity.can(Permission::Cataloguing)
}

/// How many wait, for the Catalog hub (item 14).
pub(crate) async fn opening_count(state: &AppState) -> Option<u64> {
    Some(read(state, 1).await?.0.total)
}

/// What the desk typed, as the form sends it.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Typed {
    pub(crate) csrf: String,
    pub(crate) codigo: String,
    pub(crate) titulo: String,
    pub(crate) autor: String,
    pub(crate) isbn: String,
    pub(crate) politica: String,
    /// The findings "Create anyway" confirms, by name.
    pub(crate) confirmado: String,
}

/// The code read elsewhere, and what the last form created.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PageQuery {
    codigo: String,
    politica: String,
    criado: Option<i64>,
}

impl Typed {
    /// The form for a code that was read: a valid ISBN is no label of the library, so it
    /// goes to its own field (item 12). Words, which the barcode box may take too, are no
    /// label either: they are what the person knows of the title (item 19).
    pub(crate) fn read(code: &str) -> Self {
        let mut typed = Self::default();
        match scanned_isbn(code) {
            Some(isbn) => typed.isbn = isbn,
            None if code.split_whitespace().nth(1).is_some() => {
                code.trim().clone_into(&mut typed.titulo);
            }
            None => code.clone_into(&mut typed.codigo),
        }
        typed
    }
}

/// What the page says above the form.
#[derive(Default)]
pub(crate) struct Said {
    notice: Option<String>,
    pub(crate) refused: Option<String>,
    pub(crate) refused_href: Option<String>,
    errors: Vec<(&'static str, String)>,
    doubts: Vec<DeskDoubt>,
    status: StatusCode,
}

/// Why no minimal record was created.
pub(crate) enum Stopped {
    /// The person has something to correct or to confirm.
    Said(Box<Said>),
    /// The command could not run.
    Answer(Box<Response>),
}

/// The signed-in operator who passes `allowed`, or the answer to who does not.
fn admitted(
    state: &AppState,
    headers: &HeaderMap,
    allowed: impl Fn(&AppState, &ActiveSession) -> bool,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if state.quality_rules.is_none() {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    }
    if allowed(state, &session) {
        Ok(session)
    } else {
        Err(Box::new(crate::refusal::lacking(&session, |session| {
            allowed(state, session)
        })))
    }
}

/// `GET /equipe/circulacao/registro-minimo?codigo=` (item 12).
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let session = match admitted(&state, &headers, creates) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let code = query.codigo.trim();
    let typed = Typed {
        politica: query.politica,
        ..Typed::read(code)
    };
    let notice = match query.criado {
        Some(instance) => created(&state, InstanceId(instance), "desk-record-created").await,
        None => None,
    };
    let said = Said {
        notice,
        ..Said::default()
    };
    page(&state, &session, typed, said).await
}

/// "Created", with the title and the barcode (item 13), in the words of `key`.
pub(crate) async fn created(state: &AppState, instance: InstanceId, key: &str) -> Option<String> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let record = catalog.instance(instance).ok()??;
        let items = catalog.items(instance).ok()?;
        Some((record, items.into_iter().find_map(|item| item.barcode)?))
    });
    let (record, barcode) = read.await.ok()??;
    Some(
        state
            .inner
            .i18n
            .get_texts(key, &[("title", &record.title), ("barcode", &barcode)]),
    )
}

/// The form with what was typed, what is wrong in it and what waits for a confirmation;
/// none when the catalog cannot be read.
pub(crate) async fn filled(
    state: &AppState,
    typed: Typed,
    said: &mut Said,
) -> Option<DeskRecordForm> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let doubts = std::mem::take(&mut said.doubts);
    let worker_state = state.clone();
    let code = typed.codigo.trim().to_owned();
    let chosen = typed.politica.trim().to_owned();
    let read = tokio::task::spawn_blocking(move || {
        let policies = policies(&*catalog, &chosen)?;
        let confirming: Vec<_> = doubts.iter().map(|doubt| doubt.kind().as_str()).collect();
        let findings: Vec<_> = doubts
            .iter()
            .map(|doubt| finding(&worker_state.inner.i18n, &*catalog, &code, doubt))
            .collect();
        Some((policies, confirming.join(" "), findings))
    });
    let (policies, confirming, findings) = read.await.ok()??;
    Some(DeskRecordForm {
        barcode: typed.codigo,
        title: typed.titulo,
        author: typed.autor,
        isbn: typed.isbn,
        no_policy: !policies.iter().any(|policy| policy.selected),
        policies,
        errors: std::mem::take(&mut said.errors),
        findings,
        confirming,
        ..DeskRecordForm::default()
    })
}

async fn page(state: &AppState, session: &ActiveSession, typed: Typed, mut said: Said) -> Response {
    let Some(form) = filled(state, typed, &mut said).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let branch = crate::active_branch::branches(state, session)
        .await
        .into_iter()
        .find(|branch| branch.selected)
        .map(|branch| branch.name);
    let mut response = render(&DeskRecordPage {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        branch,
        form,
        notice: said.notice,
        refused: said.refused,
        refused_href: said.refused_href,
        list: reviews(state, session).then_some(LIST),
    });
    *response.status_mut() = said.status;
    response
}

/// The library's policies, with the one typed chosen, or the only one there is.
fn policies(catalog: &dyn CatalogReader, typed: &str) -> Option<Vec<ContentChoice>> {
    let policies = catalog.codes().ok()?.policies;
    let only = policies.len() == 1;
    Some(
        policies
            .into_iter()
            .map(|policy| {
                let value = policy.id.0.to_string();
                ContentChoice {
                    selected: only || value == typed,
                    value,
                    label: policy.name,
                }
            })
            .collect(),
    )
}

/// A finding in words, with the record it names (item 7).
fn finding(t: &I18n, catalog: &dyn CatalogReader, code: &str, doubt: &DeskDoubt) -> DeskFinding {
    let href = |record: &StoredRecord| record_href(catalog, record.work, record.instance);
    match doubt {
        DeskDoubt::IsbnAsBarcode(_) => DeskFinding {
            text: t.get_with("desk-record-found-isbn-barcode", "code", code),
            href: None,
        },
        DeskDoubt::AlikeBarcode { barcode, record } => DeskFinding {
            text: t.get_texts(
                "desk-record-found-alike",
                &[("barcode", barcode), ("title", &record.title)],
            ),
            href: href(record),
        },
        DeskDoubt::SameIsbn(record) => DeskFinding {
            text: t.get_with("desk-record-found-same-isbn", "title", &record.title),
            href: href(record),
        },
    }
}

/// The command the form asks for, at `branch`.
fn command(state: &AppState, typed: &Typed, branch: BranchId) -> DeskRecord {
    DeskRecord {
        title: typed.titulo.clone(),
        author: typed.autor.clone(),
        isbn: typed.isbn.clone(),
        barcode: typed.codigo.clone(),
        // No policy has this number, so the writer names the field with the others.
        policy: PolicyId(typed.politica.trim().parse().unwrap_or(0)),
        branch,
        on: crate::patrons::today(state),
        confirmed: typed
            .confirmado
            .split_whitespace()
            .filter_map(DeskDoubtKind::from_name)
            .collect(),
    }
}

/// `POST /equipe/circulacao/registro-minimo` (items 2 and 5 to 9).
async fn create(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(typed): Form<Typed>,
) -> Response {
    let session = match admitted(&state, &headers, creates) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &typed.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some(branch) = crate::active_branch::active(&state, &session).await else {
        let said = Said {
            status: StatusCode::CONFLICT,
            ..Said::default()
        };
        return page(&state, &session, typed, said).await;
    };
    match register(&state, &session, &typed, branch).await {
        Ok(instance) => created_page(instance, &typed),
        Err(Stopped::Said(said)) => page(&state, &session, typed, *said).await,
        Err(Stopped::Answer(response)) => *response,
    }
}

/// Creates the record at `branch`, or says what stopped it. The same form sent again
/// answers with the record of the first time (item 8).
pub(crate) async fn register(
    state: &AppState,
    session: &ActiveSession,
    typed: &Typed,
    branch: BranchId,
) -> Result<InstanceId, Stopped> {
    let answer = |response: Response| Stopped::Answer(Box::new(response));
    let edit = Edit::AddDeskRecord(Box::new(command(state, typed, branch)));
    let refusal = match apply(state, session, edit).await {
        Ok(CatalogOutput::Record { instance, .. }) => return Ok(instance),
        Err(EditFailed::Refused(CatalogRefusal::DeskRecord(refusal))) => refusal,
        Ok(_) => return Err(answer(StatusCode::INTERNAL_SERVER_ERROR.into_response())),
        Err(error) => return Err(answer(failed(&error))),
    };
    Err(Stopped::Said(Box::new(match refusal {
        DeskRecordRefusal::Repeated { instance, .. } => return Ok(instance),
        DeskRecordRefusal::Fields(errors) => Said {
            errors: errors
                .iter()
                .map(|error| wrong(&state.inner.i18n, error))
                .collect(),
            status: StatusCode::UNPROCESSABLE_ENTITY,
            ..Said::default()
        },
        DeskRecordRefusal::BarcodeTaken(record) => taken(state, typed, record).await,
        DeskRecordRefusal::Doubts(doubts) => Said {
            doubts,
            status: StatusCode::CONFLICT,
            ..Said::default()
        },
        DeskRecordRefusal::NotWaiting(_) => {
            return Err(answer(StatusCode::INTERNAL_SERVER_ERROR.into_response()));
        }
    })))
}

/// The page ready for the next book, with the policy kept (item 13).
fn created_page(instance: InstanceId, typed: &Typed) -> Response {
    let policy: i64 = typed.politica.trim().parse().unwrap_or(0);
    Redirect::to(&format!("{PAGE}?criado={}&politica={policy}", instance.0)).into_response()
}

/// A field refused, by its name in the form, and why (item 5).
fn wrong(t: &I18n, error: &FieldError) -> (&'static str, String) {
    // The record keeps the ISBN among its identifiers.
    let field = if error.field == "identifiers" {
        "isbn"
    } else {
        error.field
    };
    (field, t.get(error.message_key))
}

/// The barcode is on another record (item 6).
async fn taken(state: &AppState, typed: &Typed, record: StoredRecord) -> Said {
    let refused = state.inner.i18n.get_texts(
        "desk-record-taken",
        &[("barcode", typed.codigo.trim()), ("title", &record.title)],
    );
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let href =
        tokio::task::spawn_blocking(move || record_href(&*catalog, record.work, record.instance));
    Said {
        refused: Some(refused),
        // Without its address the record is still named.
        refused_href: href.await.ok().flatten(),
        status: StatusCode::CONFLICT,
        ..Said::default()
    }
}

async fn apply(
    state: &AppState,
    session: &ActiveSession,
    edit: Edit,
) -> Result<CatalogOutput, EditFailed> {
    let editor = Arc::clone(&state.inner.staff_ports.editor);
    let actor = session.identity.id;
    tokio::task::spawn_blocking(move || editor.apply(actor, edit))
        .await
        .unwrap_or_else(|error| Err(EditFailed::Unavailable(error.to_string())))
}

fn failed(error: &EditFailed) -> Response {
    if matches!(error, EditFailed::Busy) {
        return (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::RETRY_AFTER, "1")],
        )
            .into_response();
    }
    StatusCode::SERVICE_UNAVAILABLE.into_response()
}

/// The page of the list asked for, and what the button that led here did.
#[derive(Debug, Default, Deserialize)]
struct ListQuery {
    /// The page, from 1.
    #[serde(default)]
    pagina: Option<usize>,
    /// The record just reviewed.
    #[serde(default)]
    feito: Option<i64>,
    /// The line it was on, which the next record took.
    #[serde(default)]
    linha: Option<usize>,
}

/// A review button beside a record.
#[derive(Debug, Deserialize)]
struct ReviewForm {
    csrf: String,
    instancia: i64,
    mostrar: String,
    #[serde(default)]
    pagina: Option<usize>,
    #[serde(default)]
    linha: Option<usize>,
}

/// The page `page` of the list, with the address each title opens in the catalog.
async fn read(state: &AppState, page: usize) -> Option<(WaitingDeskRecords, Vec<Option<String>>)> {
    let rules = state.quality_rules.clone()?;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let found = rules.desk_records(page).ok()?;
        let links = found
            .records
            .iter()
            .map(|waiting| record_href(&*catalog, waiting.record.work, waiting.record.instance))
            .collect();
        Some((found, links))
    });
    read.await.ok()?
}

fn view(
    t: &I18n,
    waiting: &WaitingDeskRecord,
    href: Option<String>,
    focused: bool,
) -> WaitingDeskRecordView {
    let missing: Vec<_> = waiting.missing.iter().map(|rule| named(t, rule)).collect();
    WaitingDeskRecordView {
        instance: waiting.record.instance.0,
        title: waiting.record.title.clone(),
        href,
        barcodes: waiting.barcodes.join(", "),
        since: waiting.since.to_string(),
        created_by: waiting.created_by.clone().unwrap_or_default(),
        missing: missing.join(", "),
        focused,
    }
}

/// The list, with a notice or a refusal above it.
async fn list_page(
    state: &AppState,
    csrf: &str,
    query: &ListQuery,
    notice: Option<String>,
    refused: Option<String>,
) -> Response {
    let Some((found, links)) = read(state, query.pagina.unwrap_or(1)).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let last = found.records.len().saturating_sub(1);
    let line = query.linha.map(|line| line.min(last));
    let shown = found.page.saturating_mul(DESK_RECORDS_PER_PAGE);
    let status = if refused.is_some() {
        StatusCode::CONFLICT
    } else {
        StatusCode::OK
    };
    let mut response = render(&WaitingDeskRecordsPage {
        t,
        csrf,
        page: found.page,
        total: t.get_numbers("desk-records-total", &[("count", found.total)]),
        expects: found
            .records
            .iter()
            .any(|waiting| !waiting.missing.is_empty()),
        rows: found
            .records
            .iter()
            .zip(links)
            .enumerate()
            .map(|(at, (waiting, href))| view(t, waiting, href, line == Some(at)))
            .collect(),
        previous: (found.page > 1).then(|| format!("{LIST}?pagina={}", found.page - 1)),
        next: (u64::try_from(shown).unwrap_or(u64::MAX) < found.total)
            .then(|| format!("{LIST}?pagina={}", found.page + 1)),
        notice,
        refused,
    });
    *response.status_mut() = status;
    response
}

/// `GET /equipe/acervo/registros-minimos?pagina=N` (item 14).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> Response {
    let session = match admitted(&state, &headers, reviews) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    let notice = match query.feito {
        Some(instance) => Some(reviewed(&state, InstanceId(instance)).await),
        None => None,
    };
    list_page(&state, &session.csrf, &query, notice, None).await
}

/// What says that `instance` left the list, by its title.
async fn reviewed(state: &AppState, instance: InstanceId) -> String {
    let t = &state.inner.i18n;
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || catalog.instance(instance));
    match read.await {
        Ok(Ok(Some(record))) => t.get_with("desk-records-done", "title", &record.title),
        _ => t.get("desk-records-done-untitled"),
    }
}

/// `POST /equipe/acervo/registros-minimos`: a review (items 15 and 16).
async fn review(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<ReviewForm>,
) -> Response {
    let session = match admitted(&state, &headers, reviews) {
        Ok(session) => session,
        Err(refused) => return *refused,
    };
    if !tokens_match(&session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let show = match form.mostrar.as_str() {
        "1" => true,
        "0" => false,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let query = ListQuery {
        pagina: Some(form.pagina.unwrap_or(1).max(1)),
        feito: None,
        linha: Some(form.linha.unwrap_or(0)),
    };
    let edit = Edit::ReviewDeskRecord(DeskRecordReview {
        instance: InstanceId(form.instancia),
        show,
    });
    match apply(&state, &session, edit).await {
        Ok(_) => Redirect::to(&format!(
            "{LIST}?pagina={}&feito={}&linha={}",
            query.pagina.unwrap_or(1),
            form.instancia,
            query.linha.unwrap_or(0)
        ))
        .into_response(),
        Err(EditFailed::Refused(CatalogRefusal::DeskRecord(DeskRecordRefusal::NotWaiting(_)))) => {
            let refused = state.inner.i18n.get("desk-records-gone");
            list_page(&state, &session.csrf, &query, None, Some(refused)).await
        }
        Err(error) => failed(&error),
    }
}
