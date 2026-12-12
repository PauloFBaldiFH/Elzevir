// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding Items to a label batch by list, removing, de-duplicating and moving its
//! entries, and printing the checked ones (docs/specs/catalog/labels.md, items 55, 57 and
//! 61).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::Form;
use axum::Router;
use axum::extract::multipart::MultipartRejection;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use elzevir_app::item_list::{ItemList, ListKind, ListLine};
use elzevir_app::label_batches::{
    BatchChanged, Direction, EntryId, LabelBatchCommand, LabelBatchId, LabelBatchOutput,
    LabelBatchRefusal, LabelBatches,
};
use elzevir_domain::catalog::ItemId;
use elzevir_web_templates::{BatchAdded, I18n, Notice};

use crate::AppState;
use crate::circulation::{ok, refused};
use crate::item_batches::{MAX_READING_BODY, Unread, number, posted};
use crate::label_batches::{Shown, batch_page, open, read, refusal_text, submit};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The page an addition shows: past the end, so the last, where the new entries are.
const LAST_PAGE: usize = usize::MAX;

/// The routes of the batch screen's forms.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/etiquetas/lotes/{id}/adicionar",
            post(add).layer(DefaultBodyLimit::max(MAX_READING_BODY)),
        )
        .route("/equipe/etiquetas/lotes/{id}/entradas", post(change))
}

/// The batch's page `page` with `shown`, or the answer when the batch is gone.
async fn page_with(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn LabelBatches>,
    id: LabelBatchId,
    page: usize,
    shown: Shown,
) -> Response {
    match read(batches, id, page).await {
        Ok(batch) => batch_page(state, session, &batch, shown),
        Err(response) => *response,
    }
}

/// "3 entries were added", with the Items gone since the list was read.
fn added_summary(t: &I18n, changed: BatchChanged) -> String {
    let added = t.get_numbers("label-batch-added", &[("count", number(changed.added))]);
    if changed.gone == 0 {
        added
    } else {
        let gone = t.get_numbers("label-batch-gone", &[("count", number(changed.gone))]);
        format!("{added} {gone}")
    }
}

/// The Items the list names, in its order, and the lines no Item answers.
async fn found(
    state: &AppState,
    list: ItemList,
) -> Result<(Vec<ItemId>, Vec<String>), Box<Response>> {
    let (lines, _, _) = crate::item_batches::lines_of(state, list).await?;
    let mut items = Vec::new();
    let mut not_found = Vec::new();
    for line in lines {
        match line {
            ListLine::Found { item, .. } => items.push(item.item),
            ListLine::NotFound(entry) => not_found.push(entry),
        }
    }
    Ok((items, not_found))
}

