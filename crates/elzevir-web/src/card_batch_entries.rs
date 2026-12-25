// SPDX-License-Identifier: GPL-3.0-or-later
//! Adding patrons to a card batch by their card numbers, and removing, de-duplicating and
//! moving its entries (docs/specs/circulation/patron-cards.md, items 34 and 36).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::post;
use axum::{Form, Router};
use elzevir_app::card_batches::{
    CardBatchChanged, CardBatchCommand, CardBatchId, CardBatchOutput, CardBatchRefusal,
    CardBatches, CardEntryId, CardList, CardListRefusal, Direction, MAX_LINES,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::patron::PatronId;
use elzevir_web_templates::{BatchAdded, I18n, Notice};
use serde::Deserialize;

use crate::AppState;
use crate::card_batches::{Shown, batch_page, open, read, refusal_text, submit};
use crate::circulation::{ok, refused};
use crate::security::tokens_match;
use crate::session::ActiveSession;

/// The page an addition shows: past the end, so the last, where the new entries are.
const LAST_PAGE: usize = usize::MAX;

/// The routes of the batch screen's forms.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/{id}/adicionar",
            post(add),
        )
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/{id}/entradas",
            post(change),
        )
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The batch's page `page` with `shown`, or the answer when the batch is gone.
async fn page_with(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn CardBatches>,
    id: CardBatchId,
    page: usize,
    shown: Shown,
) -> Response {
    match read(batches, id, page).await {
        Ok(batch) => batch_page(state, session, &batch, shown).await,
        Err(response) => *response,
    }
}

/// "3 patrons were added", with the patrons gone since the list was read.
fn added_summary(t: &I18n, changed: CardBatchChanged) -> String {
    let added = t.get_numbers("label-batch-added", &[("count", number(changed.added))]);
    if changed.gone == 0 {
        added
    } else {
        let gone = t.get_numbers("card-batch-gone", &[("count", number(changed.gone))]);
        format!("{added} {gone}")
    }
}

/// What the paste box sends.
#[derive(Deserialize)]
pub(crate) struct Pasted {
    csrf: String,
    #[serde(default)]
    list: String,
}

/// Why a list is refused whole, in words.
fn list_refusal(t: &I18n, refusal: CardListRefusal) -> String {
    match refusal {
        CardListRefusal::Empty => t.get("card-batch-error-empty-list"),
        CardListRefusal::TooManyLines(lines) => t.get_numbers(
            "card-batch-error-too-many-lines",
            &[("lines", number(lines)), ("limit", number(MAX_LINES))],
        ),
    }
}

/// The patrons the card numbers find, in the list's order, and the numbers none answers.
async fn found(
    batches: Arc<dyn CardBatches>,
    actor: StaffId,
    list: &CardList,
) -> Result<(Vec<PatronId>, Vec<String>), Box<Response>> {
    let numbers = list.numbers.clone();
    let Ok(Ok(answered)) =
        tokio::task::spawn_blocking(move || batches.patrons_by_card(actor, &numbers)).await
    else {
        return Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response()));
    };
    let mut patrons = Vec::new();
    let mut not_found = Vec::new();
    for (line, patron) in list.numbers.iter().zip(answered) {
        match patron {
            Some(patron) => patrons.push(patron),
            None => not_found.push(line.clone()),
        }
    }
    Ok((patrons, not_found))
}

/// `POST /equipe/etiquetas/lotes/carteirinhas/{id}/adicionar`: appends the patrons the
/// pasted card numbers find, in the list's order, each line once, and keeps the numbers no
/// patron answers in the box (item 34).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(pasted): Form<Pasted>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &pasted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = CardBatchId(id);
    let t = &state.inner.i18n;
    let refused_with = |text: String, list: String| Shown {
        notices: vec![refused(text)],
        list,
        ..Shown::default()
    };
    let list = match CardList::read(&pasted.list) {
        Ok(list) => list,
        Err(refusal) => {
            let shown = refused_with(list_refusal(t, refusal), pasted.list);
            return page_with(&state, &session, batches, id, LAST_PAGE, shown).await;
        }
    };
    let (patrons, not_found) = match found(Arc::clone(&batches), session.identity.id, &list).await {
        Ok(found) => found,
        Err(response) => return *response,
    };
    let changed = if patrons.is_empty() {
        CardBatchChanged {
            batch: id,
            added: 0,
            removed: 0,
            gone: 0,
        }
    } else {
        let command = CardBatchCommand::Add { batch: id, patrons };
        match submit(&session, Arc::clone(&batches), command).await {
            Ok(Ok(CardBatchOutput::Changed(changed))) => changed,
            Ok(Err(CardBatchRefusal::UnknownBatch(_))) => {
                return StatusCode::NOT_FOUND.into_response();
            }
            Ok(Err(refusal)) => {
                let shown = refused_with(refusal_text(t, refusal), pasted.list);
                return page_with(&state, &session, batches, id, LAST_PAGE, shown).await;
            }
            // An addition never deletes.
            Ok(Ok(CardBatchOutput::Deleted(_) | CardBatchOutput::Printed)) => {
                return StatusCode::SERVICE_UNAVAILABLE.into_response();
            }
            Err(response) => return *response,
        }
    };
    let shown = Shown {
        list: not_found.join("\n"),
        added: Some(BatchAdded {
            summary: added_summary(t, changed),
            repeated: (list.repeated > 0).then(|| {
                t.get_numbers("label-batch-repeated", &[("count", number(list.repeated))])
            }),
            not_found,
        }),
        ..Shown::default()
    };
    page_with(&state, &session, batches, id, LAST_PAGE, shown).await
}

