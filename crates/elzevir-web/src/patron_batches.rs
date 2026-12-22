// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once: the list of batches, the form with its preview, one
//! batch and its undoing (docs/specs/circulation/patron-batches.md; task W2-23).

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, BatchPage, BatchRow, ChangedPatron, Choice, ChoiceRefusal, MAX_LIST,
    MAX_PATRONS, PatronBatches, PatronChange, PatronFilter, Preview, change_all, checked_choice,
    typed_cards, undo_all,
};
use elzevir_app::patrons::{PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_app::trail::{Part, PartChange, PatronPart};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{PatronCategoryId, PatronId};
use elzevir_web_templates::{
    I18n, Notice, PatronBatchForm, PatronBatchLine, PatronBatchPreview, PatronBatchRow,
    StaffPatronBatch, StaffPatronBatchNew, StaffPatronBatches,
};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::Deserialize;

use crate::desk_registration::{opens_record, patron_url};
use crate::patron_form::manages;
use crate::patrons::{failed, full_name, open, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const LIST: &str = "/equipe/leitores/lotes";

/// Most digits of a card number shown back as "not found", and most of those numbers: the
/// rest is a count.
const NOT_FOUND_SHOWN: usize = 100;

/// The routes of the batches of patrons.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/leitores/lotes", get(list))
        .route("/equipe/leitores/lotes/novo", get(new).post(change))
        .route("/equipe/leitores/lotes/{id}", get(batch))
        .route("/equipe/leitores/lotes/{id}/desfazer", post(undo))
}

/// The session, the desk and the batches, for who edits patrons.
struct Opened {
    session: ActiveSession,
    desk: Arc<dyn PatronDesk>,
    batches: Arc<dyn PatronBatches>,
}

fn opened(state: &AppState, headers: &HeaderMap) -> Result<Opened, Box<Response>> {
    let (session, desk) = open(state, headers, manages)?;
    let Some(batches) = state.patron_batches.clone() else {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    };
    Ok(Opened {
        session,
        desk,
        batches,
    })
}

/// Runs a reading or a writing of the store away from the async threads.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, PatronDeskError> + Send + 'static,
) -> Result<T, Response> {
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(done)) => Ok(done),
        Ok(Err(error)) => Err(failed(&error)),
        Err(_) => Err(StatusCode::SERVICE_UNAVAILABLE.into_response()),
    }
}

/// Query string of the pages.
#[derive(Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    pagina: Option<usize>,
    /// `1` after the change, `2` after the undoing.
    feito: Option<u8>,
}

impl PageQuery {
    fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }
}

/// The addresses of the pages around `page`.
fn around(base: &str, page: usize, total: usize) -> (Option<String>, Option<String>) {
    let to = |page: usize| format!("{base}?pagina={page}");
    (
        (page > 1).then(|| to(page - 1)),
        (page < total.div_ceil(BATCH_PAGE)).then(|| to(page + 1)),
    )
}

fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

/// `GET /equipe/leitores/lotes` (item 17).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let Opened { batches, .. } = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.page();
    let (rows, total) = match blocking(move || batches.batches(page)).await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(LIST, page, total);
    render(&StaffPatronBatches {
        t,
        summary: t.get_numbers("patron-batches-found", &[("count", count(total))]),
        rows: rows.iter().map(|row| line(&state, row)).collect(),
        previous_url,
        next_url,
    })
}

/// A stored value as the screens write it.
fn value(t: &I18n, change: PatronChange, stored: &str) -> String {
    match change {
        PatronChange::Expires(_) => stored
            .parse::<Date>()
            .map_or_else(|_| stored.to_owned(), |day| shown(t, day)),
    }
}

fn change_text(t: &I18n, change: PatronChange) -> String {
    match change {
        PatronChange::Expires(day) => {
            t.get_with("patron-batch-change-expires", "day", &shown(t, day))
        }
    }
}

/// The moment and the account, when it still exists.
fn about(state: &AppState, at: Timestamp, who: Option<&String>) -> String {
    let at = at.to_zoned(state.inner.config.time_zone.clone());
    let moment = format!(
        "{} {}",
        shown(&state.inner.i18n, at.date()),
        at.strftime("%H:%M")
    );
    match who {
        Some(who) => format!("{moment} · {who}"),
        None => moment,
    }
}