/// `POST /equipe/etiquetas/lotes/{id}/adicionar`: appends the Items of a pasted or sent
/// list, in its order, each line once, and keeps the lines no Item answers in the box
/// (item 55).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let Ok(mut form) = form else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let id = LabelBatchId(id);
    let t = &state.inner.i18n;
    let posted = match posted(&mut form).await {
        Ok(posted) => posted,
        Err(Unread::Malformed) => return StatusCode::BAD_REQUEST.into_response(),
        Err(unread) => {
            // The token is unread, so nothing is changed and only the refusal is shown.
            let key = match unread {
                Unread::Encoding => "item-batches-error-encoding",
                Unread::TooBig | Unread::Malformed => "item-batches-error-too-big",
            };
            let shown = Shown {
                notices: vec![refused(t.get(key))],
                ..Shown::default()
            };
            return page_with(&state, &session, batches, id, LAST_PAGE, shown).await;
        }
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let numbers = posted.kind == ListKind::ItemNumbers;
    let list = match ItemList::read(posted.kind, &posted.list) {
        Ok(list) => list,
        Err(refusal) => {
            let shown = Shown {
                notices: vec![refused(crate::item_batches::refusal_text(t, refusal))],
                list: posted.list,
                numbers,
                ..Shown::default()
            };
            return page_with(&state, &session, batches, id, LAST_PAGE, shown).await;
        }
    };
    let repeated = list.repeated;
    let (items, not_found) = match found(&state, list).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let changed = if items.is_empty() {
        BatchChanged {
            batch: id,
            added: 0,
            removed: 0,
            gone: 0,
        }
    } else {
        match submit(
            &session,
            Arc::clone(&batches),
            LabelBatchCommand::Add { batch: id, items },
        )
        .await
        {
            Ok(Ok(LabelBatchOutput::Changed(changed))) => changed,
            Ok(Err(LabelBatchRefusal::UnknownBatch(_))) => {
                return StatusCode::NOT_FOUND.into_response();
            }
            Ok(Err(refusal)) => {
                let shown = Shown {
                    notices: vec![refused(refusal_text(t, refusal))],
                    list: posted.list,
                    numbers,
                    ..Shown::default()
                };
                return page_with(&state, &session, batches, id, LAST_PAGE, shown).await;
            }
            // An addition never deletes.
            Ok(Ok(LabelBatchOutput::Deleted(_))) => {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            Err(response) => return *response,
        }
    };
    let shown = Shown {
        list: not_found.join("\n"),
        numbers,
        added: Some(BatchAdded {
            summary: added_summary(t, changed),
            repeated: (repeated > 0)
                .then(|| t.get_numbers("label-batch-repeated", &[("count", number(repeated))])),
            not_found,
        }),
        ..Shown::default()
    };
    page_with(&state, &session, batches, id, LAST_PAGE, shown).await
}

/// The entries checked on the form, and the page it was on.
fn chosen(fields: &[(String, String)]) -> Option<(BTreeSet<EntryId>, usize)> {
    let mut entries = BTreeSet::new();
    let mut page = 1;
    for (name, value) in fields {
        match name.as_str() {
            "entry" => {
                entries.insert(EntryId(value.parse().ok()?));
            }
            "pagina" => page = value.parse().ok()?,
            _ => {}
        }
    }
    Some((entries, page))
}

/// What a removal did, in words.
fn removed_notice(t: &I18n, changed: BatchChanged, duplicates: bool) -> Notice {
    let text = if duplicates && changed.removed == 0 {
        t.get("label-batch-no-duplicates")
    } else {
        let key = if duplicates {
            "label-batch-duplicates-removed"
        } else {
            "label-batch-removed"
        };
        t.get_numbers(key, &[("count", number(changed.removed))])
    };
    if changed.gone == 0 {
        ok(text)
    } else {
        let gone = t.get_numbers(
            "label-batch-already-gone",
            &[("count", number(changed.gone))],
        );
        ok(format!("{text} {gone}"))
    }
}

/// Opens the print form with the Items of the checked entries of page `page`, in batch
/// order (item 61); with none checked, the page says to check some first.
async fn print_checked(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn LabelBatches>,
    id: LabelBatchId,
    page: usize,
    entries: &BTreeSet<EntryId>,
) -> Response {
    let shown = match read(Arc::clone(&batches), id, page).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let query: Vec<String> = shown
        .entries
        .iter()
        .filter(|entry| entries.contains(&entry.entry))
        .map(|entry| format!("item={}", entry.item.0))
        .collect();
    if query.is_empty() {
        let notice = refused(state.inner.i18n.get("label-batches-error-nothing"));
        let shown = Shown {
            notices: vec![notice],
            ..Shown::default()
        };
        return page_with(state, session, batches, id, page, shown).await;
    }
    Redirect::to(&format!(
        "{}?{}",
        crate::label_print::LISTED,
        query.join("&")
    ))
    .into_response()
}

/// `POST /equipe/etiquetas/lotes/{id}/entradas`: prints the checked entries, removes the checked entries, removes
/// the repeated ones, or moves the checked ones one place up or down (item 57).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(fields): Form<Vec<(String, String)>>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let field = |name: &str| {
        fields
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    };
    if !tokens_match(&session.csrf, field("csrf").unwrap_or_default()) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let Some((entries, page)) = chosen(&fields) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let batch = LabelBatchId(id);
    if field("action") == Some("print") {
        return print_checked(&state, &session, batches, batch, page, &entries).await;
    }
    let listed = || entries.iter().copied().collect::<Vec<_>>();
    let command = match field("action") {
        Some("remove") => LabelBatchCommand::Remove {
            batch,
            entries: listed(),
        },
        Some("duplicates") => LabelBatchCommand::RemoveDuplicates { batch },
        Some("up" | "down") => LabelBatchCommand::Move {
            batch,
            entries: listed(),
            direction: if field("action") == Some("up") {
                Direction::Up
            } else {
                Direction::Down
            },
        },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let moving = matches!(command, LabelBatchCommand::Move { .. });
    let duplicates = matches!(command, LabelBatchCommand::RemoveDuplicates { .. });
    let t = &state.inner.i18n;
    let shown = match submit(&session, Arc::clone(&batches), command).await {
        // A move keeps the entries checked, so they can be moved again (item 57).
        Ok(Ok(LabelBatchOutput::Changed(_))) if moving => Shown {
            selected: entries,
            ..Shown::default()
        },
        Ok(Ok(LabelBatchOutput::Changed(changed))) => Shown {
            notices: vec![removed_notice(t, changed, duplicates)],
            ..Shown::default()
        },
        Ok(Err(LabelBatchRefusal::UnknownBatch(_))) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Ok(Err(refusal)) => Shown {
            notices: vec![refused(refusal_text(t, refusal))],
            ..Shown::default()
        },
        // Only Delete deletes.
        Ok(Ok(LabelBatchOutput::Deleted(_))) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Err(response) => return *response,
    };
    page_with(&state, &session, batches, batch, page, shown).await
}