/// The entries checked on the form, and the page it was on.
fn chosen(fields: &[(String, String)]) -> Option<(BTreeSet<CardEntryId>, usize)> {
    let mut entries = BTreeSet::new();
    let mut page = 1;
    for (name, value) in fields {
        match name.as_str() {
            "entry" => {
                entries.insert(CardEntryId(value.parse().ok()?));
            }
            "pagina" => page = value.parse().ok()?,
            _ => {}
        }
    }
    Some((entries, page))
}

/// What a removal did, in words.
fn removed_notice(t: &I18n, changed: CardBatchChanged, duplicates: bool) -> Notice {
    let text = if duplicates && changed.removed == 0 {
        t.get("card-batch-no-duplicates")
    } else {
        let key = if duplicates {
            "card-batch-duplicates-removed"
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

/// Opens the print form with the patrons of the checked entries of page `page`, in batch
/// order (item 40); with none checked, the page says to check some first.
async fn print_checked(
    state: &AppState,
    session: &ActiveSession,
    batches: Arc<dyn CardBatches>,
    id: CardBatchId,
    page: usize,
    entries: &BTreeSet<CardEntryId>,
) -> Response {
    let shown = match read(Arc::clone(&batches), id, page).await {
        Ok(shown) => shown,
        Err(response) => return *response,
    };
    let patrons: Vec<i64> = shown
        .entries
        .iter()
        .filter(|entry| entries.contains(&entry.entry))
        .map(|entry| entry.patron.0)
        .collect();
    if patrons.is_empty() {
        let notice = refused(state.inner.i18n.get("label-batches-error-nothing"));
        let shown = Shown {
            notices: vec![notice],
            ..Shown::default()
        };
        return page_with(state, session, batches, id, page, shown).await;
    }
    Redirect::to(&crate::card_print::listed_url(patrons)).into_response()
}

/// `POST /equipe/etiquetas/lotes/carteirinhas/{id}/entradas`: prints the checked entries,
/// removes the checked entries, removes the repeated ones, or moves the checked ones one
/// place up or down (items 36 and 40).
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
    let batch = CardBatchId(id);
    if field("action") == Some("print") {
        return print_checked(&state, &session, batches, batch, page, &entries).await;
    }
    let listed = || entries.iter().copied().collect::<Vec<_>>();
    let command = match field("action") {
        Some("remove") => CardBatchCommand::Remove {
            batch,
            entries: listed(),
        },
        Some("duplicates") => CardBatchCommand::RemoveDuplicates { batch },
        Some(way @ ("up" | "down")) => CardBatchCommand::Move {
            batch,
            entries: listed(),
            direction: if way == "up" {
                Direction::Up
            } else {
                Direction::Down
            },
        },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    let moving = matches!(command, CardBatchCommand::Move { .. });
    let duplicates = matches!(command, CardBatchCommand::RemoveDuplicates { .. });
    let t = &state.inner.i18n;
    let shown = match submit(&session, Arc::clone(&batches), command).await {
        // A move keeps the entries checked, so they can be moved again (item 36).
        Ok(Ok(CardBatchOutput::Changed(_))) if moving => Shown {
            selected: entries,
            ..Shown::default()
        },
        Ok(Ok(CardBatchOutput::Changed(changed))) => Shown {
            notices: vec![removed_notice(t, changed, duplicates)],
            ..Shown::default()
        },
        Ok(Err(CardBatchRefusal::UnknownBatch(_))) => {
            return StatusCode::NOT_FOUND.into_response();
        }
        Ok(Err(refusal)) => Shown {
            notices: vec![refused(refusal_text(t, refusal))],
            ..Shown::default()
        },
        // Only Delete deletes, and only Print prints.
        Ok(Ok(CardBatchOutput::Deleted(_) | CardBatchOutput::Printed)) => {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        }
        Err(response) => return *response,
    };
    page_with(&state, &session, batches, batch, page, shown).await
}
