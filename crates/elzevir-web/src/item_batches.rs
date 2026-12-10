// SPDX-License-Identifier: GPL-3.0-or-later
//! The item batches screen: a list of barcodes or Item numbers, read against the catalog
//! into a report (docs/specs/catalog/item-batches.md, items 1 to 6).

use std::sync::Arc;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{Multipart, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use elzevir_app::catalog::CodeLists;
use elzevir_app::item_list::{ItemList, ListKind, ListLine, ListRefusal, MAX_LIST_BYTES};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{I18n, ItemBatchReport, ItemBatchRow, StaffItemBatches};

use crate::content_media::{MAX_TOKEN_FIELD, bytes};
use crate::opac::status_key;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// Largest body the reading takes: the box and the file, each up to the list's limit,
/// with room for the other fields.
const MAX_READING_BODY: usize = 2 * MAX_LIST_BYTES + 64 * 1024;

/// The routes of the screen.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/exemplares/lote", get(form))
        .route(
            "/equipe/acervo/exemplares/lote/leitura",
            post(read).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
}

/// A staff member with the cataloguing permission (item 1), or the answer to give.
fn session_of(state: &AppState, headers: &HeaderMap) -> Result<ActiveSession, Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok(session)
}

/// `GET /equipe/acervo/exemplares/lote`: the empty list.
async fn form(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let session = match session_of(&state, &headers) {
        Ok(session) => session,
        Err(response) => return *response,
    };
    let posted = Posted {
        csrf: String::new(),
        kind: ListKind::Barcodes,
        list: String::new(),
    };
    page(&state, &session, &posted, None, None)
}

/// The fields of a reading.
struct Posted {
    csrf: String,
    kind: ListKind,
    /// The box, or the file when one was sent.
    list: String,
}

/// Why a reading cannot be read, before the list is.
enum Unread {
    /// The body is not a form this page sends.
    Malformed,
    /// The box or the file is past [`MAX_LIST_BYTES`].
    TooBig,
    /// The file is not UTF-8.
    Encoding,
}

/// The fields of a reading (items 2 and 3). A file, when one is sent, takes the place of
/// the box, and becomes the box's text so a correction reads it again.
async fn posted(form: &mut Multipart) -> Result<Posted, Unread> {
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
    let list = match ItemList::read(posted.kind, &posted.list) {
        Ok(list) => list,
        Err(refusal) => return refused_page(&state, &session, &posted, refusal_text(t, refusal)),
    };
    let items = Arc::clone(&state.inner.staff_ports.items);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let read = tokio::task::spawn_blocking(move || {
        let lines = items.listed_items(&list)?;
        Ok::<_, elzevir_app::catalog::CatalogReadError>((lines, list.repeated, catalog.codes()?))
    })
    .await;
    let Ok(Ok((lines, repeated, codes))) = read else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let report = report(t, &lines, repeated, &codes);
    page(&state, &session, &posted, None, Some(report))
}

/// The words of a refused list.
fn refusal_text(t: &I18n, refusal: ListRefusal) -> String {
    match refusal {
        ListRefusal::TooMany { count, max } => t.get_numbers(
            "item-batches-error-too-many",
            &[("count", number(count)), ("max", number(max))],
        ),
        _ => t.get("item-batches-error-empty"),
    }
}

fn number(value: usize) -> u64 {
    u64::try_from(value).unwrap_or(u64::MAX)
}

/// The report of the list (item 6): the Items found in its order, then the lines no
/// Item answers.
fn report(t: &I18n, lines: &[ListLine], repeated: usize, codes: &CodeLists) -> ItemBatchReport {
    let mut rows = Vec::new();
    let mut missing = Vec::new();
    for line in lines {
        match line {
            ListLine::Found { entry, item } => {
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
    ItemBatchReport {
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
    }
}

fn refused_page(
    state: &AppState,
    session: &ActiveSession,
    posted: &Posted,
    text: String,
) -> Response {
    let mut response = page(state, session, posted, Some(text), None);
    *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
    response
}

fn page(
    state: &AppState,
    session: &ActiveSession,
    posted: &Posted,
    refused: Option<String>,
    report: Option<ItemBatchReport>,
) -> Response {
    render(&StaffItemBatches {
        t: &state.inner.i18n,
        csrf: &session.csrf,
        numbers: posted.kind == ListKind::ItemNumbers,
        list: posted.list.clone(),
        refused,
        report,
    })
}
