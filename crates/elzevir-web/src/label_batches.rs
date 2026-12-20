// SPDX-License-Identifier: GPL-3.0-or-later
//! The Batches tab of labels and cards and the screen of one batch
//! (docs/specs/catalog/labels.md, items 54 to 58). Building and changing batches needs the
//! cataloguing permission, not the Labels and cards one (item 58).

use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use elzevir_app::label_batches::{
    BatchPage, BatchSummary, EntryId, LabelBatchCommand, LabelBatchError, LabelBatchId,
    LabelBatchOutput, LabelBatchRefusal, LabelBatches, MAX_DESCRIPTION,
};
use elzevir_app::staff::Permission;
use elzevir_web_templates::{
    BatchAdded, BatchEntryRow, BatchPageLink, BatchRow, I18n, Notice, StaffLabelBatch,
    StaffLabelBatchNew, StaffLabelBatches,
};
use serde::Deserialize;

use crate::circulation::{ok, refused};
use crate::print_adjustments::tabs;
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::staff::current_session;
use crate::{AppState, render};

/// The list of batches, the first tab of labels and cards (item 58).
pub(crate) const LIST: &str = "/equipe/etiquetas/lotes";

/// The batch pages (items 57 and 58).
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route(LIST, get(list))
        .route("/equipe/etiquetas/lotes/novo", get(new).post(add))
        .route("/equipe/etiquetas/lotes/{id}", get(show).post(change))
        .merge(crate::label_batch_entries::routes())
        .merge(crate::label_batch_ways::routes())
        .merge(crate::label_print::routes())
        .merge(crate::label_ranges::routes())
        .merge(crate::quick_labels::routes())
        .merge(crate::label_print_defaults::routes())
}

/// Whether the operator may build and print batches (item 58).
pub(crate) fn keeps_batches(state: &AppState, session: &ActiveSession) -> bool {
    state.label_batches.is_some() && session.identity.can(Permission::Cataloguing)
}

