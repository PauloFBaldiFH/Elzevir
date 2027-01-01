// SPDX-License-Identifier: GPL-3.0-or-later
//! Authenticated staff access to prepared import batches.

use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};

use askama::Template;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequestParts, Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header, request::Parts};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Json, Router};
use elzevir_app::catalog::{CodeLists, NewRecord, RecordItem};
use elzevir_app::description::whole_title;
use elzevir_app::import::accents::FileCharset;
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchPort, BatchPreview, BatchRefusal, BatchReply, BatchState,
    BatchSummary, BatchView, Completion, FormatChoice, InterruptedBatch, MAX_BATCH_MANIFEST_BYTES,
    MatchedRecord,
};
use elzevir_app::import::containers::{Inventory, Kind, Selection};
use elzevir_app::import::edits::{Recipe, RenderReport};
use elzevir_app::import::independent::Class;
use elzevir_app::import::preview::{Defect, IssueKind, MAX_IMPORT_FILE_BYTES, MAX_PREVIEW_RECORDS};
use elzevir_app::import_detection::{Evidence, ImportFormat};
use elzevir_app::listing::sort_key;
use elzevir_app::matching::{ItemAction, OnMatch};
use elzevir_app::staff::{Permission, StaffId, StaffIdentity};
use elzevir_web_templates::{
    I18n, I18nError, ImportAccents, ImportBatchLink, ImportChoice, ImportDetail, ImportDraft,
    ImportMatch, ImportPage, ImportPreview, ImportReceipt, ImportSample, ImportStopped,
    ImportUnreadable, ImportUpload, ImportView, RecordBlocks, RecordFields, UnfinishedImport,
};
use serde::Deserialize;
use tokio::sync::mpsc;

use crate::import_left::{left_json, left_view};
use crate::import_rules::RuleForm;
use crate::record_fields::{instance_group, item_fields, native_item_fields, work_group};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render, staff::current_session};

mod dump_tables;
mod inspection;
mod library;
mod mixed;
mod recipe_columns;
mod recipe_links;
mod recipe_own;
mod recipe_patrons;
mod recipe_propose;
mod recipe_whole;
mod recipes;
mod registration;
mod relations;
pub(crate) mod repositories;
pub use repositories::harvest_message;
mod scoped;
mod source_sets;

const ROOT: &str = "/equipe/acervo/importar";
const MAX_UPLOAD_BYTES: usize = MAX_IMPORT_FILE_BYTES + 64 * 1024;
const MAX_RETAINED_RECEIPTS: usize = 10;
const DIAGNOSTICS_PER_PAGE: usize = 20;
const MAX_FORM_FIELD_BYTES: usize = 64;

type SavedReceipt = (StaffId, String, Arc<Completion>);

pub(crate) struct Imports {
    port: Arc<dyn BatchPort>,
    portuguese: I18n,
    receipts: Mutex<VecDeque<SavedReceipt>>,
    /// The reviews of everything a recipe has still to write.
    reviewing: recipe_whole::Reviewing,
}

impl Imports {
    pub(crate) fn new(port: Arc<dyn BatchPort>) -> Result<Self, I18nError> {
        Ok(Self {
            port,
            portuguese: I18n::import_portuguese()?,
            receipts: Mutex::default(),
            reviewing: recipe_whole::Reviewing::default(),
        })
    }

    /// Runs `command` as `operator` away from the request thread, for pages outside the
    /// import page that read the operator's own batches (orders.md, item 15).
    pub(crate) async fn run_as(
        &self,
        operator: StaffIdentity,
        command: BatchCommand,
    ) -> Result<BatchReply, BatchError> {
        let port = Arc::clone(&self.port);
        join(tokio::task::spawn_blocking(move || {
            port.execute(&operator, command)
        }))
        .await
    }

    fn remember(&self, operator: StaffId, id: String, completion: Completion) {
        let mut receipts = self.receipts.lock().unwrap_or_else(PoisonError::into_inner);
        receipts.retain(|(who, batch, _)| *who != operator || *batch != id);
        if receipts.len() == MAX_RETAINED_RECEIPTS {
            receipts.pop_front();
        }
        receipts.push_back((operator, id, Arc::new(completion)));
    }

    fn receipt(&self, operator: StaffId, id: &str) -> Option<Arc<Completion>> {
        self.receipts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(who, batch, _)| *who == operator && batch == id)
            .map(|(_, _, receipt)| Arc::clone(receipt))
    }

    fn recent(&self, operator: StaffId) -> Vec<String> {
        self.receipts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .rev()
            .filter(|(owner, _, _)| *owner == operator)
            .map(|(_, id, _)| id.clone())
            .collect()
    }
}

struct ImportSession {
    active: ActiveSession,
    imports: Arc<Imports>,
    pt: bool,
}

/// Whether the operator may see every operator's staged batches: the tests of the import
/// session and of [`library::list`], for the registry of staff screens (interface §22 item 5).
pub(crate) fn inventories_imports(state: &AppState, session: &ActiveSession) -> bool {
    crate::staff_bar::imports(state, session) && session.identity.can_inventory_sources()
}

/// How many batches the library-wide list shows `session` (§22 item 19): `None` when the
/// library imports nothing or the list cannot be read.
pub(crate) async fn library_count(state: &AppState, session: &ActiveSession) -> Option<u64> {
    match batch_reply(state, session, BatchCommand::Library).await? {
        BatchReply::Library(batches) => u64::try_from(batches.len()).ok(),
        _ => None,
    }
}

/// How many of the operator's own batches of `class` its import page lists (§22 item 19).
pub(crate) async fn class_count(
    state: &AppState,
    session: &ActiveSession,
    class: Class,
) -> Option<u64> {
    match batch_reply(state, session, BatchCommand::ClassList(class)).await? {
        BatchReply::List(batches) => u64::try_from(batches.len()).ok(),
        _ => None,
    }
}

async fn batch_reply(
    state: &AppState,
    session: &ActiveSession,
    command: BatchCommand,
) -> Option<BatchReply> {
    let imports = state.imports.clone()?;
    imports.run_as(session.identity.clone(), command).await.ok()
}

impl FromRequestParts<AppState> for ImportSession {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Response> {
        let Some(active) = current_session(state, &parts.headers) else {
            return Err(Redirect::to("/equipe/login").into_response());
        };
        let Some(imports) = state.imports.clone() else {
            return Err(StatusCode::SERVICE_UNAVAILABLE.into_response());
        };
        let session = Self {
            active,
            imports,
            pt: prefers_portuguese(&parts.headers),
        };
        let patron_route = parts.uri.path() == "/equipe/importar/leitores"
            || parts.uri.path().starts_with("/equipe/importar/leitores/");
        let permission = if patron_route {
            Permission::EditPatrons
        } else {
            Permission::Cataloguing
        };
        if !session.active.identity.can(permission) {
            return Err(session.error(state, StatusCode::FORBIDDEN, "import-permission", None));
        }
        Ok(session)
    }
}