fn line(state: &AppState, row: &BatchRow) -> PatronBatchLine {
    let t = &state.inner.i18n;
    let key = match (row.undone.is_some(), row.finished) {
        (true, _) => "patron-batch-state-undone",
        (false, true) => "patron-batch-state-done",
        (false, false) => "patron-batch-state-stopped",
    };
    PatronBatchLine {
        id: row.id.0,
        change: change_text(t, row.change),
        about: about(state, row.started_at, row.author.as_ref()),
        state: t.get_numbers(key, &[("changed", row.changed), ("asked", row.asked)]),
    }
}

fn patron_rows(
    state: &AppState,
    session: &ActiveSession,
    change: PatronChange,
    patrons: Vec<ChangedPatron>,
) -> Vec<PatronBatchRow> {
    let t = &state.inner.i18n;
    let opens = opens_record(state, session);
    patrons
        .into_iter()
        .map(|patron| PatronBatchRow {
            url: patron_url(patron.patron, opens),
            name: full_name(&patron.surname, patron.first_name.as_deref()),
            cardnumber: patron.cardnumber,
            before: value(t, change, &patron.before),
            after: value(t, change, &patron.after),
            since: patron.since.map(|stored| value(t, change, &stored)),
        })
        .collect()
}

/// The posted form of a new batch; the button of the preview adds `seen`.
#[derive(Deserialize)]
pub(crate) struct NewForm {
    csrf: String,
    #[serde(default)]
    way: String,
    #[serde(default)]
    cards: String,
    #[serde(default)]
    category: String,
    #[serde(default)]
    branch: String,
    #[serde(default)]
    from: String,
    #[serde(default)]
    to: String,
    #[serde(default)]
    expires: String,
    /// How many patrons the preview said would change (item 11).
    seen: Option<usize>,
}

/// A typed date: none when empty.
fn day(text: &str) -> Result<Option<Date>, &'static str> {
    match text.trim() {
        "" => Ok(None),
        typed => typed
            .parse()
            .map(Some)
            .map_err(|_| "patron-batch-error-date"),
    }
}

/// A chosen row of a list: none when empty.
fn chosen(text: &str) -> Result<Option<i64>, &'static str> {
    match text.trim() {
        "" => Ok(None),
        typed => typed
            .parse()
            .map(Some)
            .map_err(|_| "patron-batch-error-form"),
    }
}

impl NewForm {
    fn kept(&self) -> PatronBatchForm {
        PatronBatchForm {
            by_filter: self.way == "filter",
            cards: self.cards.clone(),
            category: chosen(&self.category).ok().flatten(),
            branch: chosen(&self.branch).ok().flatten(),
            from: self.from.clone(),
            to: self.to.clone(),
            expires: self.expires.clone(),
        }
    }

    /// The choice and the change, or the text of what is wrong.
    fn read(
        &self,
        t: &I18n,
        waiting: Option<PatronCategoryId>,
    ) -> Result<(Choice, PatronChange), String> {
        let plain = |key: &'static str| t.get(key);
        let choice = if self.way == "filter" {
            Choice::Filter(PatronFilter {
                category: chosen(&self.category).map_err(plain)?.map(PatronCategoryId),
                branch: chosen(&self.branch).map_err(plain)?.map(BranchId),
                expires_from: day(&self.from).map_err(plain)?,
                expires_to: day(&self.to).map_err(plain)?,
                waiting,
            })
        } else {
            Choice::Cards(typed_cards(&self.cards))
        };
        let choice = checked_choice(choice).map_err(|refusal| refusal_text(t, refusal))?;
        let Some(expires) = day(&self.expires).map_err(plain)? else {
            return Err(plain("patron-batch-error-no-date"));
        };
        Ok((choice, PatronChange::Expires(expires)))
    }
}

/// The fact, the limit and what to do.
fn refusal_text(t: &I18n, refusal: ChoiceRefusal) -> String {
    match refusal {
        ChoiceRefusal::Empty => t.get("patron-batch-error-empty"),
        ChoiceRefusal::ListTooLong(found) => t.get_numbers(
            "patron-batch-error-list",
            &[("count", count(found)), ("limit", count(MAX_LIST))],
        ),
        ChoiceRefusal::TooMany(found) => t.get_numbers(
            "patron-batch-error-many",
            &[("count", count(found)), ("limit", count(MAX_PATRONS))],
        ),
    }
}

