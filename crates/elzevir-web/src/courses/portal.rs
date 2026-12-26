// SPDX-License-Identifier: GPL-3.0-or-later
//! `/bibliografias`: the reading lists of the courses, as readers see them
//! (docs/specs/circulation/course-reserves.md, items 26a to 26c).

use std::sync::Arc;

use axum::Router;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use elzevir_app::reading_lists::{
    ENTRIES_PAGE_SIZE, EntryKind, LISTS_PAGE_SIZE, OpenEntry, OpenList, OpenListPage, OpenLists,
    ReadingListError, ReadingLists, open_list, open_lists,
};
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::course_rule::OfferingId;
use elzevir_web_templates::{
    I18n, OpacEntry, OpacEntryGroup, OpacReadingList, OpacReadingLists, ReadingListLink, url_encode,
};
use jiff::civil::Date;
use serde::Deserialize;

use super::words::period;
use super::{around, counted};
use crate::opac::{BesideRows, result_line};
use crate::patrons::{shown, today};
use crate::{AppState, render};

/// Where the reading lists are.
const LISTS: &str = "/bibliografias";
/// Most characters of a search.
const MAX_ASKED: usize = 200;

/// The pages of the reading lists in the OPAC.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LISTS, get(lists))
        .route("/bibliografias/{offering}", get(list))
}

/// What an address asks for.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub(crate) struct Asked {
    q: String,
    pagina: Option<usize>,
}

/// The lists open now, for the pages and the API.
pub(crate) async fn read_lists(
    state: &AppState,
    asked: &str,
    page: usize,
) -> Result<OpenLists, StatusCode> {
    let lists = port(state)?;
    let asked: String = asked.trim().chars().take(MAX_ASKED).collect();
    let seen = (
        today(state),
        state.inner.i18n.portal().reading_list_instructors,
    );
    tokio::task::spawn_blocking(move || open_lists(&*lists, seen, &asked, page))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or(StatusCode::SERVICE_UNAVAILABLE)
}

/// A page of a list and what is shown beside its rows; `NOT_FOUND` for one that is not open,
/// and for a page past the last.
pub(crate) async fn read_list(
    state: &AppState,
    offering: OfferingId,
    page: usize,
) -> Result<(OpenListPage, BesideRows), StatusCode> {
    let lists = port(state)?;
    let ports = state.inner.opac.clone();
    let seen = (
        today(state),
        state.inner.i18n.portal().reading_list_instructors,
    );
    let worker = state.clone();
    let read = tokio::task::spawn_blocking(move || {
        let from = (&*lists, &*ports.index, &*ports.catalog);
        let shown = open_list(from, offering, seen, page)?;
        Ok::<_, ReadingListError>(shown.map(|shown| {
            let rows = shown.entries.iter().flat_map(|entry| &entry.rows);
            let instances: Vec<InstanceId> = rows.map(|row| row.hit.instance).collect();
            let beside = BesideRows::of(&worker, &instances);
            (shown, beside)
        }))
    })
    .await;
    match read {
        Ok(Ok(Some((shown, beside)))) if page <= 1 || !shown.entries.is_empty() => {
            Ok((shown, beside))
        }
        Ok(Ok(_)) => Err(StatusCode::NOT_FOUND),
        Ok(Err(_)) | Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE),
    }
}

fn port(state: &AppState) -> Result<Arc<dyn ReadingLists>, StatusCode> {
    state
        .modules
        .reading_lists()
        .cloned()
        .ok_or(StatusCode::NOT_FOUND)
}

