// SPDX-License-Identifier: GPL-3.0-or-later
//! Changing many patrons at once: the list of batches, the form with its preview, one
//! batch and its undoing (docs/specs/circulation/patron-batches.md; task W2-23).

use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Form, Router};
use elzevir_app::patron_batches::{
    BATCH_PAGE, BatchId, BatchPage, BatchRow, ChangedPatron, Obstacle, PatronBatches, PatronChange,
    Preview, change_all, undo_all,
};
use elzevir_app::patrons::{PatronDesk, PatronDeskError, PatronRefusal};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::category_ages::AgeSide;
use elzevir_domain::patron::PatronCategoryId;
use elzevir_web_templates::{
    Notice, PatronBatchForm, PatronBatchLine, PatronBatchPreview, PatronBatchRow, StaffPatronBatch,
    StaffPatronBatchNew, StaffPatronBatches,
};
use jiff::Timestamp;
use jiff::civil::Date;
use serde::Deserialize;

use crate::circulation::money;
use crate::desk_registration::{opens_record, patron_url};
use crate::patron_batch_change::{Library, Names, NewForm, Wanted, refusal_text, side_name};
use crate::patron_form::manages;
use crate::patron_form_rules::category_move;
use crate::patron_sight::Elsewhere;
use crate::patrons::{failed, full_name, open, shown, today};
use crate::security::tokens_match;
use crate::session::ActiveSession;
use crate::{AppState, render};

const LIST: &str = "/equipe/leitores/lotes";

/// The page of a new batch.
pub(crate) const NEW: &str = "/equipe/leitores/lotes/novo";

/// What another page fills in when it opens a new batch, which is still a form nobody sent
/// (item 5).
#[derive(Default)]
pub(crate) struct Filled {
    pub branch: Option<BranchId>,
    /// The end of the enrolment, from one day to another.
    pub ends: Option<(Date, Date)>,
    pub category: Option<PatronCategoryId>,
    /// The side of the ages of the category
    /// (docs/specs/circulation/category-ages.md, item 11).
    pub ages: Option<AgeSide>,
    /// The category the patrons go to.
    pub new_category: Option<PatronCategoryId>,
}

impl Filled {
    /// The address of the page with these fields.
    pub(crate) fn address(&self) -> String {
        let mut address = format!("{NEW}?way=filter");
        let mut fill = |name: &str, value: String| {
            address.push('&');
            address.push_str(name);
            address.push('=');
            address.push_str(&value);
        };
        if let Some(branch) = self.branch {
            fill("branch", branch.0.to_string());
        }
        if let Some((from, to)) = self.ends {
            fill("from", from.to_string());
            fill("to", to.to_string());
        }
        if let Some(category) = self.category {
            fill("category", category.0.to_string());
        }
        if let Some(side) = self.ages {
            fill("ages", side_name(side).to_owned());
        }
        if let Some(category) = self.new_category {
            fill("what", "category".to_owned());
            fill("new_category", category.0.to_string());
        }
        address
    }
}

/// Most digits of a card number shown back as "not found", and most of those numbers: the
/// rest is a count.
const NOT_FOUND_SHOWN: usize = 100;

/// The routes of the batches of patrons.
pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/leitores/lotes", get(list))
        .route(NEW, get(new).post(change))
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
    let Some(batches) = state.batches.patrons.clone() else {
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

/// Reads the names of what a batch changes, and what `work` reads beside them.
async fn with_names<T: Send + 'static>(
    state: &AppState,
    opened: &Opened,
    work: impl FnOnce(&dyn PatronBatches) -> Result<T, PatronDeskError> + Send + 'static,
) -> Result<(Names, T), Response> {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let desk = Arc::clone(&opened.desk);
    let batches = Arc::clone(&opened.batches);
    blocking(move || {
        let done = work(&*batches)?;
        Ok((Names::read(&*desk, &*catalog)?, done))
    })
    .await
}

/// Query string of the pages.
#[derive(Default, Deserialize)]
pub(crate) struct PageQuery {
    /// The page, from 1.
    pub(crate) pagina: Option<usize>,
    /// `1` after the change, `2` after the undoing.
    pub(crate) feito: Option<u8>,
}

impl PageQuery {
    pub(crate) fn page(&self) -> usize {
        self.pagina.unwrap_or(1).max(1)
    }
}

/// The addresses of the pages around `page`.
pub(crate) fn around(base: &str, page: usize, total: usize) -> (Option<String>, Option<String>) {
    let to = |page: usize| format!("{base}?pagina={page}");
    (
        (page > 1).then(|| to(page - 1)),
        (page < total.div_ceil(BATCH_PAGE)).then(|| to(page + 1)),
    )
}

