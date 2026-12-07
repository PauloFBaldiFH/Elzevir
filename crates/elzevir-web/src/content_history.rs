// SPDX-License-Identifier: GPL-3.0-or-later
//! The history of a page in the staff interface (docs/specs/interface/page-builder.md,
//! item 35): the earlier versions its form lists, and one of them viewed as readers would
//! see it. "Restore" opens the form with a version (`contents::edit_form`).

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::contents::{Content, ContentId, ContentKind, ContentLibrary};
use elzevir_app::page_history::{PageVersion, VersionId};
use elzevir_web_templates::{I18n, VersionLine};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::AppState;
use crate::patrons::shown;

/// When a version was saved, as shown: its day and time in the library's time zone.
pub(crate) fn saved_text(t: &I18n, zone: &TimeZone, saved_at: Timestamp) -> String {
    let moment = saved_at.to_zoned(zone.clone());
    format!("{} {}", shown(t, moment.date()), moment.strftime("%H:%M"))
}

/// The earlier versions of `page`, newest first, as its form lists them; none when they
/// cannot be read, since the form still works without them.
async fn lines(
    state: &AppState,
    contents: &Arc<dyn ContentLibrary>,
    page: ContentId,
) -> Vec<VersionLine> {
    let contents = Arc::clone(contents);
    let Ok(Ok(versions)) = tokio::task::spawn_blocking(move || contents.versions(page)).await
    else {
        return Vec::new();
    };
    let t = &state.inner.i18n;
    let zone = &state.inner.config.time_zone;
    versions
        .into_iter()
        .map(|line| VersionLine {
            saved: saved_text(t, zone, line.saved_at),
            author: line.author,
            view: format!("/equipe/conteudo/{}/versoes/{}", page.0, line.id.0),
            restore: format!("/equipe/conteudo/{}?versao={}", page.0, line.id.0),
        })
        .collect()
}

/// The history a content's form lists, with its heading: a stored page's earlier
/// versions; none for news, blocks and a new page.
pub(crate) async fn of_form(
    state: &AppState,
    kind: ContentKind,
    id: Option<ContentId>,
) -> (Vec<VersionLine>, String) {
    let lines = match (kind, id, state.contents.as_ref()) {
        (ContentKind::Page, Some(id), Some(contents)) => lines(state, contents, id).await,
        _ => Vec::new(),
    };
    let count = u64::try_from(lines.len()).unwrap_or(u64::MAX);
    let title = state
        .inner
        .i18n
        .get_numbers("contents-history", &[("count", count)]);
    (lines, title)
}

/// One kept version of the page `page`, or the answer that ends the request: 404 when
/// the page has no such version.
pub(crate) async fn version(
    contents: &Arc<dyn ContentLibrary>,
    page: ContentId,
    version: i64,
) -> Result<PageVersion, Box<Response>> {
    let contents = Arc::clone(contents);
    match tokio::task::spawn_blocking(move || contents.version(page, VersionId(version))).await {
        Ok(Ok(Some(version))) => Ok(version),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// `page` as it was in `version`: its words from then, the rest as it is now.
fn as_in(page: &Content, version: PageVersion) -> Content {
    let mut earlier = page.clone();
    earlier.draft.title = version.title;
    earlier.draft.body = version.body;
    earlier.author = version.author;
    earlier.updated_at = version.saved_at;
    earlier
}

/// `GET /equipe/conteudo/{id}/versoes/{version}`: an earlier version of a page as
/// readers would see it, with a note that it is not the current one.
pub(crate) async fn view(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path((id, number)): Path<(i64, i64)>,
) -> Response {
    let (_, contents) = match crate::contents::open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = match crate::contents::stored(&contents, id).await {
        Ok(page) if page.draft.dates.kind() == ContentKind::Page => page,
        Ok(_) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return *response,
    };
    let earlier = match version(&contents, page.id, number).await {
        Ok(earlier) => earlier,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let note = t.get_with(
        "contents-history-viewing",
        "when",
        &saved_text(t, &state.inner.config.time_zone, earlier.saved_at),
    );
    crate::contents_shown::preview_noted(&state, &as_in(&page, earlier), Some(note)).await
}