/// The signed-in operator with cataloguing and the store, or the answer that ends the
/// request (item 58).
pub(crate) fn open(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(ActiveSession, Arc<dyn LabelBatches>), Box<Response>> {
    let Some(session) = current_session(state, headers) else {
        return Err(Box::new(Redirect::to("/equipe/login").into_response()));
    };
    let Some(batches) = state.label_batches.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    if !session.identity.can(Permission::Cataloguing) {
        return Err(Box::new(crate::refusal::lacks(&[Permission::Cataloguing])));
    }
    Ok((session, batches))
}

pub(crate) fn page_of(id: LabelBatchId) -> String {
    format!("{LIST}/{}", id.0)
}

/// A moment stored in UTC, in the library's time zone, as the language writes it.
pub(crate) fn moment(state: &AppState, t: &I18n, stored: &str) -> String {
    stored.parse::<jiff::Timestamp>().map_or_else(
        |_| stored.to_owned(),
        |at| {
            let zoned = at.to_zoned(state.inner.config.time_zone.clone());
            format!(
                "{} {}",
                crate::patrons::shown(t, zoned.date()),
                zoned.strftime("%H:%M")
            )
        },
    )
}

/// "Created on … by …", or without the login when the account is gone.
pub(crate) fn stamp(state: &AppState, key: &str, stored: &str, who: Option<&str>) -> String {
    let t = &state.inner.i18n;
    let when = moment(state, t, stored);
    match who {
        Some(who) => t.get_texts(key, &[("when", &when), ("who", who)]),
        None => t.get_with(&format!("{key}-unknown"), "when", &when),
    }
}

/// One batch in the list (item 58).
fn row(state: &AppState, t: &I18n, batch: &BatchSummary) -> BatchRow {
    BatchRow {
        url: page_of(batch.id),
        number: batch.id.0,
        description: batch.description.clone().unwrap_or_default(),
        entries: t.get_numbers(
            "label-batches-entries",
            &[("entries", u64::try_from(batch.entries).unwrap_or(u64::MAX))],
        ),
        changed_by: batch.changed_by.clone().unwrap_or_default(),
        changed: moment(state, t, &batch.changed_at),
    }
}

/// Whether `batch` matches the filter typed on the page: its number, or words of its
/// description without regard to case (item 58).
fn matches(batch: &BatchSummary, filter: &str) -> bool {
    filtered(batch.id.0, batch.description.as_deref(), filter)
}

/// Whether a batch numbered `number` with `description` matches the filter typed on the
/// page; card batches filter the same way (patron-cards.md, item 37).
pub(crate) fn filtered(number: i64, description: Option<&str>, filter: &str) -> bool {
    let filter = filter.trim();
    if filter.is_empty() || number.to_string() == filter {
        return true;
    }
    let description = description.unwrap_or_default().to_lowercase();
    filter
        .to_lowercase()
        .split_whitespace()
        .all(|word| description.contains(word))
}

/// Query string of the list: the filter and the number of the batch just deleted.
#[derive(Deserialize)]
pub(crate) struct ListParams {
    filtro: Option<String>,
    apagado: Option<i64>,
    /// A barcode the one-Item label did not find (item 66).
    sem_exemplar: Option<String>,
    /// A barcode the one-Item label could not print for want of defaults.
    sem_padroes: Option<String>,
    /// What saving the printing defaults did: `salvos`, or the refusal's message key.
    padroes: Option<String>,
}

/// The notice of what saving the printing defaults did (item 65). Only a refusal key of
/// the labels pages is shown, so the query cannot put other words on the page.
fn defaults_notice(t: &I18n, outcome: &str) -> Option<Notice> {
    if outcome == "salvos" {
        return Some(ok(t.get("label-print-defaults-saved")));
    }
    let known = (outcome.starts_with("label-") || outcome.starts_with("print-"))
        && outcome.contains("-error-")
        && t.has(outcome);
    known.then(|| refused(t.get(outcome)))
}

/// `GET /equipe/etiquetas/lotes` (item 58).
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
    let Ok(Ok(stored)) = tokio::task::spawn_blocking(move || reading.label_batches()).await else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let defaults = crate::label_print_defaults::shown_defaults(&state, &session, batches).await;
    let t = &state.inner.i18n;
    let filter = params.filtro.unwrap_or_default();
    let mut notices: Vec<Notice> = params
        .apagado
        .map(|number| ok(t.get_with("label-batches-deleted", "number", &number.to_string())))
        .into_iter()
        .collect();
    if let Some(barcode) = &params.sem_exemplar {
        notices.push(refused(t.get_with(
            "label-one-not-found",
            "barcode",
            barcode,
        )));
    }
    if params.sem_padroes.is_some() {
        notices.push(refused(t.get("label-one-no-defaults")));
    }
    notices.extend(
        params
            .padroes
            .as_deref()
            .and_then(|outcome| defaults_notice(t, outcome)),
    );
    render(&StaffLabelBatches {
        t,
        tabs: tabs(t, &session, LIST),
        notices,
        any: !stored.is_empty(),
        rows: stored
            .iter()
            .filter(|batch| matches(batch, &filter))
            .map(|batch| row(&state, t, batch))
            .collect(),
        one_barcode: params
            .sem_exemplar
            .or(params.sem_padroes)
            .unwrap_or_default(),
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

/// What a refusal says (item 57).
pub(crate) fn refusal_text(t: &I18n, refusal: LabelBatchRefusal) -> String {
    match refusal {
        LabelBatchRefusal::UnknownBatch(_) => t.get("label-batches-error-gone"),
        LabelBatchRefusal::TooMany { has, adding } => t.get_numbers(
            "label-batches-error-too-many",
            &[
                ("has", u64::try_from(has).unwrap_or(u64::MAX)),
                ("adding", u64::try_from(adding).unwrap_or(u64::MAX)),
            ],
        ),
        LabelBatchRefusal::DescriptionTooLong => t.get_numbers(
            "label-batches-error-description",
            &[("limit", u64::try_from(MAX_DESCRIPTION).unwrap_or(u64::MAX))],
        ),
        LabelBatchRefusal::NothingChosen => t.get("label-batches-error-nothing"),
    }
}

/// Applies `command` as the operator.
pub(crate) async fn submit(
    session: &ActiveSession,
    batches: Arc<dyn LabelBatches>,
    command: LabelBatchCommand,
) -> Result<Result<LabelBatchOutput, LabelBatchRefusal>, Box<Response>> {
    let actor = session.identity.id;
    match tokio::task::spawn_blocking(move || batches.change_label_batch(actor, command)).await {
        Ok(Ok(output)) => Ok(Ok(output)),
        Ok(Err(LabelBatchError::Refused(refusal))) => Ok(Err(refusal)),
        Ok(Err(_)) | Err(_) => Err(Box::new(StatusCode::SERVICE_UNAVAILABLE.into_response())),
    }
}

fn new_page(
    t: &I18n,
    session: &ActiveSession,
    notices: Vec<Notice>,
    description: String,
) -> Response {
    render(&StaffLabelBatchNew {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices,
        description,
        limit: MAX_DESCRIPTION,
    })
}

/// `GET /equipe/etiquetas/lotes/novo` (item 58).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    match open(&state, &headers) {
        Ok((session, _)) => new_page(&state.inner.i18n, &session, Vec::new(), String::new()),
        Err(response) => *response,
    }
}

/// `POST /equipe/etiquetas/lotes/novo`: creates an empty batch and opens it (item 54).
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
    let command = LabelBatchCommand::Create {
        description: description(&posted),
        items: Vec::new(),
    };
    match submit(&session, batches, command).await {
        Ok(Ok(LabelBatchOutput::Changed(changed))) => {
            Redirect::to(&page_of(changed.batch)).into_response()
        }
        Ok(Err(refusal)) => {
            let t = &state.inner.i18n;
            let notices = vec![refused(refusal_text(t, refusal))];
            new_page(t, &session, notices, posted.description)
        }
        // A creation never answers anything else.
        Ok(Ok(LabelBatchOutput::Deleted(_))) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(response) => *response,
    }
}

