// SPDX-License-Identifier: GPL-3.0-or-later
//! The documents of a basket, of an invoice, or of an agreement about electronic resources
//! (docs/specs/acquisitions/purchase-documents.md): the list, a new one, one taken out and
//! one saved. Koha: `acqui/invoice-files.pl`, for invoices alone.

use std::sync::Arc;

use axum::Router;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Form, Multipart, Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::baskets::BasketId;
use elzevir_app::invoices::InvoiceId;
use elzevir_app::online_collection::agreements::AgreementId;
use elzevir_app::purchase_files::{
    DocumentType, FileOwner, MAX_DOCUMENT_BYTES, MAX_DOCUMENTS, PurchaseFile, PurchaseFileId,
    PurchaseFileRefusal, PurchaseFiles, PurchaseFilesError, SentDocument,
};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_web_templates::{
    I18n, Notice, PurchaseFileRow, PurchaseFilesLink, StaffPurchaseFiles, url_encode,
};
use serde::Deserialize;

use crate::baskets::{basket_page, blocking};
use crate::circulation::now;
use crate::invoices::invoice_page;
use crate::online_collection::agreement_page;
use crate::opac::size_text;
use crate::patron_sheet::bytes;
use crate::patrons::moment_text;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

/// Most bytes of the form: the file, and room for the other fields and the marks between.
const MAX_FORM: usize = MAX_DOCUMENT_BYTES + 64 * 1024;

/// Most bytes of another field.
const MAX_FIELD: usize = 4 * 1024;

/// Most fields of the form.
const MAX_FIELDS: usize = 8;

type Answer<T> = Result<T, Box<Response>>;

/// The pages of this module.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/aquisicao/cestas/{id}/documentos",
            get(basket_list)
                .post(basket_attach)
                .layer(DefaultBodyLimit::max(MAX_FORM)),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/documentos/{file}",
            get(basket_download),
        )
        .route(
            "/equipe/aquisicao/cestas/{id}/documentos/{file}/apagar",
            post(basket_detach),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/documentos",
            get(invoice_list)
                .post(invoice_attach)
                .layer(DefaultBodyLimit::max(MAX_FORM)),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/documentos/{file}",
            get(invoice_download),
        )
        .route(
            "/equipe/aquisicao/notas-fiscais/{id}/documentos/{file}/apagar",
            post(invoice_detach),
        )
        .route(
            "/equipe/acervo-online/acordos/{agreement}/documentos",
            get(agreement_list)
                .post(agreement_attach)
                .layer(DefaultBodyLimit::max(MAX_FORM)),
        )
        .route(
            "/equipe/acervo-online/acordos/{agreement}/documentos/{file}",
            get(agreement_download),
        )
        .route(
            "/equipe/acervo-online/acordos/{agreement}/documentos/{file}/apagar",
            post(agreement_detach),
        )
}

impl AppState {
    /// Connects the documents of purchases
    /// (docs/specs/acquisitions/purchase-documents.md). Without them their pages answer
    /// 404.
    #[must_use]
    pub fn with_purchase_files(mut self, files: Arc<dyn PurchaseFiles>) -> Self {
        self.purchases.files = Some(files);
        self
    }
}

/// The page of `owner`.
fn page_of(owner: FileOwner) -> String {
    match owner {
        FileOwner::Basket(id) => basket_page(id),
        FileOwner::Invoice(id) => invoice_page(id),
        FileOwner::Agreement(id) => agreement_page(id),
    }
}

/// The link to the documents of `owner` on its page, with how many there are; none when
/// the library keeps no documents.
pub(crate) async fn link(state: &AppState, owner: FileOwner) -> Answer<Option<PurchaseFilesLink>> {
    let Some(files) = state.purchases.files.clone() else {
        return Ok(None);
    };
    let count = blocking(move || files.files(owner)).await?.len();
    Ok(Some(PurchaseFilesLink {
        href: format!("{}/documentos", page_of(owner)),
        text: state.inner.i18n.get_numbers(
            "purchase-files-link",
            &[("count", u64::try_from(count).unwrap_or(u64::MAX))],
        ),
    }))
}