pub(crate) fn count(number: usize) -> u64 {
    u64::try_from(number).unwrap_or(u64::MAX)
}

/// `GET /equipe/leitores/lotes` (item 17).
async fn list(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<PageQuery>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let page = query.page();
    let read = with_names(&state, &opened, move |batches| batches.batches(page));
    let (names, (rows, total)) = match read.await {
        Ok(found) => found,
        Err(response) => return response,
    };
    let t = &state.inner.i18n;
    let (previous_url, next_url) = around(LIST, page, total);
    render(&StaffPatronBatches {
        t,
        summary: t.get_numbers("patron-batches-found", &[("count", count(total))]),
        rows: rows.iter().map(|row| line(&state, &names, row)).collect(),
        previous_url,
        next_url,
    })
}

/// The moment and the account, when it still exists.
pub(crate) fn about(state: &AppState, at: Timestamp, who: Option<&String>) -> String {
    let at = at.to_zoned(state.inner.config.time_zone.clone());
    let moment = crate::patrons::moment_text(&state.inner.i18n, at.datetime());
    match who {
        Some(who) => format!("{moment} · {who}"),
        None => moment,
    }
}

fn line(state: &AppState, names: &Names, row: &BatchRow) -> PatronBatchLine {
    let t = &state.inner.i18n;
    let key = match (row.undone.is_some(), row.finished) {
        (true, _) => "patron-batch-state-undone",
        (false, true) => "patron-batch-state-done",
        (false, false) => "patron-batch-state-stopped",
    };
    PatronBatchLine {
        id: row.id.0,
        change: names.change(t, &row.change),
        about: about(state, row.started_at, row.author.as_ref()),
        state: t.get_numbers(key, &[("changed", row.changed), ("asked", row.asked)]),
    }
}

fn patron_rows(
    state: &AppState,
    (session, elsewhere): (&ActiveSession, &Elsewhere),
    names: &Names,
    change: &PatronChange,
    patrons: Vec<ChangedPatron>,
) -> Vec<PatronBatchRow> {
    let t = &state.inner.i18n;
    let opens = opens_record(state, session);
    patrons
        .into_iter()
        .map(|patron| {
            let (name, url) = elsewhere.person(
                patron.patron,
                full_name(&patron.surname, patron.first_name.as_deref()),
                patron_url(patron.patron, opens),
            );
            let value = |stored: &String| match url {
                Some(_) => names.value(t, change, stored),
                None => "—".to_owned(),
            };
            PatronBatchRow {
                before: value(&patron.before),
                after: value(&patron.after),
                since: patron.since.as_ref().filter(|_| url.is_some()).map(value),
                cardnumber: elsewhere.card(patron.patron, patron.cardnumber),
                name,
                url,
            }
        })
        .collect()
}

/// What came of a form: why nothing was previewed or changed, and the preview.
#[derive(Default)]
struct Outcome {
    refused: Vec<String>,
    preview: Option<PatronBatchPreview>,
    status: StatusCode,
}

impl Outcome {
    fn refused(status: StatusCode, refused: Vec<String>) -> Self {
        Self {
            refused,
            preview: None,
            status,
        }
    }
}

/// The page of a new batch, with what was typed and what came of it.
fn new_page(
    state: &AppState,
    opened: &Opened,
    library: &Library<'_>,
    form: PatronBatchForm,
    outcome: Outcome,
) -> Response {
    let t = &state.inner.i18n;
    let named = |(id, name): (i64, &String)| (id, name.clone());
    let categories = &library.names.categories;
    let mut response = render(&StaffPatronBatchNew {
        t,
        csrf: &opened.session.csrf,
        form,
        categories: categories
            .iter()
            .map(|c| named((c.id.0, &c.name)))
            .collect(),
        offered: library
            .offered()
            .map(|c| {
                (
                    c.id.0,
                    crate::enrolment_fee::beside(t, c.name.clone(), c.fee),
                )
            })
            .collect(),
        branches: library.names.branches.clone(),
        year_from_now: shown(t, library.today.saturating_add(jiff::Span::new().years(1))),
        refused: outcome.refused,
        preview: outcome.preview,
    });
    *response.status_mut() = outcome.status;
    response
}

/// The library's side of the form, with the names already read.
async fn library<'a>(state: &AppState, names: &'a Names) -> Library<'a> {
    Library {
        names,
        waiting: crate::patron_registration::waiting_category(state).await,
        moves: category_move(state).await,
        today: today(state),
    }
}

