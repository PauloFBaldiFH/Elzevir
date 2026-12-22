// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's published lists in the OPAC (docs/specs/opac/lists.md, items 3, 5, 6
//! and 12), for anyone, signed in or not.

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::citation::CitationFormat;
use elzevir_app::covers::CoverLibrary;
use elzevir_app::export::{ExportOptions, RecordSource};
use elzevir_app::opac_lists::{ListPage, list_file, published_list, published_lists};
use elzevir_app::record_lists::ListId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::record_list::ListSort;
use elzevir_web_templates::{OpacList, OpacListLink, OpacLists, PickedTitles, ResultLine};
use serde::Deserialize;

use crate::library_lists::{sort_choices, titles};
use crate::opac::result_line;
use crate::{AppState, render};

/// Where the OPAC's lists are.
const LISTS: &str = "/listas";

/// The OPAC pages of the library's lists (item 12).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LISTS, get(lists))
        .route("/listas/{id}", get(list))
        .route("/listas/{id}/export", get(export))
}

/// The OPAC page of list `id`.
fn page_of(id: ListId) -> String {
    format!("{LISTS}/{}", id.0)
}

/// The OPAC's "not found", for a list that is not there or not published.
fn not_found() -> Response {
    StatusCode::NOT_FOUND.into_response()
}

/// `GET /listas`: the published lists, by name, each with the titles a reader sees.
pub(crate) async fn lists(State(state): State<AppState>) -> Response {
    let Some(lists) = state.library_lists.clone() else {
        return not_found();
    };
    let index = Arc::clone(&state.inner.opac.index);
    let read = tokio::task::spawn_blocking(move || published_lists(&*lists, &*index)).await;
    let Ok(Ok(published)) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let t = &state.inner.i18n;
    render(&OpacLists {
        t,
        lists: published
            .into_iter()
            .map(|list| OpacListLink {
                href: page_of(list.id),
                name: list.name,
                titles: titles(t, list.titles),
            })
            .collect(),
    })
}

/// Query string of a list's page: the reader's sort and the page.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ListParams {
    #[serde(default)]
    pub(crate) ordem: Option<String>,
    #[serde(default)]
    pub(crate) pagina: Option<usize>,
}

/// `GET /listas/{id}`: one page of a published list in its sort or the reader's (items 3,
/// 6 and 12); 404 for a list that is not there or not published, and for a page past the
/// last.
pub(crate) async fn list(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(params): Query<ListParams>,
) -> Response {
    let Some(lists) = state.library_lists.clone() else {
        return not_found();
    };
    // An unknown sort shows the list's own.
    let sort = params.ordem.as_deref().and_then(ListSort::from_code);
    let page = params.pagina.unwrap_or(1).max(1);
    let index = Arc::clone(&state.inner.opac.index);
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let covers = state.covers.clone();
    let read = tokio::task::spawn_blocking(move || {
        let shown = published_list(&*lists, &*index, &*catalog, ListId(id), sort, page)?;
        let covers = covers_of(covers.as_ref(), shown.as_ref());
        Ok::<_, elzevir_app::opac_lists::OpacListError>((shown, covers))
    })
    .await;
    let Ok(Ok((shown, covers))) = read else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let Some(shown) = shown.filter(|shown| page == 1 || !shown.rows.is_empty()) else {
        return not_found();
    };
    let picked = PickedTitles {
        saving: false,
        holding: crate::opac_several_holds::offered(&state).await,
    };
    render(&list_page(&state, &shown, &covers, picked))
}

/// The main covers of the rows of `shown`; covers that cannot be read leave the
/// placeholders (covers.md, item 9).
pub(crate) fn covers_of(
    covers: Option<&Arc<dyn CoverLibrary>>,
    shown: Option<&ListPage>,
) -> Covers {
    let instances: Vec<InstanceId> = shown
        .iter()
        .flat_map(|shown| shown.rows.iter().map(|row| row.hit.instance))
        .collect();
    covers
        .and_then(|covers| covers.main_covers(&instances).ok())
        .unwrap_or_default()
}

/// The main cover of each Instance shown.
pub(crate) type Covers = std::collections::BTreeMap<InstanceId, elzevir_app::covers::ShownCover>;

/// The previous and next pages of `shown` at `href`, keeping the sort shown.
pub(crate) fn page_links(href: &str, shown: &ListPage) -> (Option<String>, Option<String>) {
    let at = |page: usize| format!("{href}?ordem={}&pagina={page}", shown.sort.code());
    (
        (shown.page > 1).then(|| at(shown.page - 1)),
        shown.has_next.then(|| at(shown.page + 1)),
    )
}

/// The page of `shown`, with its page links keeping the sort shown.
fn list_page<'a>(
    state: &'a AppState,
    shown: &ListPage,
    covers: &Covers,
    picked: PickedTitles,
) -> OpacList<'a> {
    let t = &state.inner.i18n;
    let href = page_of(shown.id);
    let (previous, next) = page_links(&href, shown);
    OpacList {
        picked,
        t,
        name: shown.name.clone(),
        count: titles(t, shown.total),
        sorts: sort_choices(t, shown.sort),
        rows: shown
            .rows
            .iter()
            .map(|row| ResultLine {
                picking: picked.any(),
                ..result_line(row, covers)
            })
            .collect(),
        previous,
        next,
        href,
    }
}

/// `?format=` of a list's file.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct ExportParams {
    #[serde(default)]
    format: Option<String>,
}

/// `GET /listas/{id}/export?format=ris|bibtex|mods|dc`: every title of a published list
/// the OPAC shows, in the list's sort, as one file (item 7).
pub(crate) async fn export(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ExportParams>,
) -> Response {
    let Some(lists) = state.library_lists.clone() else {
        return not_found();
    };
    let Some(format) = params.format.as_deref().and_then(CitationFormat::of) else {
        return (StatusCode::BAD_REQUEST, "unknown format").into_response();
    };
    let index = Arc::clone(&state.inner.opac.index);
    let records: Arc<dyn RecordSource + Send + Sync> = Arc::clone(&state.inner.staff_ports.records);
    let origin = crate::catalog::request_origin(&state, &headers);
    let worker = state.clone();
    let written = tokio::task::spawn_blocking(move || {
        let deposit = |instance| {
            origin
                .as_deref()
                .and_then(|origin| crate::citation::deposit_url(&worker, instance, origin))
        };
        list_file(
            &*lists,
            &*index,
            &*records,
            (ListId(id), format),
            &ExportOptions::default().limits,
            deposit,
        )
    })
    .await;
    match written {
        Ok(Ok(Some(text))) => (
            [
                (header::CONTENT_TYPE, format.content_type().to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!(
                        "attachment; filename=\"elzevir-lista-{id}{}\"",
                        format.file_suffix()
                    ),
                ),
            ],
            text,
        )
            .into_response(),
        Ok(Ok(None)) => not_found(),
        Ok(Err(_)) | Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}
