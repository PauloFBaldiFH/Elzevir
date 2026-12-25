// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list of barcodes or Item numbers, read against the catalog
//! into a report (docs/specs/catalog/item-batches.md, items 1 to 6).

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::batch::selection;
use elzevir_app::catalog::CodeLists;
use elzevir_app::item_list::{
    ItemList, ListKind, ListLine, ListRefusal, MAX_LIST_BYTES, may_change_lists, selection_list,
};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{
    I18n, ItemBatchChange, ItemBatchDelete, ItemBatchReport, ItemBatchResult, ItemBatchRow,
    StaffItemBatches,
};

use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::items_found::BatchUnread;
use crate::opac::status_key;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Largest body the reading takes: the box and the file, each up to the list's limit,
/// with room for the other fields.
pub(crate) const MAX_READING_BODY: usize = 2 * MAX_LIST_BYTES + 64 * 1024;

/// The routes of the screen.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/exemplares/lote", get(form))
        .route(
            "/equipe/acervo/exemplares/codigos",
            get(crate::item_copies::free),
        )
        .route(
            "/equipe/acervo/exemplares/lote/leitura",
            post(read).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/lote/alteracao",
            post(crate::item_batch_change::change).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/lote/conferencia",
            post(crate::items::audit).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
        .route(
            "/equipe/acervo/exemplares/lote/exclusao",
            post(crate::item_batch_delete::delete).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
}

/// A staff member who may change Items (items 1 and 40) or delete them (item 22),
/// or the answer to give.
pub(crate) fn session_of(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !may_change_lists(&session.identity.permissions)
        && !session.identity.can(Permission::DeleteItems)
    {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(session)
}

/// `GET /equipe/acervo/exemplares/lote[?head=…]`: the empty list, or the Items of the
/// families selected in the listing, read into their report (item 1). Reading changes
/// nothing (item 6), so the listing reaches it with a link.
async fn form(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(pairs): Query<Vec<(String, String)>>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let heads = selection(
        pairs
            .iter()
            .filter(|(name, _)| name == "head")
            .map(|(_, value)| value.as_str()),
    );
    let mut posted = Posted {
        csrf: String::new(),
        kind: ListKind::Barcodes,
        list: String::new(),
    };
    if heads.is_empty() {
        // The Items picked in the list of Items, or a whole search of it
        // (docs/specs/catalog/items-as-a-list.md, items 10 and 11).
        match crate::items_found::batch(&state, pairs).await {
            Some(Ok((kind, list))) => (posted.kind, posted.list) = (kind, list),
            Some(Err(BatchUnread::Refused(refusal))) => {
                let text = refusal_text(&state.inner.i18n, refusal);
                return refused_page(&state, &session, &posted, text);
            }
            Some(Err(BatchUnread::Unavailable)) => {
                return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
            }
            None => return page(&state, &session, &posted, Shown::default(), StatusCode::OK),
        }
        return shown_list(&state, &session, &posted).await;
    }
    let listing = Arc::clone(&state.inner.staff_ports.listing);
    let read = tokio::task::spawn_blocking(move || selection_list(&*listing, &heads)).await;
    let Ok(Ok((kind, list))) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    posted.kind = kind;
    posted.list = list;
    shown_list(&state, &session, &posted).await
}

/// The fields of a reading.
pub(crate) struct Posted {
    pub(crate) csrf: String,
    pub(crate) kind: ListKind,
    /// The box, or the file when one was sent.
    pub(crate) list: String,
}

/// Why a reading cannot be read, before the list is.
pub(crate) enum Unread {
    /// The body is not a form this page sends.
    Malformed,
    /// The box or the file is past [`MAX_LIST_BYTES`].
    TooBig,
    /// The file is not UTF-8.
    Encoding,
}

/// The fields of a reading (items 2 and 3). A file, when one is sent, takes the place of
/// the box, and becomes the box's text so a correction reads it again.
pub(crate) async fn posted(form: &mut Multipart) -> Result<Posted, Unread> {
    let mut csrf = String::new();
    let mut kind = ListKind::Barcodes;
    let mut list = String::new();
    let mut file: Option<Vec<u8>> = None;
    loop {
        let field = match form.next_field().await {
            Ok(Some(field)) => field,
            Ok(None) => break,
            // A body past the route's limit ends here.
            Err(_) => return Err(Unread::TooBig),
        };
        let name = field.name().unwrap_or_default().to_owned();
        let limit = match name.as_str() {
            "csrf" | "kind" => MAX_TOKEN_FIELD,
            "list" | "file" => MAX_LIST_BYTES,
            _ => continue,
        };
        let Some(read) = bytes(field, limit).await else {
            return Err(if limit == MAX_TOKEN_FIELD {
                Unread::Malformed
            } else {
                Unread::TooBig
            });
        };
        match name.as_str() {
            "csrf" => csrf = String::from_utf8(read).map_err(|_| Unread::Malformed)?,
            "kind" if read == b"numbers" => kind = ListKind::ItemNumbers,
            "list" => list = String::from_utf8(read).map_err(|_| Unread::Malformed)?,
            // A form with no file chosen sends the field empty.
            "file" if !read.is_empty() => file = Some(read),
            _ => {}
        }
    }
    if let Some(file) = file {
        list = String::from_utf8(file).map_err(|_| Unread::Encoding)?;
    }
    Ok(Posted { csrf, kind, list })
}

/// `POST /equipe/acervo/exemplares/lote/leitura`: the list and its report (items 2 to 6).
async fn read(
    State(state): State<AppState>,
    headers: HeaderMap,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let t = &state.inner.i18n;
    let posted = match posted(&mut form).await {
        Ok(posted) => posted,
        Err(Unread::Malformed) => return StatusCode::BAD_REQUEST.into_response(),
        Err(unread) => {
            // The token is unread, so nothing is shown but the refusal.
            let key = match unread {
                Unread::Encoding => "item-batches-error-encoding",
                Unread::TooBig | Unread::Malformed => "item-batches-error-too-big",
            };
            let empty = Posted {
                csrf: String::new(),
                kind: ListKind::Barcodes,
                list: String::new(),
            };
            return refused_page(&state, &session, &empty, t.get(key));
        }
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    shown_list(&state, &session, &posted).await
}

/// The list of `posted` with its report and the change form, or its refusal.
async fn shown_list(state: &AppState, session: &ActiveSession, posted: &Posted) -> Response {
    let t = &state.inner.i18n;
    let list = match ItemList::read(posted.kind, &posted.list) {
        Ok(list) => list,
        Err(refusal) => return refused_page(state, session, posted, refusal_text(t, refusal)),
    };
    let (lines, repeated, codes) = match lines_of(state, list).await {
        Ok(read) => read,
        Err(response) => return *response,
    };
    let (mut report, found) = report(t, &lines, repeated, &codes);
    if crate::label_batches::keeps_batches(state, session) {
        report.label_items = found.items.iter().map(|item| item.0).collect();
    }
    let change = if may_change_lists(&session.identity.permissions) {
        let fields = match crate::item_batch_change::fields_for(state, session).await {
            Ok(fields) => fields,
            Err(status) => return (status, "library choices unavailable").into_response(),
        };
        let statuses = crate::item_batch_change::status_names_for(state, session).await;
        crate::item_batch_change::form_of(t, &codes, &found, (statuses.as_deref(), fields), &[])
    } else {
        None
    };
    let shown = Shown {
        report: Some(report),
        change,
        deletion: crate::item_batch_delete::form_of(t, session, &found, false, false),
        ..Shown::default()
    };
    page(state, session, posted, shown, StatusCode::OK)
}

/// What the page shows under the list.
#[derive(Default)]
pub(crate) struct Shown {
    /// Why the list or the change was refused, in words.
    pub(crate) refused: Option<String>,
    /// The report of the list.
    pub(crate) report: Option<ItemBatchReport>,
    /// The change form.
    pub(crate) change: Option<ItemBatchChange>,
    /// What the change or the deletion did.
    pub(crate) result: Option<ItemBatchResult>,
    /// The deletion form (item 22).
    pub(crate) deletion: Option<ItemBatchDelete>,
}

/// The lines of `list` and the catalog's codes, or the answer when the catalog fails.
pub(crate) async fn lines_of(
    state: &AppState,
    list: ItemList,
) -> Result<(Vec<ListLine>, usize, CodeLists), Box<Response>> {
    let items = Arc::clone(&state.inner.staff_ports.items);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let lines = items.listed_items(&list)?;
        Ok::<_, elzevir_app::catalog::CatalogReadError>((lines, list.repeated, catalog.codes()?))
    })
    .await;
    match read {
        Ok(Ok(read)) => Ok(read),
        _ => Err(Box::new(
            (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response(),
        )),
    }
}

/// The words of a refused list.
pub(crate) fn refusal_text(t: &I18n, refusal: ListRefusal) -> String {
    match refusal {
        ListRefusal::TooMany { count, max } => t.get_numbers(
            "item-batches-error-too-many",
            &[("count", number(count)), ("max", number(max))],
        ),
        ListRefusal::NothingToChange => t.get("item-batches-error-nothing"),
        ListRefusal::FieldTwice(column)
        | ListRefusal::TooLong(column)
        | ListRefusal::BadNumber(column) => t.get_texts(
            "item-batches-error-field",
            &[("field", &t.get(&field_key(column.name())))],
        ),
        ListRefusal::NothingToAdd(column) => t.get_texts(
            "item-batches-error-no-text",
            &[("field", &t.get(&field_key(column.name())))],
        ),
        ListRefusal::NotForAccount(column) => t.get_texts(
            "item-batches-error-not-for-account",
            &[("field", &t.get(&field_key(column.name())))],
        ),
        ListRefusal::Empty => t.get("item-batches-error-empty"),
        ListRefusal::NoMoment => t.get("item-batches-error-no-moment"),
    }
}

pub(crate) fn number(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The report of the list (item 6): the Items found in its order, then the lines no
/// Item answers.
pub(crate) fn report(
    t: &I18n,
    lines: &[ListLine],
    repeated: usize,
    codes: &CodeLists,
) -> (ItemBatchReport, Found) {
    let mut rows = Vec::new();
    let mut items = Vec::new();
    let mut missing = Vec::new();
    for line in lines {
        match line {
            ListLine::Found { entry, item } => {
                items.push(item.item);
                let mut status = Vec::new();
                if !item.status.is_available() {
                    status.push(t.get(status_key(item.status)));
                }
                if item.on_loan {
                    status.push(t.get("item-batches-on-loan"));
                }
                if status.is_empty() {
                    status.push(t.get(status_key(item.status)));
                }
                rows.push(ItemBatchRow {
                    barcode: item.barcode.clone().unwrap_or_else(|| entry.clone()),
                    title: item.title.clone(),
                    call_number: item.call_number.clone().unwrap_or_default(),
                    branch: codes.branch(item.home_branch).to_owned(),
                    status: status.join(", "),
                    on_loan: item.on_loan,
                });
            }
            ListLine::NotFound(entry) => missing.push(entry.clone()),
        }
    }
    let found = Found {
        items,
        missing: missing.len(),
    };
    let report = ItemBatchReport {
        summary: t.get_numbers(
            "item-batches-summary",
            &[
                ("found", number(rows.len())),
                ("missing", number(missing.len())),
                ("repeated", number(repeated)),
            ],
        ),
        rows,
        missing,
        label_items: Vec::new(),
    };
    (report, found)
}

/// The Items a report found and how many lines it did not.
pub(crate) struct Found {
    /// The Items, in the list's order.
    pub(crate) items: Vec<ItemId>,
    /// Lines not found.
    pub(crate) missing: usize,
}

/// The message key of a field's label.
pub(crate) fn field_key(name: &str) -> String {
    format!("item-batches-field-{name}")
}

fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    posted: &Posted,
    text: String,
) -> Response {
    let shown = Shown {
        refused: Some(text),
        ..Shown::default()
    };
    page(
        state,
        session,
        posted,
        shown,
        StatusCode::UNPROCESSABLE_ENTITY,
    )
}

pub(crate) fn page(
    state: &AppState,
    session: &ActiveSession,
    posted: &Posted,
    shown: Shown,
    status: StatusCode,
) -> Response {
    let mut response = render(&StaffItemBatches {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        numbers: posted.kind == ListKind::ItemNumbers,
        list: posted.list.clone(),
        refused: shown.refused,
        report: shown.report,
        change: shown.change,
        result: shown.result,
        deletion: shown.deletion,
    });
    *response.status_mut() = status;
    response
}