/// `GET /equipe/leitores/lotes/novo`, empty or with the filter another list filled in
/// (item 5).
async fn new(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(filled): Query<Vec<(String, String)>>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let mut names = match with_names(&state, &opened, |_| Ok(())).await {
        Ok((names, ())) => names,
        Err(response) => return response,
    };
    names.categories = crate::enrolment_fee::charged_on_change(&state, names.categories).await;
    let library = library(&state, &names).await;
    let form = NewForm::from_pairs(filled).kept(&state.inner.i18n, &names, None);
    new_page(&state, &opened, &library, form, Outcome::default())
}

/// `POST /equipe/leitores/lotes/novo`: the preview, or the change when the button of the
/// preview sends the number it said (items 8 to 11).
async fn change(
    State(state): State<AppState>,
    headers: HeaderMap,
    Form(pairs): Form<Vec<(String, String)>>,
) -> Response {
    let opened = match opened(&state, &headers) {
        Ok(opened) => opened,
        Err(response) => return *response,
    };
    let form = NewForm::from_pairs(pairs);
    if !tokens_match(&opened.session.csrf, &form.csrf) {
        return StatusCode::FORBIDDEN.into_response();
    }
    let mut names = match with_names(&state, &opened, |_| Ok(())).await {
        Ok((names, ())) => names,
        Err(response) => return response,
    };
    names.categories = crate::enrolment_fee::charged_on_change(&state, names.categories).await;
    let library = library(&state, &names).await;
    let t = &state.inner.i18n;
    let page = |questions, outcome| {
        let form = form.kept(t, &names, questions);
        new_page(&state, &opened, &library, form, outcome)
    };
    // Another page sent the patrons, and nobody chose yet what to change (item 5).
    if form.only_patrons() {
        return page(None, Outcome::default());
    }
    let refuse = |questions, text| {
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        page(questions, Outcome::refused(status, vec![text]))
    };
    let (change, questions) = match form.change(t, &library) {
        Ok(Wanted::Ready(change, questions)) => (change, questions),
        Ok(Wanted::Ask(questions)) => return page(Some(questions), Outcome::default()),
        Err(text) => return refuse(None, text),
    };
    let choice = match form.choice(t, library.waiting) {
        Ok(choice) => choice,
        Err(text) => return refuse(questions, text),
    };
    let batches = Arc::clone(&opened.batches);
    let asked = change.clone();
    let day = today(&state);
    let actor = opened.session.identity.id;
    let preview = match blocking(move || batches.preview(actor, &choice, &asked, day)).await {
        Ok(Ok(preview)) => preview,
        Ok(Err(refusal)) => return refuse(questions, refusal_text(t, refusal)),
        Err(response) => return response,
    };
    let now = preview.changing.len();
    if form.seen != Some(now) || now == 0 {
        let moved = form.seen.map(|seen| {
            t.get_numbers(
                "patron-batch-moved",
                &[("seen", count(seen)), ("now", count(now))],
            )
        });
        let status = if moved.is_some() {
            StatusCode::CONFLICT
        } else {
            StatusCode::OK
        };
        let gone_next = match anonymized_next(&state, &opened, &change, &preview, day).await {
            Ok(count) => count,
            Err(response) => return response,
        };
        let mut preview = preview_of(&state, &opened.session, &names, &change, preview);
        if gone_next > 0 {
            let key = "patron-batch-anonymized-next";
            preview
                .counts
                .push(t.get_numbers(key, &[("count", count(gone_next))]));
        }
        let outcome = Outcome {
            refused: moved.into_iter().collect(),
            preview: Some(preview),
            status,
        };
        return page(questions, outcome);
    }
    match apply(&opened, preview, change).await {
        Ok(batch) => Redirect::to(&format!("{LIST}/{}?feito=1", batch.0)).into_response(),
        Err(refusal) => {
            // Slices that ended stay; the list says how many (item 4). What was deleted
            // meanwhile is the reason (edge case 8).
            let mut lines: Vec<_> = refusal
                .map(|refusal| t.get(refusal.message_key()))
                .into_iter()
                .collect();
            lines.push(t.get("patron-batch-stopped"));
            let status = refusal.map_or(StatusCode::SERVICE_UNAVAILABLE, |_| StatusCode::CONFLICT);
            page(questions, Outcome::refused(status, lines))
        }
    }
}

