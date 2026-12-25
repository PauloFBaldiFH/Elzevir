// SPDX-License-Identifier: GPL-3.0-or-later
//! The Card batches tab of labels and cards and the screen of one card batch
//! (docs/specs/circulation/patron-cards.md, items 32 to 37). A card batch shows patrons'
//! names, so building and changing one needs the permission that opens patron records
//! (circulation or patrons), not the Labels and cards one (item 37).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::card_batches::{
    CardBatchCommand, CardBatchError, CardBatchId, CardBatchOutput, CardBatchPage,
    CardBatchRefusal, CardBatchSummary, CardBatches, MAX_ENTRIES, MAX_PRINT,
};
use elzevir_app::label_batches::MAX_DESCRIPTION;
use elzevir_web_templates::{
    BatchAdded, BatchPageLink, BatchRow, CardBatchEntryRow, I18n, Notice, StaffCardBatch,
    StaffCardBatchNew, StaffCardBatches,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::label_batches::{filtered, moment, stamp};
use crate::patron_sight::Elsewhere;
use crate::print_adjustments::tabs;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of card batches, a tab of labels and cards (item 37).
pub(crate) const LIST: &str = "/equipe/etiquetas/lotes/carteirinhas";

/// The card batch pages (items 36 and 37).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/novo",
            get(new).post(add),
        )
        .route(
            "/equipe/etiquetas/lotes/carteirinhas/{id}",
            get(show).post(change),
        )
        .merge(crate::card_batch_entries::routes())
        .merge(crate::card_batch_ways::routes())
        .merge(crate::card_print::routes())
        .merge(crate::card_print_defaults::routes())
}

/// Whether the operator may build and print card batches (item 37).
pub(crate) fn keeps_card_batches(state: &AppState, session: &ActiveSession) -> bool {
    state.card_batches.is_some() && crate::patrons::sees_patrons(session)
}

/// The signed-in operator who opens patron records, and the store, or the answer that
/// ends the request (item 37).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn CardBatches>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(batches) = state.card_batches.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !crate::patrons::sees_patrons(&session) {
        return Err(Box::new(StatusCode::FORBIDDEN.into_response()));
    }
    Ok((session, batches))
}

pub(crate) fn page_of(id: CardBatchId) -> String {
    format!("{LIST}/{}", id.0)
}

pub(crate) fn entries_text(t: &I18n, entries: usize) -> String {
    t.get_numbers(
        "label-batches-entries",
        &[("entries", u64::try_from(entries).unwrap_or(u64::MAX))],
    )
}

/// One batch in the list (item 37).
fn row(state: &AppState, t: &I18n, batch: &CardBatchSummary) -> BatchRow {
    BatchRow {
        url: page_of(batch.id),
        number: batch.id.0,
        description: batch.description.clone().unwrap_or_default(),
        entries: entries_text(t, batch.entries),
        changed_by: batch.changed_by.clone().unwrap_or_default(),
        changed: moment(state, t, &batch.changed_at),
    }
}

/// Query string of the list: the filter, the number of the batch just deleted and what
/// saving the card printing defaults did.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    filtro: Option<String>,
    apagado: Option<i64>,
    /// `salvos`, or the refusal's message key (item 45).
    padroes: Option<String>,
}

/// `GET /equipe/etiquetas/lotes/carteirinhas` (item 37).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ListParams>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let reading = Arc::clone(&batches);
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || reading.card_batches()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let defaults = crate::card_print_defaults::shown_defaults(&state, &session, batches).await;
    let t = &state.inner.i18n;
    let filter = params.filtro.unwrap_or_default();
    let mut notices: Vec<Notice> = params
        .apagado
        .map(|number| ok(t.get_with("card-batches-deleted", "number", &number.to_string())))
        .into_iter()
        .collect();
    notices.extend(
        params
            .padroes
            .as_deref()
            .and_then(|outcome| crate::card_print_defaults::notice(t, outcome)),
    );
    render(&StaffCardBatches {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        any: !stored.is_empty(),
        rows: stored
            .iter()
            .filter(|batch| filtered(batch.id.0, batch.description.as_deref(), &filter))
            .map(|batch| row(&state, t, batch))
            .collect(),
        csrf: &session.csrf,
        defaults,
        filter,
    })
}

/// The form of a new batch, or of a description being saved.
#[derive(Deserialize)]
pub(crate) struct Posted {
    csrf: String,
    #[serde(default)]
    description: String,
    action: Option<String>,
}

