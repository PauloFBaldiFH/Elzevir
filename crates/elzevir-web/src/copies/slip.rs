// SPDX-License-Identifier: GPL-3.0-or-later
//! `/equipe/circulacao/copias/{request}/comprovante`: the slip that goes with who looks for the
//! volume and with the copy (docs/specs/circulation/article-copies.md, item 20).

use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::Response;
use elzevir_app::interlibrary::requests::RequestId;
use elzevir_web_templates::CopySlip;

use super::form::there;
use super::{address, opened, words};
use crate::interlibrary::words as shared;
use crate::patrons::{moment_text, now, sees_patrons, shown};
use crate::{AppState, render};

/// `GET /equipe/circulacao/copias/{request}/comprovante`.
///
/// Koha: `circ/article-request-slip.pl`.
pub(super) async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(number): Path<i64>,
) -> Response {
    let (session, port) = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let kept = match there(&port, &session, RequestId(number)).await {
        Ok(kept) => kept,
        Err(response) => return *response,
    };
    let t = state.library_texts();
    let (row, work) = (&kept.row, &kept.details.work);
    let (barcode, call_number) = row.kept.item.clone().unwrap_or_default();
    let contents = row.kept.contents_only.then(|| t.get("copies-yes"));
    let facts = [
        ("copies-record", row.kept.title.clone()),
        ("copies-call-number", call_number),
        ("copies-barcode", barcode),
        ("ill-volume", work.volume.clone()),
        ("ill-issue", work.issue.clone()),
        ("copies-date", work.year.clone()),
        ("ill-pages-asked", work.pages.clone()),
        ("copies-chapters", row.kept.chapters.clone()),
        ("copies-contents", contents.unwrap_or_default()),
        ("ill-branch-pickup", row.branch.clone()),
        ("ill-asked-on", shown(t, row.asked_on)),
        ("ill-patron-note", kept.patron_note.clone()),
        ("ill-note", kept.details.note.clone()),
    ];
    render(&CopySlip {
        t,
        back: address(row.id),
        about: words::about(t, row),
        title: row.title.clone(),
        author: work.author.clone(),
        asker: shared::asker(t, &row.asker, sees_patrons(&session)),
        facts: facts
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(label, value)| (t.get(label), value))
            .collect(),
        printed: moment_text(t, now(&state).datetime()),
    })
}