fn prefers_portuguese(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| {
            value
                .split(',')
                .find_map(|part| {
                    let mut pieces = part.split(';');
                    let tag = pieces.next()?.trim().split('-').next()?;
                    if pieces.any(|param| {
                        param.trim().strip_prefix("q=").is_some_and(|value| {
                            !value.is_empty() && value.bytes().all(|b| matches!(b, b'0' | b'.'))
                        })
                    }) {
                        return None;
                    }
                    match tag.to_ascii_lowercase().as_str() {
                        "pt" => Some(true),
                        "en" => Some(false),
                        _ => None,
                    }
                })
                .unwrap_or(false)
        })
}

impl ImportSession {
    fn can_inventory_sources(&self) -> bool {
        self.active.identity.can_inventory_sources()
    }

    fn translations<'a>(&'a self, state: &'a AppState) -> &'a I18n {
        if self.pt {
            &self.imports.portuguese
        } else {
            &state.inner.i18n
        }
    }

    fn page(
        &self,
        state: &AppState,
        view: ImportView,
        status: StatusCode,
        notice: Option<&'static str>,
        detail: Option<ImportDetail>,
    ) -> Response {
        let mut response = render(&ImportPage {
            t: self.translations(state),
            csrf: &self.active.csrf,
            view,
            notice,
            detail,
        });
        if response.status().is_success() {
            *response.status_mut() = status;
        }
        response
    }

    fn error(
        &self,
        state: &AppState,
        status: StatusCode,
        key: &'static str,
        detail: Option<ImportDetail>,
    ) -> Response {
        self.page(state, ImportView::Error, status, Some(key), detail)
    }

    fn failure(&self, state: &AppState, error: BatchError) -> Response {
        let (status, key, detail) = error_view(self.translations(state), error);
        self.error(state, status, key, detail)
    }

    fn start(
        &self,
        command: BatchCommand,
    ) -> tokio::task::JoinHandle<Result<BatchReply, BatchError>> {
        let port = Arc::clone(&self.imports.port);
        let operator = self.active.identity.clone();
        tokio::task::spawn_blocking(move || port.execute(&operator, command))
    }

    async fn run(&self, command: BatchCommand) -> Result<BatchReply, BatchError> {
        join(self.start(command)).await
    }
}

async fn join(
    job: tokio::task::JoinHandle<Result<BatchReply, BatchError>>,
) -> Result<BatchReply, BatchError> {
    job.await
        .map_err(|error| BatchError::Unavailable(error.to_string()))?
}

fn error_view(t: &I18n, error: BatchError) -> (StatusCode, &'static str, Option<ImportDetail>) {
    match error {
        BatchError::Missing(_) => (StatusCode::NOT_FOUND, "import-missing", None),
        BatchError::Conflict(_) => (StatusCode::CONFLICT, "import-stale", None),
        BatchError::Refused(refusal) => (
            match refusal {
                BatchRefusal::AlreadyIn { .. } | BatchRefusal::PartlyIn { .. } => {
                    StatusCode::CONFLICT
                }
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            },
            refusal_key(&refusal),
            crate::import_cells::explain(t, &refusal).map(ImportDetail::Explained),
        ),
        BatchError::Invalid(detail) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            "import-invalid",
            Some(ImportDetail::Technical(detail)),
        ),
        BatchError::Unavailable(_) => (StatusCode::SERVICE_UNAVAILABLE, "import-unavailable", None),
    }
}

fn refusal_key(refusal: &BatchRefusal) -> &'static str {
    match refusal {
        BatchRefusal::IncompatibleRecipe => "import-refused-incompatible",
        BatchRefusal::ChooseMember => "import-refused-member",
        BatchRefusal::MappingNotForMember => "import-refused-mapping",
        BatchRefusal::EditsNotForSpreadsheet => "import-refused-edits",
        BatchRefusal::SourceTooLarge => "import-refused-source-size",
        BatchRefusal::RecipeTooLarge => "import-refused-size",
        BatchRefusal::UnknownFormat => "import-refused-format",
        BatchRefusal::ColumnMapping { .. } => "import-refused-columns",
        BatchRefusal::Cell { .. } | BatchRefusal::RepeatedBarcode { .. } => "import-refused-cell",
        BatchRefusal::OperatorNotPermitted { .. } => "import-refused-operator",
        BatchRefusal::AlreadyIn { .. } => "import-refused-already-in",
        BatchRefusal::PartlyIn { .. } => "import-refused-partly-in",
        BatchRefusal::XmlWithoutNamespace => "import-refused-namespace",
    }
}

/// The tables of a dump in a source set: list, choice and the dump's removal.
fn dump_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/importar/{id}/tabelas",
            get(dump_tables::show)
                .post(dump_tables::extract)
                .layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/tabelas/apagar-dump",
            post(dump_tables::remove),
        )
}

/// The catalog recipe routes of a source set: review, proposal and writing.
fn recipe_routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/acervo/importar/{id}/receita",
            get(recipes::download)
                .merge(post(recipes::review).layer(DefaultBodyLimit::max(1024 * 1024))),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/propor",
            post(recipe_propose::propose).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/gravar",
            post(recipes::write).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/conferir",
            post(recipe_whole::start).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/confirmar",
            post(recipe_whole::confirm).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/parar",
            post(recipe_whole::stop),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/conferencia",
            get(recipe_whole::show),
        )
        .route(
            "/equipe/acervo/importar/{id}/receita/leitores",
            post(recipe_patrons::mixed_write).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
}

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/importar/{classe}",
            get(scoped::home)
                .merge(post(scoped::upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))),
        )
        .route(
            "/equipe/importar/{classe}/{id}",
            get(scoped::member)
                .merge(post(scoped::review).layer(DefaultBodyLimit::max(256 * 1024))),
        )
        .route(
            "/equipe/importar/{classe}/{id}/cancelar",
            post(scoped::cancel),
        )
        .route(
            "/equipe/importar/{classe}/{id}/receita",
            post(recipe_patrons::review).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(
            "/equipe/importar/{classe}/{id}/receita/propor",
            post(recipe_patrons::propose),
        )
        .route(
            "/equipe/importar/{classe}/{id}/receita/gravar",
            post(recipe_patrons::write).layer(DefaultBodyLimit::max(1024 * 1024)),
        )
        .route(library::LIST, get(library::list))
        .route(
            "/equipe/acervo/importar/todos/{id}/cancelar",
            post(library::cancel),
        )
        .route(
            ROOT,
            get(home).merge(post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))),
        )
        .route(
            "/equipe/acervo/importar/inventario/postgresql",
            post(postgres_inventory).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/equipe/acervo/importar/conjuntos",
            post(source_sets::upload_set).layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES)),
        )
        .route(
            "/equipe/acervo/importar/{id}/dependencias",
            post(mixed::review).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route("/equipe/acervo/importar/{id}", get(batch))
        // The record's "Import origin" panel, beside its History.
        .route(
            "/equipe/acervo/instancia/{id}/origem",
            get(crate::history::instance_origin),
        )
        .route("/equipe/acervo/importar/modelo/{format}", get(model))
        .route("/equipe/acervo/importar/{id}/resultado", get(result))
        .route("/equipe/acervo/importar/{id}/regra", post(rule))
        .route(
            "/equipe/acervo/importar/{id}/relacoes",
            post(relations::preview).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .merge(recipe_routes())
        .merge(dump_routes())
        .merge(repositories::routes())
        .route(
            "/equipe/acervo/importar/{id}/inspecionar",
            post(inspection::preview).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/leitores",
            post(registration::register).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/autoridades",
            post(registration::authorities).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/cadastros",
            post(registration::both).layer(DefaultBodyLimit::max(512 * 1024)),
        )
        .route(
            "/equipe/acervo/importar/{id}/circulacao",
            post(registration::movements).layer(DefaultBodyLimit::max(256 * 1024)),
        )
        .route("/equipe/acervo/importar/{id}/planilha", post(sheet))
        .route(
            "/equipe/acervo/importar/{id}/conjunto",
            post(source_sets::archive_set),
        )
        .route("/equipe/acervo/importar/{id}/{action}", post(change))
        .layer(axum::middleware::map_response(private))
}

async fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response
}