/// What a request to the documents of one purchase works on. It exists only for a person
/// signed in who may open the purchase's own page (item 5).
struct Place {
    session: ActiveSession,
    files: Arc<dyn PurchaseFiles>,
    owner: FileOwner,
    /// The basket's name, the invoice's number, or the agreement's name.
    name: String,
    /// Whether the person may attach and take out (item 2).
    changes: bool,
}

async fn place(state: &AppState, headers: &HeaderMap, owner: FileOwner) -> Answer<Place> {
    let (session, name, changes) = match owner {
        FileOwner::Basket(id) => {
            let opened = crate::baskets::open(state, headers)?;
            let stored = crate::baskets::stored_basket(&opened, id).await?;
            let changes = crate::baskets::manages(&opened.session, &stored);
            (opened.session, stored.basket.name.clone(), changes)
        }
        FileOwner::Invoice(id) => {
            let opened = crate::invoices::open(state, headers)?;
            let invoices = Arc::clone(&opened.invoices);
            let Some(stored) = blocking(move || invoices.invoice(id)).await? else {
                return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
            };
            let changes = opened.session.identity.can(Permission::Invoices);
            (opened.session, stored.invoice.number, changes)
        }
        // Who sees the agreement changes it too (electronic-resources.md, item 3).
        FileOwner::Agreement(id) => {
            let (session, name) =
                crate::online_collection::opened_agreement(state, headers, id).await?;
            (session, name, true)
        }
    };
    let Some(files) = state.purchases.files.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Place {
        session,
        files,
        owner,
        name,
        changes,
    })
}

/// What the address says of the last change.
#[derive(Deserialize)]
struct Done {
    anexado: Option<String>,
    apagado: Option<String>,
}

fn row(state: &AppState, page: &str, file: PurchaseFile) -> PurchaseFileRow {
    let t = &state.inner.i18n;
    let added = jiff::Timestamp::from_second(file.added_at)
        .map(|at| {
            let zone = state.inner.config.time_zone.clone();
            moment_text(t, at.to_zoned(zone).datetime())
        })
        .unwrap_or_default();
    PurchaseFileRow {
        href: format!("{page}/documentos/{}", file.id.0),
        size: size_text(t, file.object.bytes),
        name: file.name,
        description: file.description,
        added,
        added_by: file.added_by.unwrap_or_default(),
    }
}

/// The page of the documents, with what the last change did; `description` is what was
/// typed, shown again after a refusal.
async fn list(
    state: &AppState,
    place: &Place,
    notice: Option<Notice>,
    description: String,
) -> Response {
    let t = &state.inner.i18n;
    let (files, owner) = (Arc::clone(&place.files), place.owner);
    let stored = match blocking(move || files.files(owner)).await {
        Ok(stored) => stored,
        Err(response) => return *response,
    };
    let page = page_of(owner);
    let refused = notice.as_ref().is_some_and(|notice| notice.refused);
    let back = match owner {
        FileOwner::Basket(_) => t.get_with("order-line-back", "basket", &place.name),
        FileOwner::Invoice(_) => t.get_with("purchase-files-back-invoice", "number", &place.name),
        FileOwner::Agreement(_) => place.name.clone(),
    };
    let mut response = render(&StaffPurchaseFiles {
        t,
        title: t.get(match owner {
            FileOwner::Basket(_) | FileOwner::Invoice(_) => "purchase-files-title",
            FileOwner::Agreement(_) => "online-agreement-files",
        }),
        csrf: &place.session.csrf,
        back,
        full: stored.len() >= MAX_DOCUMENTS,
        rows: stored
            .into_iter()
            .map(|file| row(state, &page, file))
            .collect(),
        action: format!("{page}/documentos"),
        page,
        notice,
        changes: place.changes,
        types: types(),
        description,
    });
    if refused && response.status() == StatusCode::OK {
        *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    }
    response
}