/// The description as typed: none when blank.
fn description(posted: &Posted) -> Option<String> {
    let trimmed = posted.description.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// What a refusal says (item 36).
pub(crate) fn refusal_text(t: &I18n, refusal: CardBatchRefusal) -> String {
    let number = |count: usize| u64::try_from(count).unwrap_or(u64::MAX);
    match refusal {
        CardBatchRefusal::UnknownBatch(_) => t.get("label-batches-error-gone"),
        CardBatchRefusal::TooMany { has, adding } => t.get_numbers(
            "card-batches-error-too-many",
            &[
                ("has", number(has)),
                ("adding", number(adding)),
                ("limit", number(MAX_ENTRIES)),
            ],
        ),
        CardBatchRefusal::DescriptionTooLong => t.get_numbers(
            "label-batches-error-description",
            &[("limit", number(MAX_DESCRIPTION))],
        ),
        CardBatchRefusal::NothingChosen => t.get("label-batches-error-nothing"),
        CardBatchRefusal::TooManyCards(cards) => t.get_numbers(
            "card-print-error-too-many",
            &[("cards", number(cards)), ("limit", number(MAX_PRINT))],
        ),
    }
}

/// Applies `command` as the operator.
pub(crate) async fn submit(
    session: &ActiveSession,
    batches: Arc<dyn CardBatches>,
    command: CardBatchCommand,
) -> Result<Result<CardBatchOutput, CardBatchRefusal>, Box<Response>> {
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || batches.change_card_batch(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(CardBatchError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

fn new_page(
    t: &I18n,
    session: &ActiveSession,
    notices: Vec<Notice>,
    description: String,
) -> Response {
    render(&StaffCardBatchNew {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices,
        description,
        limit: MAX_DESCRIPTION,
    })
}

/// `GET /equipe/etiquetas/lotes/carteirinhas/novo` (item 37).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => new_page(&state.inner.i18n, &session, Vec::new(), String::new()),
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/lotes/carteirinhas/novo`: creates an empty batch and opens it
/// (item 32).
async fn add(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let command = CardBatchCommand::Create {
        description: description(&posted),
        patrons: Vec::new(),
    };
    match submit(&session, batches, command).await {
        Ok(Ok(CardBatchOutput::Changed(changed))) => {
            Redirect::to(&page_of(changed.batch)).into_response()
        }
        Ok(Err(refusal)) => {
            let t = &state.inner.i18n;
            let notices = vec![refused(refusal_text(t, refusal))];
            new_page(t, &session, notices, posted.description)
        }
        // A creation never answers anything else.
        Ok(Ok(CardBatchOutput::Deleted(_) | CardBatchOutput::Printed)) => {
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
        Err(response) => *response,
    }
}

/// Query string of a batch: the page and what was just done.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    pagina: Option<usize>,
    salvo: Option<u8>,
    /// How many patrons a way in added, and how many were gone (item 35).
    adicionados: Option<usize>,
    ausentes: Option<usize>,
}

/// Reads page `page` of a batch: 404 when there is none.
pub(crate) async fn read(
    batches: Arc<dyn CardBatches>,
    id: CardBatchId,
    page: usize,
) -> Result<CardBatchPage, Box<Response>> {
    match tokio::task::spawn_blocking(move || batches.card_batch(id, page)).await {
        Ok(Ok(Some(batch))) => Ok(batch),
        Ok(Ok(None)) => Err(Box::new(StatusCode::NOT_FOUND.into_response())),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

/// What the batch screen shows besides the batch.
#[derive(Default)]
pub(crate) struct Shown {
    pub(crate) notices: Vec<Notice>,
    /// The description typed before a refusal.
    pub(crate) description: Option<String>,
    pub(crate) confirm_delete: bool,
    /// The entries left checked, after a move (item 36).
    pub(crate) selected: std::collections::BTreeSet<elzevir_app::card_batches::CardEntryId>,
    /// The paste box: the card numbers no patron answered, for correction (item 34).
    pub(crate) list: String,
    /// What the last addition by list did.
    pub(crate) added: Option<BatchAdded>,
}

/// An expiry date as the language writes it, or as stored when it does not read.
fn expiry(t: &I18n, stored: Option<&str>) -> String {
    let stored = stored.unwrap_or_default();
    stored
        .parse::<jiff::civil::Date>()
        .map_or_else(|_| stored.to_owned(), |day| crate::patrons::shown(t, day))
}

fn page_links(url: &str, batch: &CardBatchPage) -> Vec<BatchPageLink> {
    let pages = batch.pages();
    if pages < 2 {
        return Vec::new();
    }
    (1..=pages)
        .map(|page| BatchPageLink {
            url: format!("{url}?pagina={page}"),
            number: page,
            current: page == batch.page,
        })
        .collect()
}

pub(crate) async fn batch_page(
    state: &AppState,
    session: &ActiveSession,
    batch: &CardBatchPage,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let named = batch.entries.iter().map(|entry| entry.patron).collect();
    let elsewhere = match Elsewhere::among(state, session, named).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
    let id = batch.batch.id;
    let url = page_of(id);
    render(&StaffCardBatch {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices: shown.notices,
        title: t.get_with("card-batch-title", "number", &id.0.to_string()),
        description: shown
            .description
            .unwrap_or_else(|| batch.batch.description.clone().unwrap_or_default()),
        limit: MAX_DESCRIPTION,
        created: stamp(
            state,
            "label-batch-created",
            &batch.created_at,
            batch.created_by.as_deref(),
        ),
        changed: stamp(
            state,
            "label-batch-changed",
            &batch.batch.changed_at,
            batch.batch.changed_by.as_deref(),
        ),
        count: entries_text(t, batch.batch.entries),
        entries: batch
            .entries
            .iter()
            .map(|entry| {
                let url = format!("/equipe/leitores/{}", entry.patron.0);
                let (name, url) = elsewhere.person(entry.patron, entry.name.clone(), url);
                let known = |text: String| if url.is_some() { text } else { String::new() };
                CardBatchEntryRow {
                    entry: entry.entry.0,
                    checked: shown.selected.contains(&entry.entry),
                    position: entry.position,
                    card_number: elsewhere.card(entry.patron, entry.card_number.clone()),
                    category: known(entry.category.clone().unwrap_or_default()),
                    branch: entry.branch.clone().unwrap_or_default(),
                    expires: known(expiry(t, entry.expires_on.as_deref())),
                    name,
                    url,
                }
            })
            .collect(),
        pages: page_links(&url, batch),
        page: batch.page,
        confirm_delete: shown.confirm_delete,
        list: shown.list,
        added: shown.added,
        url,
    })
}

/// `GET /equipe/etiquetas/lotes/carteirinhas/{id}` (item 36).
async fn show(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ShowParams>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    // After a way in, the batch opens at its last page, where the patrons went.
    let last = if params.adicionados.is_some() {
        usize::MAX
    } else {
        1
    };
    let batch = match read(batches, CardBatchId(id), params.pagina.unwrap_or(last)).await {
        Ok(batch) => batch,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let count = |value: usize| u64::try_from(value).unwrap_or(u64::MAX);
    let mut notices: Vec<Notice> = params
        .salvo
        .map(|_| ok(t.get("label-batch-saved")))
        .into_iter()
        .collect();
    if let Some(added) = params.adicionados {
        notices.push(ok(
            t.get_numbers("label-batch-added", &[("count", count(added))])
        ));
    }
    if let Some(gone) = params.ausentes.filter(|gone| *gone > 0) {
        notices.push(refused(
            t.get_numbers("card-batch-gone", &[("count", count(gone))]),
        ));
    }
    let shown = Shown {
        notices,
        ..Shown::default()
    };
    batch_page(&state, &session, &batch, shown).await
}

/// `POST /equipe/etiquetas/lotes/carteirinhas/{id}`: saves the description, or deletes
/// the batch on the second click (item 36).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(posted): Form<Posted>,
) -> Response {
    let (session, batches) = match open(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&session.csrf, &posted.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let id = CardBatchId(id);
    let command = match posted.action.as_deref() {
        Some("describe") => CardBatchCommand::Describe {
            batch: id,
            description: description(&posted),
        },
        Some("delete") => {
            let batch = match read(batches, id, 1).await {
                Ok(batch) => batch,
                Err(response) => return *response,
            };
            let shown = Shown {
                confirm_delete: true,
                ..Shown::default()
            };
            return batch_page(&state, &session, &batch, shown).await;
        }
        Some("delete-confirmed") => CardBatchCommand::Delete { batch: id },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match submit(&session, Arc::clone(&batches), command).await {
        Ok(Ok(CardBatchOutput::Deleted(gone))) => {
            Redirect::to(&format!("{LIST}?apagado={}", gone.0)).into_response()
        }
        Ok(Ok(CardBatchOutput::Changed(_))) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        // Describing or deleting never prints.
        Ok(Ok(CardBatchOutput::Printed)) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Ok(Err(CardBatchRefusal::UnknownBatch(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            let batch = match read(batches, id, 1).await {
                Ok(batch) => batch,
                Err(response) => return *response,
            };
            let shown = Shown {
                notices: vec![refused(refusal_text(&state.inner.i18n, refusal))],
                description: Some(posted.description),
                ..Shown::default()
            };
            batch_page(&state, &session, &batch, shown).await
        }
        Err(response) => *response,
    }
}
