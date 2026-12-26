// SPDX-License-Identifier: GPL-3.0-or-later
//! The reading lists of the courses in the API
//! (docs/specs/circulation/course-reserves.md, item 26d), with the lists, the order and the
//! choices of the OPAC's pages.

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use elzevir_app::opac::ResultRow;
use elzevir_app::reading_lists::{ENTRIES_PAGE_SIZE, LISTS_PAGE_SIZE, OpenEntry, OpenList};
use elzevir_domain::course_rule::OfferingId;
use serde::{Deserialize, Serialize};

use super::{ResultJson, error, unavailable};
use crate::AppState;
use crate::courses::portal::{read_list, read_lists};

/// Path of the reading lists of the courses.
pub(super) const LISTS: &str = "/api/v1/reading-lists";
/// Path of one reading list.
pub(super) const LIST: &str = "/api/v1/reading-lists/{id}";

/// The addresses of the reading lists.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route(LISTS, get(lists))
        .route(LIST, get(list))
}

/// What an address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Asked {
    q: String,
    page: Option<usize>,
}

#[derive(Serialize)]
struct ListJson {
    id: i64,
    course: String,
    number: Option<String>,
    department: Option<String>,
    term: Option<String>,
    class: Option<String>,
    first_day: String,
    last_day: Option<String>,
    instructors: Vec<String>,
    note: Option<String>,
    titles: u64,
}

impl From<OpenList> for ListJson {
    fn from(list: OpenList) -> Self {
        let said = |text: String| (!text.is_empty()).then_some(text);
        let details = list.offering.details;
        Self {
            id: list.offering.id.0,
            course: list.course.name,
            number: said(list.course.number),
            department: said(list.course.department),
            term: said(details.term),
            class: said(details.class),
            first_day: details.first.to_string(),
            last_day: details.last.map(|last| last.to_string()),
            instructors: details.instructors,
            note: said(details.public_note),
            titles: list.offering.titles,
        }
    }
}

#[derive(Serialize)]
struct ListsJson {
    total: usize,
    page: usize,
    has_next: bool,
    lists: Vec<ListJson>,
}

#[derive(Serialize)]
struct EntryJson {
    title: String,
    kind: &'static str,
    any_edition: bool,
    note: Option<String>,
    editions: Vec<ResultJson>,
    more_editions: usize,
}

impl From<OpenEntry> for EntryJson {
    fn from(entry: OpenEntry) -> Self {
        Self {
            title: entry.title,
            kind: entry.kind.code(),
            any_edition: entry.any_edition,
            note: (!entry.note.is_empty()).then_some(entry.note),
            editions: entry
                .rows
                .into_iter()
                .map(|row: ResultRow| ResultJson::from(row))
                .collect(),
            more_editions: entry.more,
        }
    }
}

#[derive(Serialize)]
struct ListPageJson {
    #[serde(flatten)]
    list: ListJson,
    page: usize,
    has_next: bool,
    entries: Vec<EntryJson>,
}

fn answer(status: StatusCode) -> Response {
    if status == StatusCode::NOT_FOUND {
        error(status, "not_found")
    } else {
        unavailable()
    }
}

/// `GET /api/v1/reading-lists?q=&page=`.
async fn lists(State(state): State<AppState>, Query(asked): Query<Asked>) -> Response {
    let page = asked.page.unwrap_or(1).max(1);
    match read_lists(&state, &asked.q, page).await {
        Ok(found) => Json(ListsJson {
            total: found.total,
            page,
            has_next: page.saturating_mul(LISTS_PAGE_SIZE) < found.total,
            lists: found.lists.into_iter().map(ListJson::from).collect(),
        })
        .into_response(),
        Err(status) => answer(status),
    }
}

/// `GET /api/v1/reading-lists/{id}?page=`.
async fn list(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(asked): Query<Asked>,
) -> Response {
    let Ok(id) = id.parse::<i64>() else {
        return error(StatusCode::NOT_FOUND, "not_found");
    };
    let page = asked.page.unwrap_or(1).max(1);
    match read_list(&state, OfferingId(id), page).await {
        Ok((found, _)) => Json(ListPageJson {
            list: found.list.into(),
            page,
            has_next: page.saturating_mul(ENTRIES_PAGE_SIZE) < found.total,
            entries: found.entries.into_iter().map(EntryJson::from).collect(),
        })
        .into_response(),
        Err(status) => answer(status),
    }
}