/// The ends of the names taken, as the file field's `accept` lists them.
fn types() -> String {
    DocumentType::ALL
        .iter()
        .map(|kind| format!(".{}", kind.extension))
        .collect::<Vec<_>>()
        .join(",")
}

async fn show(state: AppState, headers: HeaderMap, owner: FileOwner, done: Done) -> Response {
    let place = match place(&state, &headers, owner).await {
        Ok(place) => place,
        Err(response) => return *response,
    };
    let said = |key: &str| {
        Some(Notice {
            text: state.inner.i18n.get(key),
            refused: false,
        })
    };
    let notice = match (done.anexado, done.apagado) {
        (Some(_), _) => said("purchase-files-attached"),
        (None, Some(_)) => said("purchase-files-detached"),
        (None, None) => None,
    };
    list(&state, &place, notice, String::new()).await
}

/// The new document's form; `document` is `None` when the file is over the limit.
#[derive(Default)]
struct Sent {
    csrf: String,
    description: String,
    name: String,
    file: Vec<u8>,
}

/// Why the form was not read whole.
enum Unread {
    /// A part is over its limit, or the sending broke in the middle.
    TooLarge(Sent),
    /// It is not the form of the page.
    NotOurs,
}

async fn read(form: &mut Multipart) -> Result<Sent, Unread> {
    let mut sent = Sent::default();
    for _ in 0..MAX_FIELDS {
        let Ok(field) = form.next_field().await else {
            return Err(Unread::TooLarge(sent));
        };
        let Some(field) = field else {
            return Ok(sent);
        };
        let name = field.name().unwrap_or_default().to_owned();
        if name == "file" {
            field
                .file_name()
                .unwrap_or_default()
                .clone_into(&mut sent.name);
            match bytes(field, MAX_DOCUMENT_BYTES).await {
                Some(file) => sent.file = file,
                None => return Err(Unread::TooLarge(sent)),
            }
            continue;
        }
        let text = bytes(field, MAX_FIELD)
            .await
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or(Unread::NotOurs)?;
        match name.as_str() {
            "csrf" => sent.csrf = text,
            "descricao" => sent.description = text,
            _ => {}
        }
    }
    Err(Unread::NotOurs)
}

/// Why a change did not happen, in words; the answer that ends the request when it is not
/// for the page to say.
fn explained(t: &I18n, error: &PurchaseFilesError) -> Answer<Notice> {
    let key = match error {
        PurchaseFilesError::Refused(refusal) => refusal.message_key(),
        PurchaseFilesError::NoRoom => "purchase-files-error-no-room",
        PurchaseFilesError::Damaged => "purchase-files-error-damaged",
        PurchaseFilesError::Unavailable(_) => {
            return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
        }
    };
    Ok(Notice {
        text: t.get(key),
        refused: true,
    })
}

async fn attach(
    state: AppState,
    headers: HeaderMap,
    owner: FileOwner,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    // Who may not attach is answered before a byte of the file is kept in memory.
    let place = match place(&state, &headers, owner).await {
        Ok(place) if place.changes => place,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let (sent, too_large) = match read(&mut form).await {
        Ok(sent) => (sent, false),
        Err(Unread::TooLarge(sent)) => (sent, true),
        Err(Unread::NotOurs) => return StatusCode::BAD_REQUEST.into_response(),
    };
    if !tokens_match(&place.session.csrf, &sent.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let typed = sent.description.clone();
    let result = if too_large {
        Err(PurchaseFileRefusal::TooLarge.into())
    } else {
        let at = now(&state).timestamp().as_second();
        let actor = place.session.identity.id;
        let document = SentDocument {
            name: sent.name,
            description: sent.description,
            bytes: sent.file,
        };
        change(&place, move |files| {
            files.attach(actor, owner, document, at)
        })
        .await
    };
    match result {
        Ok(()) => Redirect::to(&format!("{}/documentos?anexado=1", page_of(owner))).into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(notice) => list(&state, &place, Some(notice), typed).await,
            Err(response) => *response,
        },
    }
}

/// Runs a change off the async thread.
async fn change<T: Send + 'static>(
    place: &Place,
    change: impl FnOnce(&dyn PurchaseFiles) -> Result<T, PurchaseFilesError> + Send + 'static,
) -> Result<T, PurchaseFilesError> {
    let files = Arc::clone(&place.files);
    tokio::task::spawn_blocking(move || change(files.as_ref()))
        .await
        .unwrap_or_else(|error| Err(PurchaseFilesError::Unavailable(error.to_string())))
}