/// The page of a new batch, with what was typed and what came of it.
async fn new_page(
    state: &AppState,
    opened: &Opened,
    form: PatronBatchForm,
    refused: Vec<String>,
    preview: Option<PatronBatchPreview>,
    status: StatusCode,
) -> Response {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let desk = Arc::clone(&opened.desk);
    let lists = blocking(move || {
        let codes = catalog
            .codes()
            .map_err(|error| PatronDeskError::Unavailable(error.to_string()))?;
        Ok((desk.categories()?, codes.branches))
    });
    let (categories, branches) = match lists.await {
        Ok(lists) => lists,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let now = today(state);
    let mut response = render(&StaffPatronBatchNew {
        t,
        csrf: &opened.session.csrf,
        form,
        categories: categories
            .into_iter()
            .map(|category| (category.id.0, category.name))
            .collect(),
        branches: branches
            .into_iter()
            .map(|branch| (branch.id.0, branch.name))
            .collect(),
        year_from_now: shown(t, now.saturating_add(jiff::Span::new().years(1))),
        refused,
        preview,
    });
    *response.status_mut() = status;
    response
}

/// `GET /equipe/leitores/lotes/novo` (item 5).
async fn new(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let form = PatronBatchForm::default();
    new_page(&state, &opened, form, Vec::new(), None, StatusCode::OK).await
}

/// `POST /equipe/leitores/lotes/novo`: the preview, or the change when the button of the
/// preview sends the number it said (items 8 to 11).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(form): Form<NewForm>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let t = &state.inner.i18n;
    let refuse = |text: String| {
        let kept = form.kept();
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        new_page(&state, &opened, kept, vec![text], None, status)
    };
    let waiting = state
        .registration
        .as_ref()
        .map(|registration| registration.offer.category);
    let (choice, change) = match form.read(t, waiting) {
        Ok(read) => read,
        Err(text) => return refuse(text).await,
    };
    let batches = Arc::clone(&opened.batches);
    let preview = match blocking(move || batches.preview(&choice, &change)).await {
        Ok(Ok(preview)) => preview,
        Ok(Err(refusal)) => return refuse(refusal_text(t, refusal)).await,
        Err(response) => return response,
    };
    let Some(seen) = form.seen else {
        let shown = preview_of(&state, &opened.session, change, preview);
        let kept = form.kept();
        return new_page(
            &state,
            &opened,
            kept,
            Vec::new(),
            Some(shown),
            StatusCode::OK,
        )
        .await;
    };
    if seen != preview.changing.len() || seen == 0 {
        let moved = t.get_numbers(
            "patron-batch-moved",
            &[
                ("seen", count(seen)),
                ("now", count(preview.changing.len())),
            ],
        );
        let shown = preview_of(&state, &opened.session, change, preview);
        let kept = form.kept();
        let status = StatusCode::CONFLICT;
        return new_page(&state, &opened, kept, vec![moved], Some(shown), status).await;
    }
    let desk = Arc::clone(&opened.desk);
    let actor = opened.session.identity.id;
    let done = tokio::task::spawn_blocking(move || {
        change_all(&*desk, actor, &preview.changing, change, Timestamp::now())
    })
    .await;
    match done {
        Ok(Ok(Some(batch))) => Redirect::to(&format!("{LIST}/{}?feito=1", batch.0)).into_response(),
        // Slices that ended stay; the list says how many (item 4).
        _ => {
            let stopped = vec![t.get("patron-batch-stopped")];
            let status = StatusCode::SERVICE_UNAVAILABLE;
            new_page(&state, &opened, form.kept(), stopped, None, status).await
        }
    }
}

fn preview_of(
    state: &AppState,
    session: &ActiveSession,
    change: PatronChange,
    found: Preview,
) -> PatronBatchPreview {
    let t = &state.inner.i18n;
    let changing = found.changing.len();
    let mut counts = vec![t.get_numbers("patron-batch-changing", &[("count", count(changing))])];
    if found.right > 0 {
        counts.push(t.get_numbers("patron-batch-right", &[("count", count(found.right))]));
    }
    let unknown = found.not_found.len();
    if unknown > NOT_FOUND_SHOWN {
        counts.push(t.get_numbers("patron-batch-unknown", &[("count", count(unknown))]));
    }
    let shown = (changing > found.sample.len()).then(|| {
        t.get_numbers(
            "patron-batch-shown",
            &[
                ("shown", count(found.sample.len())),
                ("total", count(changing)),
            ],
        )
    });
    PatronBatchPreview {
        changing,
        counts,
        not_found: found.not_found.into_iter().take(NOT_FOUND_SHOWN).collect(),
        rows: patron_rows(state, session, change, found.sample),
        shown,
    }
}