/// Query string of a batch: the page and what was just done.
#[derive(Deserialize)]
pub(crate) struct ShowParams {
    pagina: Option<usize>,
    salvo: Option<u8>,
    /// Entries just added by a way in (item 56): the page opens at its end.
    adicionados: Option<usize>,
}

/// Reads page `page` of a batch: 404 when there is none.
pub(crate) async fn read(
    batches: Arc<dyn LabelBatches>,
    id: LabelBatchId,
    page: usize,
) -> Result<BatchPage, Box<Response>> {
    match tokio::task::spawn_blocking(move || batches.label_batch(id, page)).await {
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
    /// The entries left checked, after a move (item 57).
    pub(crate) selected: BTreeSet<EntryId>,
    /// The list box: the lines no Item answered, for correction (item 55).
    pub(crate) list: String,
    /// Whether the list holds Item numbers.
    pub(crate) numbers: bool,
    /// What the last addition by list did.
    pub(crate) added: Option<BatchAdded>,
}

pub(crate) fn batch_page(
    state: &AppState,
    session: &ActiveSession,
    batch: &BatchPage,
    shown: Shown,
) -> Response {
    let t = &state.inner.i18n;
    let id = batch.batch.id;
    let url = page_of(id);
    let pages = batch.pages();
    let links = if pages > 1 {
        (1..=pages)
            .map(|page| BatchPageLink {
                url: format!("{url}?pagina={page}"),
                number: page,
                current: page == batch.page,
            })
            .collect()
    } else {
        Vec::new()
    };
    render(&StaffLabelBatch {
        t,
        csrf: &session.csrf,
        tabs: tabs(t, session, LIST),
        notices: shown.notices,
        title: t.get_with("label-batch-title", "number", &id.0.to_string()),
        url,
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
        count: t.get_numbers(
            "label-batches-entries",
            &[(
                "entries",
                u64::try_from(batch.batch.entries).unwrap_or(u64::MAX),
            )],
        ),
        entries: batch
            .entries
            .iter()
            .map(|entry| BatchEntryRow {
                entry: entry.entry.0,
                checked: shown.selected.contains(&entry.entry),
                position: entry.position,
                title: entry.title.clone(),
                call_number: entry.call_number.clone().unwrap_or_default(),
                barcode: entry.barcode.clone().unwrap_or_default(),
                item_type: entry.item_type.clone().unwrap_or_default(),
                branch: entry.branch.clone().unwrap_or_default(),
            })
            .collect(),
        pages: links,
        page: batch.page,
        confirm_delete: shown.confirm_delete,
        list: shown.list,
        numbers: shown.numbers,
        added: shown.added,
    })
}

/// `GET /equipe/etiquetas/lotes/{id}` (item 57).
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
    let page = params.pagina.unwrap_or(if params.adicionados.is_some() {
        usize::MAX
    } else {
        1
    });
    let batch = match read(batches, LabelBatchId(id), page).await {
        Ok(batch) => batch,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let mut notices: Vec<Notice> = params
        .salvo
        .map(|_| ok(t.get("label-batch-saved")))
        .into_iter()
        .collect();
    if let Some(added) = params.adicionados {
        let count = u64::try_from(added).unwrap_or(u64::MAX);
        notices.push(ok(t.get_numbers("label-batch-added", &[("count", count)])));
    }
    let shown = Shown {
        notices,
        ..Shown::default()
    };
    batch_page(&state, &session, &batch, shown)
}

/// `POST /equipe/etiquetas/lotes/{id}`: saves the description, or deletes the batch on
/// the second click (item 57).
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
    let id = LabelBatchId(id);
    let t = &state.inner.i18n;
    let command = match posted.action.as_deref() {
        Some("describe") => LabelBatchCommand::Describe {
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
            return batch_page(&state, &session, &batch, shown);
        }
        Some("delete-confirmed") => LabelBatchCommand::Delete { batch: id },
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };
    match submit(&session, Arc::clone(&batches), command).await {
        Ok(Ok(LabelBatchOutput::Deleted(gone))) => {
            Redirect::to(&format!("{LIST}?apagado={}", gone.0)).into_response()
        }
        Ok(Ok(LabelBatchOutput::Changed(_))) => {
            Redirect::to(&format!("{}?salvo=1", page_of(id))).into_response()
        }
        Ok(Err(LabelBatchRefusal::UnknownBatch(_))) => StatusCode::NOT_FOUND.into_response(),
        Ok(Err(refusal)) => {
            let batch = match read(batches, id, 1).await {
                Ok(batch) => batch,
                Err(response) => return *response,
            };
            let shown = Shown {
                notices: vec![refused(refusal_text(t, refusal))],
                description: Some(posted.description),
                ..Shown::default()
            };
            batch_page(&state, &session, &batch, shown)
        }
        Err(response) => *response,
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::label_batches::{BatchSummary, LabelBatchId};

    use super::matches;

    fn batch(number: i64, description: Option<&str>) -> BatchSummary {
        BatchSummary {
            id: LabelBatchId(number),
            description: description.map(str::to_owned),
            entries: 0,
            changed_at: String::new(),
            changed_by: None,
        }
    }

    #[test]
    fn the_filter_finds_a_number_or_every_word_of_the_description() {
        let donation = batch(12, Some("Doação da Escola Fictícia"));
        assert!(matches(&donation, ""));
        assert!(matches(&donation, " 12 "));
        assert!(matches(&donation, "escola DOAÇÃO"));
        assert!(!matches(&donation, "escola 2025"));
        assert!(!matches(&donation, "1"));
        assert!(!matches(&batch(3, None), "doação"));
    }
}