/// The form that takes a document out.
#[derive(Deserialize)]
struct Detached {
    #[serde(default)]
    csrf: String,
}

async fn detach(
    state: AppState,
    headers: HeaderMap,
    owner: FileOwner,
    file: i64,
    form: Detached,
) -> Response {
    let place = match place(&state, &headers, owner).await {
        Ok(place) if place.changes => place,
        Ok(_) => return StatusCode::FORBIDDEN.into_response(),
        Err(response) => return *response,
    };
    if !tokens_match(&place.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let actor: StaffId = place.session.identity.id;
    let id = PurchaseFileId(file);
    match change(&place, move |files| files.detach(actor, owner, id)).await {
        Ok(()) => Redirect::to(&format!("{}/documentos?apagado=1", page_of(owner))).into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(notice) => list(&state, &place, Some(notice), String::new()).await,
            Err(response) => *response,
        },
    }
}

/// Sends a document to be saved, never shown: the browser is told no type it could run, not
/// to guess one, and to keep no copy (item 5).
async fn download(state: AppState, headers: HeaderMap, owner: FileOwner, file: i64) -> Response {
    let place = match place(&state, &headers, owner).await {
        Ok(place) => place,
        Err(response) => return *response,
    };
    let id = PurchaseFileId(file);
    match change(&place, move |files| files.open(owner, id)).await {
        Ok((file, bytes)) => (
            [
                (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename*=UTF-8''{}", url_encode(&file.name)),
                ),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_owned()),
                (
                    header::CONTENT_SECURITY_POLICY,
                    "sandbox; default-src 'none'".to_owned(),
                ),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ],
            bytes,
        )
            .into_response(),
        Err(PurchaseFilesError::Refused(_)) => StatusCode::NOT_FOUND.into_response(),
        Err(error) => match explained(&state.inner.i18n, &error) {
            Ok(notice) => list(&state, &place, Some(notice), String::new()).await,
            Err(response) => *response,
        },
    }
}

async fn basket_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    show(state, headers, FileOwner::Basket(BasketId(id)), done).await
}

async fn invoice_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    show(state, headers, FileOwner::Invoice(InvoiceId(id)), done).await
}

async fn basket_attach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    attach(state, headers, FileOwner::Basket(BasketId(id)), form).await
}

async fn invoice_attach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    attach(state, headers, FileOwner::Invoice(InvoiceId(id)), form).await
}

async fn basket_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
) -> Response {
    download(state, headers, FileOwner::Basket(BasketId(id)), file).await
}

async fn invoice_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
) -> Response {
    download(state, headers, FileOwner::Invoice(InvoiceId(id)), file).await
}

async fn basket_detach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
    Form(form): Form<Detached>,
) -> Response {
    detach(state, headers, FileOwner::Basket(BasketId(id)), file, form).await
}

async fn invoice_detach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
    Form(form): Form<Detached>,
) -> Response {
    detach(
        state,
        headers,
        FileOwner::Invoice(InvoiceId(id)),
        file,
        form,
    )
    .await
}

async fn agreement_list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(done): Query<Done>,
) -> Response {
    show(state, headers, FileOwner::Agreement(AgreementId(id)), done).await
}

async fn agreement_attach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    attach(state, headers, FileOwner::Agreement(AgreementId(id)), form).await
}

async fn agreement_download(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
) -> Response {
    download(state, headers, FileOwner::Agreement(AgreementId(id)), file).await
}

async fn agreement_detach(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, file)): Path<(i64, i64)>,
    Form(form): Form<Detached>,
) -> Response {
    detach(
        state,
        headers,
        FileOwner::Agreement(AgreementId(id)),
        file,
        form,
    )
    .await
}