/// `GET /equipe/leitores/lotes/{id}` (item 14).
async fn batch(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(query): Query<PageQuery>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let t = &state.inner.i18n;
    let notice = match query.feito {
        Some(1) => Some("patron-batch-done"),
        Some(2) => Some("patron-batch-undone-now"),
        _ => None,
    }
    .map(|key| Notice {
        refused: false,
        text: t.get(key),
    });
    batch_page(&state, &opened, id, query.page(), notice, StatusCode::OK).await
}

async fn batch_page(
    state: &AppState,
    opened: &Opened,
    id: i64,
    page: usize,
    notice: Option<Notice>,
    status: StatusCode,
) -> Response {
    let batches = Arc::clone(&opened.batches);
    let found = match blocking(move || batches.batch(BatchId(id), page)).await {
        Ok(Some(found)) => found,
        Ok(None) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let BatchPage {
        batch,
        patrons,
        total,
        to_undo,
        changed_since,
    } = found;
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(&format!("{LIST}/{id}"), page, total);
    let undone = batch.undone.as_ref().map(|(at, who)| {
        t.get_with(
            "patron-batch-undone",
            "about",
            &about(state, *at, who.as_ref()),
        )
    });
    let mut response = render(&StaffPatronBatch {
        t,
        csrf: &opened.session.csrf,
        batch: line(state, &batch),
        notice,
        undone,
        to_undo,
        changed_since: (changed_since > 0).then(|| {
            t.get_numbers(
                "patron-batch-changed-since",
                &[("count", count(changed_since))],
            )
        }),
        rows: patron_rows(state, &opened.session, batch.change, patrons),
        previous_url,
        next_url,
    });
    *response.status_mut() = status;
    response
}

/// The form of the undoing.
#[derive(Deserialize)]
pub(crate) struct UndoForm {
    csrf: String,
}

/// `POST /equipe/leitores/lotes/{id}/desfazer` (items 18 to 20).
async fn undo(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(form): Form<UndoForm>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let desk = Arc::clone(&opened.desk);
    let actor = opened.session.identity.id;
    let done =
        tokio::task::spawn_blocking(move || undo_all(&*desk, actor, BatchId(id), Timestamp::now()))
            .await;
    match done {
        Ok(Ok(_)) => Redirect::to(&format!("{LIST}/{id}?feito=2")).into_response(),
        // Someone else undid it first (edge case 7).
        Ok(Err(PatronDeskError::Refused(refusal @ PatronRefusal::BatchUndone))) => {
            let notice = Notice {
                refused: true,
                text: state.inner.i18n.get(refusal.message_key()),
            };
            let status = StatusCode::CONFLICT;
            batch_page(&state, &opened, id, 1, Some(notice), status).await
        }
        Ok(Err(PatronDeskError::Refused(PatronRefusal::UnknownBatch))) => {
            StatusCode::NOT_FOUND.into_response()
        }
        Ok(Err(error)) => failed(&error),
        Err(_) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
    }
}

/// What each batch changed in the patron, for their History (item 15).
///
/// # Errors
/// When storage fails.
pub(crate) fn history_changes(
    batches: &dyn PatronBatches,
    patron: PatronId,
) -> Result<BTreeMap<i64, PartChange>, PatronDeskError> {
    Ok(batches
        .changes_of(patron)?
        .into_iter()
        .map(|(batch, change, before, after)| {
            let part = match change {
                PatronChange::Expires(_) => PatronPart::Expires,
            };
            let change = PartChange {
                part: Part::Patron(part),
                values: Some((before, after)),
            };
            (batch.0, change)
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_around_stop_at_the_ends() {
        assert_eq!(around("/l", 1, BATCH_PAGE), (None, None));
        assert_eq!(
            around("/l", 2, 3 * BATCH_PAGE),
            (
                Some("/l?pagina=1".to_owned()),
                Some("/l?pagina=3".to_owned())
            )
        );
    }

    #[test]
    fn an_empty_field_is_none_and_a_bad_one_is_refused() {
        assert_eq!(day(" "), Ok(None));
        assert!(day("31/12/2027").is_err());
        assert_eq!(chosen("7"), Ok(Some(7)));
        assert!(chosen("x").is_err());
    }
}