/// How many of the patrons the preview changes the next daily run would anonymize, because the
/// new end of their enrolment is older than the library keeps it (item 8a). Undoing the batch
/// does not bring their data back.
async fn anonymized_next(
    state: &AppState,
    opened: &Opened,
    change: &PatronChange,
    preview: &Preview,
    today: Date,
) -> Result<usize, Response> {
    let ends = match change {
        PatronChange::Expires(day) => Some(*day),
        PatronChange::Category(new) => new.expires,
        PatronChange::Branch(_) | PatronChange::Field(_) => None,
    };
    let days = state.inner.config.anonymize_expired_days;
    // Today's run has passed, so the next one looks tomorrow.
    let cutoff = today
        .tomorrow()
        .ok()
        .and_then(|day| crate::opac_reading_history::kept_from(day, days));
    let Some(cutoff) = cutoff.filter(|cutoff| ends.is_some_and(|ends| ends <= *cutoff)) else {
        return Ok(0);
    };
    let batches = Arc::clone(&opened.batches);
    let changing = preview.changing.clone();
    blocking(move || batches.would_be_anonymized(&changing, cutoff)).await
}

/// Changes the patrons of the preview; the refusal, if it was one, that stopped it.
async fn apply(
    opened: &Opened,
    preview: Preview,
    change: PatronChange,
) -> Result<BatchId, Option<PatronRefusal>> {
    let desk = Arc::clone(&opened.desk);
    let actor = opened.session.identity.id;
    let done = tokio::task::spawn_blocking(move || {
        change_all(&*desk, actor, &preview.changing, change, Timestamp::now())
    })
    .await;
    match done {
        Ok(Ok(Some(batch))) => Ok(batch),
        Ok(Err(PatronDeskError::Refused(refusal))) => Err(Some(refusal)),
        Ok(Ok(None) | Err(_)) | Err(_) => Err(None),
    }
}

fn preview_of(
    state: &AppState,
    session: &ActiveSession,
    names: &Names,
    change: &PatronChange,
    found: Preview,
) -> PatronBatchPreview {
    let t = &state.inner.i18n;
    let changing = found.changing.len();
    let mut counts = vec![t.get_numbers("patron-batch-changing", &[("count", count(changing))])];
    if found.right > 0 {
        counts.push(t.get_numbers("patron-batch-right", &[("count", count(found.right))]));
    }
    let field = match change {
        PatronChange::Field(new) => names.field_name(t, new.field),
        _ => String::new(),
    };
    for (obstacle, left) in &found.left_out {
        let key = match obstacle {
            Obstacle::OtherCategory => "patron-batch-left-category",
            Obstacle::Waiting => "patron-batch-left-waiting",
            Obstacle::Guarantor => "patron-batch-left-guarantor",
        };
        counts.push(t.get_count_and_texts(key, ("count", count(*left)), &[("field", &field)]));
    }
    if let PatronChange::Category(new) = change
        && found.outside_ages > 0
    {
        counts.push(t.get_count_and_texts(
            "patron-batch-outside-ages",
            ("count", count(found.outside_ages)),
            &[("category", &names.category(t, new.category))],
        ));
    }
    if let PatronChange::Category(new) = change
        && let Some(fee) = names.fee(new.category)
    {
        counts.push(t.get_with("patron-batch-fee", "amount", &money(t, fee)));
    }
    if found.gone > 0 {
        counts.push(t.get_numbers("patron-batch-gone-since", &[("count", count(found.gone))]));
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
        // The preview takes only patrons the account sees.
        rows: patron_rows(
            state,
            (session, &Elsewhere::default()),
            names,
            change,
            found.sample,
        ),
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
    let read = with_names(state, opened, move |batches| {
        batches.batch(BatchId(id), page)
    });
    let (names, found) = match read.await {
        Ok((names, Some(found))) => (names, found),
        Ok((_, None)) => return StatusCode::NOT_FOUND.into_response(),
        Err(response) => return response,
    };
    let BatchPage {
        batch,
        patrons,
        total,
        to_undo,
        changed_since,
    } = found;
    let ids = patrons.iter().map(|patron| patron.patron).collect();
    let elsewhere = match Elsewhere::among(state, &opened.session, ids).await {
        Ok(elsewhere) => elsewhere,
        Err(status) => return status.into_response(),
    };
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
        batch: line(state, &names, &batch),
        notice,
        undone,
        to_undo,
        changed_since: (changed_since > 0).then(|| {
            t.get_numbers(
                "patron-batch-changed-since",
                &[("count", count(changed_since))],
            )
        }),
        rows: patron_rows(
            state,
            (&opened.session, &elsewhere),
            &names,
            &batch.change,
            patrons,
        ),
        previous_url,
        next_url,
    });
    *response.status_mut() = status;
    response
}

/// The form of the undoing.
#[derive(Deserialize)]
pub(crate) struct UndoForm {
    pub(crate) csrf: String,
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
}
