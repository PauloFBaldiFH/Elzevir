// SPDX-License-Identifier: GPL-3.0-or-later
//! "Cite" in the OPAC (docs/specs/catalog/citation-and-interchange.md, items 13 to 18):
//! the ABNT reference of a record, and those of every title of a list, ready to copy.

use axum::Router;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::citation::{Reference, abnt_read_on};
use elzevir_app::export::ExportOptions;
use elzevir_app::opac_lists::{ReaderLists, list_references};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{CitedReference, OpacCite};

use crate::citation::{Reader, Refusal, deposit_url, record_for};
use crate::patron_login::no_store;
use crate::{AppState, render};

/// The pages of "Cite".
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/record/{id}/cite", get(record))
        .route("/listas/{id}/cite", get(published))
        .route("/conta/listas/{id}/cite", get(own))
}

/// One reference as the page shows it.
fn shown(reference: Reference) -> CitedReference {
    CitedReference {
        before: reference.before,
        title: reference.title,
        after: reference.after,
    }
}

/// `GET /record/{id}/cite`: the reference of a record the OPAC shows (item 13).
async fn record(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    let Ok(id) = id.parse::<i64>().map(InstanceId) else {
        return crate::opac::not_found(&state);
    };
    let patron = crate::opac_rules::signed_in(&state, &headers);
    let origin = crate::catalog::request_origin(&state, &headers);
    let accessed = crate::patrons::today(&state);
    let worker = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let record = record_for(&worker, id, Reader::Opac(patron))?;
        let deposit = origin.and_then(|origin| deposit_url(&worker, id, &origin));
        Ok(abnt_read_on(&record, deposit.as_deref(), accessed))
    })
    .await
    .unwrap_or(Err(Refusal::Unavailable));
    match read {
        // The day of access is today's, and who asks may see more than others: kept by no
        // cache.
        Ok(reference) => no_store(render(&OpacCite {
            t: &state.inner.i18n,
            back: format!("/record/{}", id.0),
            files: Some(format!("/record/{}/export", id.0)),
            list: None,
            references: vec![shown(reference)],
            left_out: 0,
        })),
        Err(Refusal::Missing | Refusal::Unwritable(_)) => {
            let address = |kept| format!("/record/{kept}/cite");
            crate::opac::missing(&state, id, patron, address).await
        }
        Err(Refusal::Unavailable) => crate::opac::unavailable(),
    }
}

/// `GET /listas/{id}/cite`: the references of a published list, for anyone (item 16).
async fn published(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Response {
    let list = List {
        id: ListId(id),
        patron: None,
        address: format!("/listas/{id}"),
    };
    list_page(&state, &headers, list).await
}

/// `GET /conta/listas/{id}/cite`: the references of a list the patron owns or shares
/// (item 16); 404 for anyone else, as the list's own page answers.
async fn own(State(state): State<AppState>, headers: HeaderMap, Path(id): Path<i64>) -> Response {
    let (session, _) = match crate::own_lists::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let list = List {
        id: ListId(id),
        patron: Some(session.identity.id),
        address: format!("/conta/listas/{id}"),
    };
    list_page(&state, &headers, list).await
}

/// A list whose references are asked.
struct List {
    id: ListId,
    /// The patron who asks for one of theirs; `None` for a published list.
    patron: Option<PatronId>,
    /// Its own page.
    address: String,
}

async fn list_page(state: &AppState, headers: &HeaderMap, list: List) -> Response {
    let origin = crate::catalog::request_origin(state, headers);
    let accessed = crate::patrons::today(state);
    let worker = state.clone();
    let (id, patron) = (list.id, list.patron);
    let read = tokio::task::spawn_blocking(move || {
        let lists = match patron {
            None => ReaderLists::Published(worker.library_lists.as_deref()?),
            Some(patron) => ReaderLists::Patron(worker.patron_lists.as_deref()?, patron),
        };
        let deposit = |instance| {
            let origin = origin.as_deref()?;
            deposit_url(&worker, instance, origin)
        };
        Some(list_references(
            lists,
            &*worker.inner.opac.index,
            &*worker.inner.staff_ports.records,
            id,
            &ExportOptions::default().limits,
            (deposit, accessed),
        ))
    })
    .await;
    match read {
        Ok(Some(Ok(Some(found)))) => no_store(render(&OpacCite {
            t: &state.inner.i18n,
            files: patron.is_none().then(|| format!("{}/export", list.address)),
            back: list.address,
            list: Some(found.name),
            references: found.references.into_iter().map(shown).collect(),
            left_out: found.left_out,
        })),
        Ok(None | Some(Ok(None))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Some(Err(_))) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