async fn home(
    State(state): State<AppState>,
    session: ImportSession,
    Query(page): Query<Page>,
) -> Response {
    match session.run(BatchCommand::List).await {
        Ok(BatchReply::List(batches)) => {
            let t = session.translations(&state);
            let batches = batches
                .into_iter()
                .map(|batch| batch_link(&state, t, batch))
                .collect();
            session.page(
                &state,
                ImportView::Home(
                    batches,
                    session.imports.recent(session.active.identity.id),
                    if page.source.as_deref() == Some("archive") {
                        ImportUpload::Archive
                    } else if page.koha_sql {
                        ImportUpload::KohaSql
                    } else if page.tabular {
                        ImportUpload::Table
                    } else {
                        ImportUpload::Auto
                    },
                    session.can_inventory_sources(),
                ),
                StatusCode::OK,
                None,
                None,
            )
        }
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

async fn upload(
    State(state): State<AppState>,
    session: ImportSession,
    form: Result<Multipart, axum::extract::multipart::MultipartRejection>,
) -> Response {
    let Ok(mut form) = form else {
        return session.error(
            &state,
            StatusCode::BAD_REQUEST,
            "import-upload-invalid",
            None,
        );
    };
    if !upload_token(&mut form, &session.active.csrf).await {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let invalid = || {
        session.error(
            &state,
            StatusCode::BAD_REQUEST,
            "import-upload-invalid",
            None,
        )
    };
    let Ok(Some(mut field)) = form.next_field().await else {
        return invalid();
    };
    let mut selected = None;
    if field.name() == Some("format") {
        let Some(text) = short_text(field).await else {
            return invalid();
        };
        let Ok(choice) = parse_format(&text) else {
            return invalid();
        };
        selected = choice;
        let Ok(Some(next)) = form.next_field().await else {
            return invalid();
        };
        field = next;
    }
    if field.name() != Some("file") || field.file_name().is_none() {
        return invalid();
    }
    let (send, reader) = UploadReader::channel();
    let job = session.start(BatchCommand::Stage(Box::new(reader), selected));
    let transferred = transfer(field, &send).await;
    finish_upload(transferred, &mut form, send).await;
    match join(job).await {
        Ok(BatchReply::Batch(view)) => {
            Redirect::to(&format!("{ROOT}/{}", view.batch.id)).into_response()
        }
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

async fn postgres_inventory(
    State(state): State<AppState>,
    session: ImportSession,
    mut form: Multipart,
) -> Response {
    if !session.can_inventory_sources() || !upload_token(&mut form, &session.active.csrf).await {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let Ok(Some(field)) = form.next_field().await else {
        return session.error(
            &state,
            StatusCode::BAD_REQUEST,
            "import-upload-invalid",
            None,
        );
    };
    if field.name() != Some("file") || field.file_name().is_none() {
        return session.error(
            &state,
            StatusCode::BAD_REQUEST,
            "import-upload-invalid",
            None,
        );
    }
    let (send, reader) = UploadReader::channel();
    let job = tokio::task::spawn_blocking(move || {
        elzevir_app::import::postgres::inventory(io::BufReader::new(reader))
    });
    let transferred = transfer(field, &send).await;
    finish_upload(transferred, &mut form, send).await;
    match job.await {
        Ok(Ok(report)) => {
            let rows = report
                .tables
                .into_iter()
                .map(|(name, table)| elzevir_web_templates::PostgresTable {
                    name,
                    columns: table.columns.join(", "),
                    rows: table.rows,
                    nulls: table.nulls,
                    empty: table.empty,
                })
                .collect();
            session.page(
                &state,
                ImportView::Postgres(rows, report.large_objects),
                StatusCode::OK,
                None,
                None,
            )
        }
        Ok(Err(error)) => session.error(
            &state,
            StatusCode::UNPROCESSABLE_ENTITY,
            "import-invalid",
            Some(ImportDetail::Technical(error.to_string())),
        ),
        Err(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

pub(crate) async fn upload_token(form: &mut Multipart, expected: &str) -> bool {
    let Ok(Some(field)) = form.next_field().await else {
        return false;
    };
    if field.name() != Some("csrf") || field.file_name().is_some() {
        return false;
    }
    short_text(field)
        .await
        .is_some_and(|token| tokens_match(expected, &token))
}

async fn short_text(field: axum::extract::multipart::Field<'_>) -> Option<String> {
    limited_text(field, MAX_FORM_FIELD_BYTES).await
}

async fn limited_text(
    mut field: axum::extract::multipart::Field<'_>,
    limit: usize,
) -> Option<String> {
    let mut text = Vec::with_capacity(MAX_FORM_FIELD_BYTES);
    loop {
        match field.chunk().await {
            Ok(Some(chunk)) if chunk.len() <= limit.saturating_sub(text.len()) => {
                text.extend_from_slice(&chunk);
            }
            Ok(None) => return String::from_utf8(text).ok(),
            _ => return None,
        }
    }
}

async fn transfer(
    mut field: axum::extract::multipart::Field<'_>,
    send: &mpsc::Sender<Option<Bytes>>,
) -> Result<(), ()> {
    while let Some(chunk) = field.chunk().await.map_err(drop)? {
        send.send(Some(chunk)).await.map_err(drop)?;
    }
    Ok(())
}

// Only a complete final file part produces a clean EOF in the blocking reader.
async fn finish_upload(
    transferred: Result<(), ()>,
    form: &mut Multipart,
    send: mpsc::Sender<Option<Bytes>>,
) {
    if transferred.is_ok() && matches!(form.next_field().await, Ok(None)) {
        // A reader that already refused the file has closed its channel.
        drop(send.send(None).await);
    }
}

struct UploadReader {
    receive: mpsc::Receiver<Option<Bytes>>,
    chunk: Bytes,
    ended: bool,
}

impl UploadReader {
    fn channel() -> (mpsc::Sender<Option<Bytes>>, Self) {
        let (send, receive) = mpsc::channel(2);
        (
            send,
            Self {
                receive,
                chunk: Bytes::new(),
                ended: false,
            },
        )
    }
}

impl Read for UploadReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() || self.ended {
            return Ok(0);
        }
        while self.chunk.is_empty() {
            match self.receive.blocking_recv() {
                Some(Some(chunk)) => self.chunk = chunk,
                Some(None) => {
                    self.ended = true;
                    return Ok(0);
                }
                None => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "upload did not finish",
                    ));
                }
            }
        }
        self.chunk
            .split_to(output.len().min(self.chunk.len()))
            .as_ref()
            .read(output)
    }
}

#[derive(Default, Deserialize)]
struct Page {
    from: Option<u64>,
    #[serde(default)]
    problems: usize,
    #[serde(default)]
    download: bool,
    #[serde(default)]
    tabular: bool,
    #[serde(default)]
    koha_sql: bool,
    source: Option<String>,
    /// The batch with the dump that this set's tables came from.
    dump: Option<String>,
}

async fn batch(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Query(mut page): Query<Page>,
) -> Response {
    match session.run(BatchCommand::View(id, page.from)).await {
        Ok(BatchReply::Batch(mut view)) => {
            if let Some(set) = view.sources.take() {
                let dump = page.dump.take();
                return source_sets::show_set(&state, &session, view.batch, set, dump, None).await;
            }
            show_batch(&state, &session, *view, &page, None)
        }
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

#[derive(Deserialize)]
struct OperationForm {
    csrf: String,
    revision: u64,
    #[serde(default)]
    recipe: String,
    format: Option<String>,
    acknowledged: Option<String>,
}

async fn change(
    State(state): State<AppState>,
    session: ImportSession,
    Path((id, action)): Path<(String, String)>,
    form: Result<Form<OperationForm>, axum::extract::rejection::FormRejection>,
) -> Response {
    let Ok(Form(form)) = form else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    if !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let command = match action.as_str() {
        "editar" => match parse_recipe(&form.recipe).and_then(|recipe| {
            let format = match form.format.as_deref() {
                None => FormatChoice::Keep,
                Some(text) => parse_format(text)?.map_or(FormatChoice::Detect, FormatChoice::Use),
            };
            Ok(BatchCommand::Edit(
                id.clone(),
                form.revision,
                recipe,
                format,
            ))
        }) {
            Ok(command) => command,
            Err(error) => return edit_failure(&state, &session, id, form.recipe, error).await,
        },
        "prever" => BatchCommand::Preview(id.clone(), Some(form.revision), Some(0)),
        "confirmar" => return confirm(&state, &session, id, form.revision).await,
        "revisar" => BatchCommand::Reopen(id.clone(), form.revision),
        "cancelar" => BatchCommand::Cancel(
            id.clone(),
            Some(form.revision),
            form.acknowledged.as_deref() == Some("yes"),
        ),
        _ => return session.error(&state, StatusCode::NOT_FOUND, "import-missing", None),
    };
    match session.run(command).await {
        Ok(BatchReply::Batch(mut view)) if action == "prever" => {
            if let Some(set) = view.sources.take() {
                return source_sets::show_set(
                    &state,
                    &session,
                    view.batch,
                    set,
                    None,
                    Some("import-source-verified"),
                )
                .await;
            }
            show_batch(&state, &session, *view, &Page::default(), None)
        }
        Ok(BatchReply::Batch(view)) => {
            Redirect::to(&format!("{ROOT}/{}", view.batch.id)).into_response()
        }
        Ok(BatchReply::Cancelled) => Redirect::to(ROOT).into_response(),
        Ok(
            BatchReply::List(_)
            | BatchReply::Library(_)
            | BatchReply::Completed(_)
            | BatchReply::Relations(_)
            | BatchReply::Registrations(_)
            | BatchReply::Movements(_)
            | BatchReply::Registration(_)
            | BatchReply::MixedReview(_)
            | BatchReply::Inspection(_)
            | BatchReply::DumpTables(_)
            | BatchReply::Recipe(_)
            | BatchReply::RecipeWrite(_)
            | BatchReply::RecipeWhole(_)
            | BatchReply::RecipeConfirmed(_)
            | BatchReply::LastRecipeWhole(_)
            | BatchReply::RecipeStopping
            | BatchReply::PatronRecipe(_)
            | BatchReply::Proposal(_)
            | BatchReply::PatronWrite(_)
            | BatchReply::StoredRecipe(_)
            | BatchReply::Order(_),
        ) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
        Err(error) if action == "editar" => {
            edit_failure(&state, &session, id, form.recipe, error).await
        }
        Err(error) => session.failure(&state, error),
    }
}

async fn confirm(state: &AppState, session: &ImportSession, id: String, revision: u64) -> Response {
    let url = format!("{ROOT}/{id}/resultado");
    let imports = Arc::clone(&session.imports);
    let actor = session.active.identity.clone();
    // Record the outcome even if the request disappears while the writer is working.
    match tokio::task::spawn_blocking(move || {
        match imports
            .port
            .execute(&actor, BatchCommand::Confirm(id.clone(), revision))?
        {
            BatchReply::Completed(completion) => {
                imports.remember(actor.id, id, completion);
                Ok(())
            }
            _ => Err(BatchError::Unavailable(
                "unexpected confirmation reply".into(),
            )),
        }
    })
    .await
    {
        Ok(Ok(())) => Redirect::to(&url).into_response(),
        Ok(Err(error)) => session.failure(state, error),
        Err(_) => session.error(
            state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

fn parse_format(value: &str) -> Result<Option<ImportFormat>, BatchError> {
    match value {
        "auto" => Ok(None),
        "iso" => Ok(Some(ImportFormat::Iso2709)),
        "xml" => Ok(Some(ImportFormat::MarcXml)),
        "mrk" => Ok(Some(ImportFormat::MarcText)),
        "table" => Ok(Some(ImportFormat::Delimited)),
        "sql" => Ok(Some(ImportFormat::KohaSqlDump)),
        "archive" => Ok(Some(ImportFormat::Archive)),
        _ => Err(BatchRefusal::UnknownFormat.into()),
    }
}

fn parse_recipe(value: &str) -> Result<Recipe, BatchError> {
    if value.len() as u64 > MAX_BATCH_MANIFEST_BYTES {
        return Err(BatchRefusal::RecipeTooLarge.into());
    }
    Recipe::parse(value).map_err(|error| BatchError::Invalid(error.to_string()))
}

async fn edit_failure(
    state: &AppState,
    session: &ImportSession,
    id: String,
    recipe: String,
    error: BatchError,
) -> Response {
    match session.run(BatchCommand::View(id, None)).await {
        Ok(BatchReply::Batch(view)) => show_batch(
            state,
            session,
            *view,
            &Page::default(),
            Some((recipe, Failure::Batch(error))),
        ),
        _ => session.failure(state, error),
    }
}

/// Why a change to the recipe was not saved.
enum Failure {
    /// The service refused the revision.
    Batch(BatchError),
    /// A box of the structured form is wrong; the key names it.
    Rule(&'static str),
}

/// `POST /equipe/acervo/importar/{id}/regra`: one change through the structured form,
/// saved as a new revision of the same recipe the CLI reads.
/// Archive member choice and column mapping, posted as plain pairs because the
/// number of columns depends on the sheet.
async fn sheet(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    form: Result<Form<Vec<(String, String)>>, axum::extract::rejection::FormRejection>,
) -> Response {
    let Ok(Form(form)) = form else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    let field = |name| crate::import_sheets::field(&form, name).unwrap_or_default();
    if !tokens_match(&session.active.csrf, field("csrf")) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let Ok(revision) = field("revision").parse::<u64>() else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    let anchor = if field("action") == "archive" {
        "import-archive"
    } else {
        "import-columns"
    };
    save_change(&state, &session, id, revision, anchor, |view, recipe| {
        crate::import_sheets::apply(recipe, view.archive.as_ref(), view.table.as_ref(), &form)
    })
    .await
}

async fn rule(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    form: Result<Form<RuleForm>, axum::extract::rejection::FormRejection>,
) -> Response {
    let Ok(Form(form)) = form else {
        return session.error(&state, StatusCode::BAD_REQUEST, "import-invalid", None);
    };
    if !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let revision = form.revision;
    save_change(
        &state,
        &session,
        id,
        revision,
        "import-rules",
        |_, recipe| crate::import_rules::apply(recipe, &form),
    )
    .await
}

/// Applies one form change to the current recipe and saves it as the next
/// revision; a refused change re-renders the batch with its message.
async fn save_change(
    state: &AppState,
    session: &ImportSession,
    id: String,
    revision: u64,
    anchor: &str,
    apply: impl FnOnce(&BatchView, &mut Recipe) -> Result<(), &'static str>,
) -> Response {
    let view = match session.run(BatchCommand::View(id.clone(), None)).await {
        Ok(BatchReply::Batch(view)) => view,
        Ok(_) => {
            return session.error(
                state,
                StatusCode::SERVICE_UNAVAILABLE,
                "import-unavailable",
                None,
            );
        }
        Err(error) => return session.failure(state, error),
    };
    let mut recipe = view.recipe.clone();
    if let Err(key) = apply(&view, &mut recipe) {
        let text = serde_json::to_string_pretty(&view.recipe).unwrap_or_default();
        return show_batch(
            state,
            session,
            *view,
            &Page::default(),
            Some((text, Failure::Rule(key))),
        );
    }
    let text = serde_json::to_string_pretty(&recipe).unwrap_or_default();
    let command = BatchCommand::Edit(id.clone(), revision, recipe, FormatChoice::Keep);
    match session.run(command).await {
        Ok(BatchReply::Batch(view)) => {
            Redirect::to(&format!("{ROOT}/{}#{anchor}", view.batch.id)).into_response()
        }
        Ok(_) => session.error(
            state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
        Err(error) => edit_failure(state, session, id, text, error).await,
    }
}

fn draft_format(batch: &BatchSummary) -> &'static str {
    match batch.selected {
        Some(ImportFormat::Iso2709) => "iso",
        Some(ImportFormat::MarcXml) => "xml",
        Some(ImportFormat::MarcText) => "mrk",
        Some(ImportFormat::Delimited) => "table",
        Some(ImportFormat::KohaSqlDump) => "sql",
        Some(ImportFormat::Archive) => "archive",
        _ if batch.format == "Archive" => "archive",
        _ if batch.format == "Delimited" => "table",
        _ if batch.format == "KohaSqlDump" => "sql",
        _ => "auto",
    }
}

fn show_batch(
    state: &AppState,
    session: &ImportSession,
    view: BatchView,
    page: &Page,
    failed: Option<(String, Failure)>,
) -> Response {
    let t = session.translations(state);
    let BatchView {
        batch,
        recipe,
        preview,
        archive,
        table,
        sources,
        interrupted: far,
    } = view;
    // A source set has its own page; here it is a change that does not fit one.
    if sources.is_some() {
        return match failed {
            Some((_, Failure::Batch(error))) => session.failure(state, error),
            Some((_, Failure::Rule(key))) => {
                session.error(state, StatusCode::UNPROCESSABLE_ENTITY, key, None)
            }
            None => session.error(state, StatusCode::NOT_FOUND, "import-missing", None),
        };
    }
    let editable = matches!(batch.state, BatchState::Review | BatchState::Ready);
    let ready = batch.state == BatchState::Ready
        && preview
            .as_ref()
            .is_some_and(|preview| preview.report.issues.is_empty());
    let interrupted = batch.state == BatchState::Confirming;
    let biblivre = preview.as_ref().and_then(|p| biblivre_form(p, &recipe));
    let preview = preview.map(|preview| {
        let already = preview
            .already
            .map(|import| crate::past_imports::same_file(state, t, &import));
        preview_page(t, &batch.id, page, (&preview, already), &recipe)
    });
    let revision = batch.revision;
    let format = draft_format(&batch);
    let archive_members = source_sets::member_choices(
        archive.as_ref(),
        editable && session.can_inventory_sources(),
    );
    let archive = archive
        .as_ref()
        .map(|inventory| archive_choices(t, inventory, recipe.archive.as_ref()));
    let columns = table.as_ref().and_then(crate::import_sheets::columns_view);
    let link = batch_link(state, t, batch);
    // MARC edit rules apply only when no spreadsheet is selected.
    let rules = (table.is_none() && recipe.table.is_none() && format != "table")
        .then(|| crate::import_rules::rules(&recipe));
    let origin = recipe.origin.clone().unwrap_or_default();
    let local_notes = match recipe.local_note_visibility {
        None => "default",
        Some(elzevir_app::catalog::NoteVisibility::Staff) => "staff",
        Some(elzevir_app::catalog::NoteVisibility::Public) => "public",
    };
    let matching = crate::import_rules::matching_view(recipe.matching);
    let excluded = recipe.exclude.iter().copied().collect();
    let (recipe, status, notice, detail) = if let Some((recipe, failure)) = failed {
        let (status, key, detail) = match failure {
            Failure::Batch(error) => error_view(t, error),
            Failure::Rule(key) => (StatusCode::UNPROCESSABLE_ENTITY, key, None),
        };
        (recipe, status, Some(key), detail)
    } else {
        let Ok(recipe) = serde_json::to_string_pretty(&recipe) else {
            return session.error(
                state,
                StatusCode::SERVICE_UNAVAILABLE,
                "import-unavailable",
                None,
            );
        };
        (recipe, StatusCode::OK, None, None)
    };
    session.page(
        state,
        ImportView::Draft(Box::new(ImportDraft {
            link,
            revision,
            recipe,
            format,
            editable,
            ready,
            interrupted,
            stopped: far.map(|far| stopped_view(t, far)),
            preview,
            archive,
            archive_members,
            columns,
            rules,
            matching,
            local_notes,
            biblivre,
            origin,
            excluded,
        })),
        status,
        notice,
        detail,
    )
}

/// How far a confirmation that stopped midway went, and what comes next.
fn stopped_view(t: &I18n, far: InterruptedBatch) -> ImportStopped {
    let numbers = [("entered", far.entered), ("of", far.of)];
    ImportStopped {
        text: t.get_numbers(
            if far.import.is_some() {
                "import-stopped-partly"
            } else {
                "import-stopped-empty"
            },
            &numbers,
        ),
        undo: far.import.map(|import| {
            let number = import.0.to_string();
            (
                t.get_with("import-stopped-undo", "number", &number),
                format!("{}/{number}", crate::past_imports::PATH),
            )
        }),
    }
}

/// One choice per plain member and per worksheet of a workbook, in inventory order.
fn biblivre_form(
    preview: &BatchPreview,
    recipe: &Recipe,
) -> Option<elzevir_web_templates::BiblivreForm> {
    use elzevir_app::import::biblivre::DateUse;
    let profile = recipe.biblivre.as_ref();
    if profile.is_none()
        && !preview
            .rendered
            .source
            .iter()
            .any(|s| s.before.lines().any(|l| l.starts_with("949  ")))
    {
        return None;
    }
    let codes = preview.codes.as_ref()?;
    Some(elzevir_web_templates::BiblivreForm {
        branches: codes
            .branches
            .iter()
            .map(|b| (b.id.0, b.name.clone()))
            .collect(),
        policies: codes
            .policies
            .iter()
            .map(|p| (p.id.0, p.name.clone()))
            .collect(),
        selected: profile.map_or((0, 0, 0), |p| {
            (p.home_branch.0, p.holding_branch.0, p.policy.0)
        }),
        date: match profile.map(|p| p.date) {
            Some(DateUse::Acquisition) => "acquisition",
            Some(DateUse::SourceOnly) => "source_only",
            None => "",
        },
    })
}

fn archive_choices(
    t: &I18n,
    inventory: &Inventory,
    selected: Option<&Selection>,
) -> Vec<ImportChoice> {
    let mut choices = Vec::new();
    for (index, entry) in inventory.entries.iter().enumerate() {
        let path = entry.member.join(" / ");
        let kind = archive_kind(t, entry.kind);
        let chosen = |sheet: Option<&String>| {
            selected.is_some_and(|selected| {
                selected.member == entry.member && selected.sheet.as_ref() == sheet
            })
        };
        if entry.sheets.is_empty() {
            choices.push(ImportChoice {
                value: index.to_string(),
                label: format!("{path} ({kind})"),
                selected: chosen(None),
            });
        }
        for (position, sheet) in entry.sheets.iter().enumerate() {
            let label = if path.is_empty() {
                format!("{sheet} ({kind})")
            } else {
                format!("{path} › {sheet} ({kind})")
            };
            choices.push(ImportChoice {
                value: format!("{index}/{position}"),
                label,
                selected: chosen(Some(sheet)),
            });
        }
    }
    choices
}

fn archive_kind(t: &I18n, kind: Kind) -> String {
    match kind {
        Kind::Xlsx => String::from("XLSX"),
        Kind::Ods => String::from("ODS"),
        Kind::File(format) => t.get(match format {
            ImportFormat::Iso2709 => "import-iso",
            ImportFormat::MarcXml => "import-xml",
            ImportFormat::MarcText => "import-mrk",
            ImportFormat::Delimited => "import-table",
            ImportFormat::KohaSqlDump => "import-sql",
            _ => "import-unknown",
        }),
    }
}

/// The day the daily removal deletes a batch, in the library's time zone, as the
/// language writes it.
pub(super) fn removal_notice(
    state: &AppState,
    t: &I18n,
    removal: Option<jiff::Timestamp>,
) -> Option<String> {
    removal.map(|at| {
        let day = at.to_zoned(state.inner.config.time_zone.clone()).date();
        t.get_with("import-removal", "date", &crate::patrons::shown(t, day))
    })
}

fn batch_link(state: &AppState, t: &I18n, batch: BatchSummary) -> ImportBatchLink {
    let format = match batch.format.as_str() {
        "Iso2709" => "import-iso",
        "MarcXml" => "import-xml",
        "MarcText" => "import-mrk",
        "Delimited" => "import-table",
        "KohaSqlDump" => "import-sql",
        "Archive" => "import-archive",
        "SourceSet" => "import-source-set",
        _ => "import-unknown",
    };
    let label = match batch.state {
        BatchState::Preparing => "import-preparing",
        BatchState::Review => "import-review",
        BatchState::Ready => "import-ready",
        BatchState::Confirming => "import-interrupted",
        BatchState::Closed => "import-closed",
    };
    let unfinished = unfinished_import(t, &batch);
    // What was written says more than that the set waits for a review.
    let stands = match &unfinished {
        Some(unfinished) => unfinished.text.clone(),
        None => t.get(label),
    };
    ImportBatchLink {
        removal: removal_notice(state, t, batch.removal),
        id: batch.id,
        label: format!("{} · {stands}", t.get(format)),
        unfinished,
    }
}

/// How far an import of everything that did not end went, and where it goes on
/// (docs/specs/catalog/import-recipe.md, "Confirming everything at once", item 8a).
fn unfinished_import(t: &I18n, batch: &BatchSummary) -> Option<UnfinishedImport> {
    let (done, of) = batch.unfinished?;
    Some(UnfinishedImport {
        text: written_of(t, done, of),
        url: recipe_whole::address(&batch.id),
    })
}

/// "1024 of 5000 titles written."
pub(crate) fn written_of(t: &I18n, done: u64, of: u64) -> String {
    t.get_numbers("past-import-written-of", &[("done", done), ("of", of)])
}

/// Where an import of everything goes on, for who confirmed it, while the server still has
/// its staged set.
pub(crate) async fn go_on_url(
    state: &AppState,
    session: &ActiveSession,
    staged: &str,
) -> Option<String> {
    let imports = state.imports.clone()?;
    let listed = imports
        .run_as(session.identity.clone(), BatchCommand::List)
        .await;
    match listed {
        Ok(BatchReply::List(listed)) => listed
            .iter()
            .any(|batch| batch.id == staged)
            .then(|| recipe_whole::address(staged)),
        _ => None,
    }
}

fn preview_page(
    t: &I18n,
    id: &str,
    page: &Page,
    (preview, already): (&BatchPreview, Option<(String, String, String)>),
    recipe: &Recipe,
) -> ImportPreview {
    let matching = recipe.matching;
    let BatchPreview {
        rendered, report, ..
    } = preview;
    let from = page.from.unwrap_or(0);
    let evidence = match report.detection.evidence {
        Evidence::IsoLeader => "import-evidence-iso",
        Evidence::MarcXmlNamespace => "import-evidence-xml",
        Evidence::MarcTextLeader => "import-evidence-mrk",
        Evidence::DelimitedRows => "import-evidence-table",
        Evidence::KohaCatalogTables => "import-evidence-sql",
        Evidence::WorkbookSheet => "import-evidence-workbook",
        Evidence::EmptyInput => "import-evidence-empty",
        _ => "import-evidence-unknown",
    };
    let diagnose = |issue: &elzevir_app::import::preview::PreviewIssue| {
        let index = rendered.selected_index(issue.index).unwrap_or_default();
        // One that cannot be read is in no page of records to go to.
        let url = (!matches!(issue.kind, IssueKind::Unreadable(_))).then(|| {
            format!(
                "{ROOT}/{id}?from={index}&problems={}#record-{}",
                page.problems,
                issue.index + 1
            )
        });
        let where_ = location(
            t,
            issue.index + 1,
            issue.offset,
            issue.item.map(|item| item + 1),
        );
        let detail = matches!(
            issue.kind,
            IssueKind::Unreadable(_)
                | IssueKind::InvalidRecord
                | IssueKind::InvalidDescription
                | IssueKind::ItemRegistry
        )
        .then(|| issue.reason.clone());
        (
            url,
            format!("{where_} · {}", problem(t, issue.kind)),
            detail,
        )
    };
    let diagnostics = report
        .issues
        .iter()
        .skip(page.problems)
        .take(DIAGNOSTICS_PER_PAGE)
        .map(diagnose)
        .collect();
    let record_pages = pages(from, MAX_PREVIEW_RECORDS as u64, report.read, |from| {
        format!(
            "{ROOT}/{id}?from={from}&problems={}#import-preview",
            page.problems
        )
    });
    let diagnostic_pages = pages(
        page.problems as u64,
        DIAGNOSTICS_PER_PAGE as u64,
        report.issues.len() as u64,
        |problems| format!("{ROOT}/{id}?from={from}&problems={problems}#import-diagnostics"),
    );
    ImportPreview {
        counts: t.get_numbers(
            "import-summary",
            &[
                ("read", rendered.read),
                ("excluded", rendered.excluded),
                ("changed", rendered.changed),
                ("items", report.items),
                ("matches", report.matches.len() as u64),
                (
                    "replacements",
                    if matching.is_some_and(|rules| rules.on_match == OnMatch::Replace) {
                        report.matches.len() as u64
                    } else {
                        0
                    },
                ),
            ],
        ),
        evidence: t.get(evidence),
        replace_items: matching.is_some_and(|rules| rules.items == ItemAction::Replace),
        records: record_samples(t, preview),
        diagnostics,
        record_pages,
        diagnostic_pages,
        left: left_view(t, &report.left, |index| (index + 1).to_string()),
        unreadable: unreadable_view(t, rendered, recipe),
        uncompared: (report.uncompared > 0)
            .then(|| t.get_numbers("import-uncompared", &[("records", report.uncompared)])),
        accents: accents_view(t, rendered, recipe),
        already,
    }
}

/// The records that cannot be read: how many, and, once they are left out, which.
fn unreadable_view(t: &I18n, rendered: &RenderReport, recipe: &Recipe) -> Option<ImportUnreadable> {
    let found = &rendered.unreadable;
    if found.is_empty() && !recipe.leave_out_unreadable {
        return None;
    }
    let left_out = recipe.leave_out_unreadable;
    let number = [("records", found.len() as u64)];
    let shown = if left_out { DIAGNOSTICS_PER_PAGE } else { 0 };
    Some(ImportUnreadable {
        text: t.get_numbers(
            if left_out {
                "import-unreadable-left-out"
            } else {
                "import-unreadable-found"
            },
            &number,
        ),
        left_out,
        records: found
            .iter()
            .take(shown)
            .map(|failed| {
                let why = Defect::of(&failed.failure).map_or("import-problem-record", defect_key);
                format!(
                    "{} · {}",
                    location(t, failed.index + 1, failed.offset, None),
                    t.get(why)
                )
            })
            .collect(),
        more: left_out && found.len() > shown,
    })
}

/// The character set of an ISO 2709 file: what was found in it, the choice, and the warning
/// that it was read wrong.
fn accents_view(t: &I18n, rendered: &RenderReport, recipe: &Recipe) -> Option<ImportAccents> {
    if rendered.detection.format != ImportFormat::Iso2709 {
        return None;
    }
    let found = &rendered.accents;
    let warning = found.sample.as_ref().map(|(record, word)| {
        t.get_texts(
            "import-accents-warning",
            &[
                ("records", &found.unusual.to_string()),
                ("record", &record.to_string()),
                ("word", word),
            ],
        )
    });
    Some(ImportAccents {
        text: t.get_numbers(
            "import-accents-found",
            &[
                ("utf8", found.utf8),
                ("marc8", found.marc8),
                ("latin1", found.latin1),
            ],
        ),
        warning,
        chosen: match recipe.charset {
            None => "auto",
            Some(FileCharset::Utf8) => "utf8",
            Some(FileCharset::Marc8) => "marc8",
            Some(FileCharset::Latin1) => "latin1",
        },
    })
}

fn record_samples(t: &I18n, preview: &BatchPreview) -> Vec<ImportSample> {
    let BatchPreview {
        rendered,
        report,
        codes,
        found,
        ..
    } = preview;
    rendered
        .source
        .iter()
        .map(|entry| {
            let index = entry.record - 1;
            let sample = report.samples.iter().find(|sample| sample.index == index);
            let blocks = sample.map(|sample| record_blocks(t, &sample.record, codes.as_ref()));
            let candidate = report
                .matches
                .iter()
                .find(|(source, _)| *source == index)
                .map(|(_, id)| {
                    let arriving = sample.map(|sample| &*sample.record);
                    matched(t, id.0, found.get(&id.0), arriving)
                });
            ImportSample {
                record: entry.record,
                blocks,
                candidate,
                scope: report
                    .scopes
                    .iter()
                    .find(|(i, _)| *i == index)
                    .map(|(_, scope)| scope.to_string()),
                before: entry.before.clone(),
                after: entry.after.clone(),
            }
        })
        .collect()
}

/// The stored record that one of the file matches, beside what arrives: two volumes of a set
/// can have the number of the set in common (record-matching.md, item 8a).
fn matched(
    t: &I18n,
    id: i64,
    found: Option<&MatchedRecord>,
    arriving: Option<&NewRecord>,
) -> ImportMatch {
    let Some(found) = found else {
        return ImportMatch {
            title: id.to_string(),
            url: None,
            differs: None,
        };
    };
    let title = match &found.date {
        Some(date) => format!("{}, {date}", found.title),
        None => found.title.clone(),
    };
    let differs = arriving.is_some_and(|arriving| {
        let instance = &arriving.instance;
        let title = whole_title(&instance.description.statements);
        sort_key(title.as_deref().unwrap_or(&instance.title)) != sort_key(&found.title)
    });
    ImportMatch {
        title,
        url: Some(crate::editing::family_page(found.family)),
        differs: differs.then(|| t.get("import-candidate-differs")),
    }
}

/// The Work, Instance and Item blocks of a prepared record, with the same markup as
/// the focused block of the catalog (listagem.md, items 42 to 45), so the cataloguer
/// sees the record as it will be catalogued (UI spec §21.1, step 4).
fn record_blocks(t: &I18n, record: &NewRecord, codes: Option<&CodeLists>) -> RecordBlocks {
    let fields = |group| {
        render_fragment(&RecordFields {
            t,
            groups: vec![group],
            items: Vec::new(),
        })
    };
    let items = codes.map_or_else(Vec::new, |codes| {
        record
            .items
            .entries()
            .map(|item| match item {
                RecordItem::Marc(item) => item_fields(item, codes),
                RecordItem::Native(item) => native_item_fields(item, codes),
            })
            .collect()
    });
    RecordBlocks {
        work: fields(work_group(t, record, &[])),
        instance: fields(instance_group(t, record)),
        items: (!items.is_empty()).then(|| {
            render_fragment(&RecordFields {
                t,
                groups: Vec::new(),
                items,
            })
        }),
        item_count: record.items.len(),
    }
}

/// Renders a fragment that the page embeds as markup. Askama escapes every value inside
/// it; a failed render shows an empty block rather than the raw record.
fn render_fragment(fragment: &impl Template) -> String {
    fragment.render().unwrap_or_default()
}

fn pages(
    start: u64,
    step: u64,
    total: u64,
    url: impl Fn(u64) -> String,
) -> (Option<String>, Option<String>) {
    (
        (start > 0).then(|| url(start.saturating_sub(step))),
        (start.saturating_add(step) < total).then(|| url(start + step)),
    )
}

fn problem(t: &I18n, kind: IssueKind) -> String {
    t.get(match kind {
        IssueKind::Unreadable(defect) => defect_key(defect),
        IssueKind::InvalidRecord => "import-problem-record",
        IssueKind::InvalidDescription => "import-problem-description",
        IssueKind::UnknownBranch => "import-problem-branch",
        IssueKind::UnknownItemType => "import-problem-item-type",
        IssueKind::ItemRegistry => "import-problem-registry",
        IssueKind::MissingBarcode => "import-problem-missing-barcode",
        IssueKind::RepeatedBarcode => "import-problem-repeated-barcode",
        IssueKind::UsedBarcode => "import-problem-used-barcode",
        IssueKind::BatchMatch(index) => {
            return t.get_numbers("import-problem-match", &[("record", index + 1)]);
        }
    })
}

/// What is wrong with a record that cannot be read, in words of who has the file.
const fn defect_key(defect: Defect) -> &'static str {
    match defect {
        Defect::Length => "import-defect-length",
        Defect::Cut => "import-defect-cut",
        Defect::TooLarge => "import-defect-size",
        Defect::Characters => "import-defect-characters",
        Defect::Charset => "import-defect-charset",
        Defect::Authority => "import-defect-authority",
        Defect::Structure => "import-defect-structure",
    }
}

fn location(t: &I18n, record: u64, byte: u64, item: Option<usize>) -> String {
    if let Some(item) = item {
        t.get_numbers(
            "import-diagnostic-item",
            &[("record", record), ("byte", byte), ("item", item as u64)],
        )
    } else {
        t.get_numbers(
            "import-diagnostic-record",
            &[("record", record), ("byte", byte)],
        )
    }
}

async fn result(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Query(page): Query<Page>,
) -> Response {
    let Some(result) = session.imports.receipt(session.active.identity.id, &id) else {
        return session.error(&state, StatusCode::NOT_FOUND, "import-missing", None);
    };
    if page.download {
        return (
            [(header::CONTENT_DISPOSITION, "attachment; filename=\"elzevir-import.json\"")],
            Json(serde_json::json!({
                "receipt": result.receipt, "refusals": result.refusals, "removed": result.error.is_none(),
                "import": result.import, "left": left_json(&result.left),
            })),
        ).into_response();
    }
    let t = session.translations(&state);
    let counts = result.receipt.as_ref().map_or_else(Vec::new, |receipt| {
        vec![
            ("import-read", receipt.read),
            ("import-prepared", receipt.prepared),
            ("import-excluded", receipt.excluded),
            ("import-unreadable", receipt.unreadable as u64),
            ("import-not-compared", receipt.uncompared),
            ("import-stored", receipt.stored),
            ("import-matched", receipt.matched as u64),
            ("import-replaced", receipt.replaced),
            ("import-skipped", receipt.skipped),
            ("import-failed", receipt.failed as u64),
            ("import-items-stored", receipt.items_stored),
            ("import-items-replaced", receipt.items_replaced),
            ("import-items-refused", receipt.items_refused as u64),
        ]
    });
    let refusals = result
        .refusals
        .iter()
        .take(DIAGNOSTICS_PER_PAGE)
        .map(|refusal| match &refusal.detail {
            Some(detail) => format!(
                "{} · {detail}",
                location(t, refusal.record, refusal.offset, None)
            ),
            None => location(t, refusal.record, refusal.offset, refusal.item),
        })
        .collect();
    let page = ImportReceipt {
        import: result.import.map(|import| {
            let number = import.0.to_string();
            let said = t.get_with("import-numbered", "number", &number);
            (said, format!("{}/{number}", crate::past_imports::PATH))
        }),
        download: format!("{ROOT}/{id}/resultado?download=true"),
        counts,
        refusals,
        more: result.refusals.len() > DIAGNOSTICS_PER_PAGE,
        removed: result.error.is_none(),
        left: left_view(t, &result.left, |index| (index + 1).to_string()),
    };
    let notice = result.error.is_some().then_some("import-incomplete");
    session.page(
        &state,
        ImportView::Result(page),
        StatusCode::OK,
        notice,
        None,
    )
}

async fn model(
    State(state): State<AppState>,
    session: ImportSession,
    Path(format): Path<String>,
) -> Response {
    use elzevir_app::import::table::{Delimiter, write_model_header};
    let (delimiter, content_type, file) = match format.as_str() {
        "csv" => (
            Delimiter::Comma,
            "text/csv; charset=utf-8",
            "attachment; filename=\"elzevir-model.csv\"",
        ),
        "tsv" => (
            Delimiter::Tab,
            "text/tab-separated-values; charset=utf-8",
            "attachment; filename=\"elzevir-model.tsv\"",
        ),
        _ => return session.error(&state, StatusCode::NOT_FOUND, "import-missing", None),
    };
    let mut output = Vec::new();
    if write_model_header(&mut output, delimiter).is_err() {
        return session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        );
    }
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CONTENT_DISPOSITION, file),
        ],
        output,
    )
        .into_response()
}