/// `GET /bibliografias`.
async fn lists(State(state): State<AppState>, Query(asked): Query<Asked>) -> Response {
    let page = asked.pagina.unwrap_or(1).max(1);
    let found = match read_lists(&state, &asked.q, page).await {
        Ok(found) => found,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let words = asked.q.trim();
    let (previous, next) = around((page, LISTS_PAGE_SIZE, found.total), |page| {
        format!("{LISTS}?q={}&pagina={page}", url_encode(words))
    });
    let today = today(&state);
    render(&OpacReadingLists {
        t,
        total: counted(t, "opac-reading-lists-total", found.total),
        by_teacher: t.portal().reading_list_instructors,
        asked: words.to_owned(),
        lists: found.lists.iter().map(|one| link(t, one, today)).collect(),
        previous,
        next,
    })
}

/// A list as the pages link to it.
fn link(t: &I18n, list: &OpenList, today: Date) -> ReadingListLink {
    ReadingListLink {
        href: format!("{LISTS}/{}", list.offering.id.0),
        course: list.course.title(),
        department: list.course.department.clone(),
        period: period(t, &list.offering.details),
        when: when(t, list, today),
        teachers: teachers(t, list),
        titles: counted(
            t,
            "reading-list-total",
            usize::try_from(list.offering.titles).unwrap_or(usize::MAX),
        ),
    }
}

/// The first day of one that did not begin, or the last of one that did.
fn when(t: &I18n, list: &OpenList, today: Date) -> String {
    let details = &list.offering.details;
    if today < details.first {
        return t.get_with("opac-reading-list-starts", "date", &shown(t, details.first));
    }
    details.last.map_or_else(String::new, |last| {
        t.get_with("opac-reading-list-until", "date", &shown(t, last))
    })
}

fn teachers(t: &I18n, list: &OpenList) -> String {
    let names = &list.offering.details.instructors;
    if names.is_empty() {
        String::new()
    } else {
        t.get_with("opac-reading-list-teachers", "names", &names.join(", "))
    }
}

/// `GET /bibliografias/{offering}`.
async fn list(
    State(state): State<AppState>,
    Path(number): Path<i64>,
    Query(asked): Query<Asked>,
) -> Response {
    let page = asked.pagina.unwrap_or(1).max(1);
    let (found, beside) = match read_list(&state, OfferingId(number), page).await {
        Ok(found) => found,
        Err(status) => return status.into_response(),
    };
    let t = &state.inner.i18n;
    let href = format!("{LISTS}/{number}");
    let (previous, next) = around((page, ENTRIES_PAGE_SIZE, found.total), |page| {
        format!("{href}?pagina={page}")
    });
    let groups = EntryKind::ALL
        .into_iter()
        .map(|kind| OpacEntryGroup {
            name: t.get(match kind {
                EntryKind::Basic => "opac-reading-list-basic",
                EntryKind::Complementary => "opac-reading-list-complementary",
            }),
            entries: found
                .entries
                .iter()
                .filter(|entry| entry.kind == kind)
                .map(|entry| shown_entry(t, entry, &beside))
                .collect(),
        })
        .filter(|group: &OpacEntryGroup| !group.entries.is_empty())
        .collect();
    render(&OpacReadingList {
        t,
        list: link(t, &found.list, today(&state)),
        note: found.list.offering.details.public_note.clone(),
        groups,
        previous,
        next,
    })
}

fn shown_entry(t: &I18n, entry: &OpenEntry, beside: &BesideRows) -> OpacEntry {
    OpacEntry {
        title: entry.title.clone(),
        note: entry.note.clone(),
        any_edition: entry.any_edition,
        more: (entry.more > 0)
            .then(|| entry.rows.first())
            .flatten()
            .map(|row| {
                (
                    format!("/record/{}", row.hit.instance.0),
                    counted(t, "opac-reading-list-more", entry.more),
                )
            }),
        rows: entry
            .rows
            .iter()
            .map(|row| result_line(row, beside))
            .collect(),
    }
}

/// The open lists that ask for `instance`, for its page: address and course with period
/// (item 26b). None for who may not see them, and none when they cannot be read: the page
/// is about the record.
pub(crate) fn asking(
    state: &AppState,
    instance: InstanceId,
    signed_in: bool,
) -> Vec<(String, String)> {
    let t = &state.inner.i18n;
    let Some(lists) = state.modules.reading_lists() else {
        return Vec::new();
    };
    if !t.portal().reading_lists && !signed_in {
        return Vec::new();
    }
    elzevir_app::reading_lists::lists_asking(&**lists, instance, today(state))
        .unwrap_or_default()
        .iter()
        .map(|list| {
            (
                format!("{LISTS}/{}", list.offering.id.0),
                format!(
                    "{} · {}",
                    list.course.title(),
                    period(t, &list.offering.details)
                ),
            )
        })
        .collect()
}
