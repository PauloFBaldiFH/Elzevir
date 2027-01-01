// SPDX-License-Identifier: GPL-3.0-or-later
//! The review of every row a recipe has still to write, in Staff (ADR 0048,
//! items 1 to 3; spec `import-recipe.md`, "Reviewing everything at once").
//! It goes on in the server whether or not the browser waits for it, and its
//! page is read again until it ends. Once confirmed, everything is written the
//! same way (items 5 to 11).
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::import::batches::{BatchCommand, BatchError, BatchReply};
use elzevir_app::import::recipe::confirm::{ConfirmedReport, RowStop, Said, Standing};
use elzevir_app::import::recipe::whole::{EndedReview, LISTED, LastReview, Whole};
use elzevir_app::import::recipe::write::{OnMatch, PageReview};
use elzevir_web_templates::{
    I18n, ImportView, RecipeAgain, RecipeWholeEnded, RecipeWholeState, RecipeWholeView,
    ReviewExtent, WholeConfirmed, WholeWriting,
};
use serde::Deserialize;

use super::recipe_links::link_roles;
use super::recipes::{matching_name, present_page, untitled_rows, write_submission};
use super::{AppState, ImportSession, join, tokens_match};
use crate::patrons::shown;
use crate::tasks;

/// How long the button waits for the review before it shows how far it is.
const WAIT: Duration = Duration::from_secs(5);

/// The reviews that go on in this server, by batch, and why one failed until
/// its page has said so.
#[derive(Clone, Default)]
pub(super) struct Reviewing(Arc<Mutex<BTreeMap<String, Option<BatchError>>>>);

enum Work {
    /// None goes on.
    Quiet,
    GoingOn,
    Failed(BatchError),
}

impl Reviewing {
    /// Marks the review of `batch` as going on; `false` when it already is.
    fn start(&self, batch: &str) -> bool {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(all.get(batch), Some(None)) {
            return false;
        }
        all.insert(batch.to_owned(), None);
        true
    }

    fn end(&self, batch: &str, failure: Option<BatchError>) {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if failure.is_some() {
            all.insert(batch.to_owned(), failure);
        } else {
            all.remove(batch);
        }
    }

    /// How the review of `batch` stands; a failure is told once.
    fn standing(&self, batch: &str) -> Work {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match all.remove(batch) {
            None => Work::Quiet,
            Some(None) => {
                all.insert(batch.to_owned(), None);
                Work::GoingOn
            }
            Some(Some(failure)) => Work::Failed(failure),
        }
    }
}

pub(super) fn address(batch: &str) -> String {
    format!("/equipe/acervo/importar/{batch}/receita/conferencia")
}

/// Starts the review of every row that is left and shows its page.
pub(super) async fn start(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    begin(&state, &session, id, form, false).await
}

/// Writes everything the review with the stamp in the form went through, or
/// goes on with it, and shows its page.
pub(super) async fn confirm(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    begin(&state, &session, id, form, true).await
}

/// Reviews everything that is left or, with the stamp of that review,
/// writes it.
async fn begin(
    state: &AppState,
    session: &ImportSession,
    id: String,
    form: Vec<(String, String)>,
    writes: bool,
) -> Response {
    let csrf = form
        .iter()
        .find(|(key, _)| key == "csrf")
        .map(|(_, value)| value.as_str());
    if !session.can_inventory_sources()
        || !csrf.is_some_and(|csrf| tokens_match(&session.active.csrf, csrf))
    {
        return session.error(state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let form = match write_submission(form) {
        Ok(form) if form.request.approval.is_some() == writes => form,
        Ok(_) => {
            return session.failure(state, BatchError::Invalid("invalid recipe form".into()));
        }
        Err(error) => return session.failure(state, BatchError::Invalid(error)),
    };
    let reviewing = session.imports.reviewing.clone();
    if reviewing.start(&id) {
        let review = session.start(BatchCommand::RecipeWhole(
            id.clone(),
            form.revision,
            Box::new(form.request),
            0,
        ));
        let batch = id.clone();
        // On its own, so that it ends the mark also when the browser leaves.
        let work = tokio::spawn(async move {
            let done = join(review).await;
            reviewing.end(&batch, done.err());
        });
        // Out of time, it goes on and the page says how far it is.
        drop(tokio::time::timeout(WAIT, work).await);
    }
    Redirect::to(&address(&id)).into_response()
}

/// The button that stops the writing.
#[derive(Debug, Deserialize)]
pub(super) struct StopForm {
    #[serde(default)]
    csrf: String,
}

/// Stops the confirmed import before its next part and shows its page.
pub(super) async fn stop(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<StopForm>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    match session.run(BatchCommand::StopRecipe(id.clone())).await {
        Ok(_) => Redirect::to(&address(&id)).into_response(),
        Err(error) => session.failure(&state, error),
    }
}

/// The page of the lists asked for, from 1.
#[derive(Debug, Deserialize)]
pub(super) struct PageQuery {
    pagina: Option<u64>,
}

/// How far the review is, or what it found.
pub(super) async fn show(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Query(query): Query<PageQuery>,
) -> Response {
    if !session.can_inventory_sources() {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    // Asked before reading: one that ends in between shows as going on once more.
    let going_on = match session.imports.reviewing.standing(&id) {
        Work::Failed(failure) => return session.failure(&state, failure),
        Work::GoingOn => true,
        Work::Quiet => false,
    };
    let page = query.pagina.unwrap_or(1).max(1);
    let listed = u64::try_from(LISTED).unwrap_or(u64::MAX);
    let from = (page - 1).saturating_mul(listed);
    let last = match session
        .run(BatchCommand::LastRecipeWhole(id.clone(), from))
        .await
    {
        Ok(BatchReply::LastRecipeWhole(last)) => last,
        Err(error) => return session.failure(&state, error),
        Ok(_) => {
            return session.error(
                &state,
                StatusCode::SERVICE_UNAVAILABLE,
                "import-unavailable",
                None,
            );
        }
    };
    let shown = match (going_on, last) {
        (true, LastReview::Midway(done, of)) => RecipeWholeState::GoingOn { done, of },
        (true, LastReview::Ended(ended)) if let Some(at) = written(&ended) => {
            RecipeWholeState::Writing(at)
        }
        // Its first pages are not read yet, or it is about to end.
        (true, _) => RecipeWholeState::GoingOn { done: 0, of: 0 },
        (false, LastReview::Midway(..)) => RecipeWholeState::Interrupted,
        (false, LastReview::Absent) => {
            return Redirect::to(&format!("/equipe/acervo/importar/{id}")).into_response();
        }
        (false, LastReview::Ended(ended)) => {
            let t = session.translations(&state);
            let backup = backup(&state, t).await;
            let ended = match confirmed(t, &id, page, *ended) {
                Ok(Confirmation::Came(confirmed)) => {
                    let view = RecipeWholeView {
                        url: address(&id),
                        batch: id,
                        state: RecipeWholeState::Confirmed(confirmed),
                    };
                    let view = ImportView::RecipeWhole(view);
                    return session.page(&state, view, StatusCode::OK, None, None);
                }
                Ok(Confirmation::None(ended)) => ended,
                Err(error) => return session.failure(&state, error),
            };
            match present(t, id.clone(), page, *ended) {
                Ok(Some(mut found)) => {
                    found.backup = backup;
                    RecipeWholeState::Ended(Box::new(found))
                }
                Ok(None) => RecipeWholeState::Stale,
                Err(error) => return session.failure(&state, error),
            }
        }
    };
    let view = RecipeWholeView {
        url: address(&id),
        batch: id,
        state: shown,
    };
    session.page(
        &state,
        ImportView::RecipeWhole(view),
        StatusCode::OK,
        None,
        None,
    )
}

/// When the last backup was made; nothing where the server cannot say.
async fn backup(state: &AppState, t: &I18n) -> Option<String> {
    let last = tasks::last_backup(state).await?;
    Some(last.map_or_else(
        || t.get("import-recipe-whole-no-backup"),
        |day| t.get_with("import-recipe-whole-backup", "last", &shown(t, day)),
    ))
}

/// Shapes a review that ended; `None` when it no longer answers for what is left.
fn present(
    t: &I18n,
    batch: String,
    page: u64,
    ended: EndedReview,
) -> Result<Option<RecipeWholeEnded>, BatchError> {
    let EndedReview {
        revision,
        request,
        review,
        confirmed: _,
    } = ended;
    let Some(found) = review else {
        return Ok(None);
    };
    let unreadable = || BatchError::Unavailable("cannot write the canonical recipe".into());
    let canonical = request.recipe.canonical().map_err(|_| unreadable())?;
    let canonical = String::from_utf8(canonical).map_err(|_| unreadable())?;
    let whole = found.review;
    let confirmable = whole.confirmable();
    let (longest, refused) = lengths(&whole);
    let (shown, previous_url, next_url) = paging(t, &batch, page, longest);
    let spread = whole
        .spread
        .into_iter()
        .map(|one| (one.row, one.record.work_title))
        .collect();
    let counts = &whole.review.counts;
    // A record for each row is one also for the rows that match.
    let created = match request.on_match {
        OnMatch::Keep => counts.new,
        OnMatch::Create => counts.new + counts.matched,
    };
    let confirm =
        confirmable.then(|| t.get_numbers("import-recipe-whole-confirm", &[("count", created)]));
    let mut write = present_page(
        batch,
        revision,
        canonical,
        (
            request.matching,
            request.on_match,
            request.allow_missing_barcode,
        ),
        &link_roles(&request.recipe),
        PageReview {
            review: whole.review,
            recipe_sha256: found.recipe_sha256,
            stamp: found.stamp,
            written: None,
        },
    );
    write.extent = ReviewExtent::Whole;
    Ok(Some(RecipeWholeEnded {
        write,
        verdict: if confirmable {
            t.get("import-recipe-whole-ready")
        } else {
            t.get_numbers("import-recipe-whole-refused", &[("count", refused)])
        },
        confirm,
        backup: None,
        shown,
        spread,
        previous_url,
        next_url,
    }))
}

/// How many rows the longest list has, and how many rows are refused.
fn lengths(whole: &Whole) -> (u64, u64) {
    let titles = &whole.review.counts;
    let mut longest = titles.differs.max(titles.refused).max(titles.untitled);
    let mut refused = titles.refused;
    if let Some(items) = &whole.review.items {
        longest = longest.max(items.counts.differs).max(items.counts.refused);
        refused += items.counts.refused;
    }
    (longest, refused)
}

/// How far a confirmed import that is being written is.
fn written(ended: &EndedReview) -> Option<WholeWriting> {
    let confirmation = &ended.confirmed.as_ref()?.confirmation;
    let count = |rows: usize| u64::try_from(rows).unwrap_or(u64::MAX);
    (confirmation.standing == Standing::Writing).then(|| WholeWriting {
        done: count(confirmation.committed),
        of: count(confirmation.total),
    })
}

enum Confirmation {
    /// The review was not confirmed.
    None(Box<EndedReview>),
    /// What came of it.
    Came(Box<WholeConfirmed>),
}

/// Shapes what came of a confirmed import that is not being written now.
fn confirmed(
    t: &I18n,
    batch: &str,
    page: u64,
    mut ended: EndedReview,
) -> Result<Confirmation, BatchError> {
    let (Some(review), Some(report)) = (&ended.review, ended.confirmed.take()) else {
        return Ok(Confirmation::None(Box::new(ended)));
    };
    let ConfirmedReport {
        confirmation: at,
        changes,
    } = report;
    let request = &ended.request;
    let unreadable = || BatchError::Unavailable("cannot write the canonical recipe".into());
    let canonical = request.recipe.canonical().map_err(|_| unreadable())?;
    let count = |rows: usize| u64::try_from(rows).unwrap_or(u64::MAX);
    let far = |key: &str, row: u64| {
        let numbers = [
            ("done", count(at.committed)),
            ("of", count(at.total)),
            ("row", row),
        ];
        t.get_numbers(key, &numbers)
    };
    let standing = match at.standing {
        Standing::Done => t.get("import-recipe-whole-done"),
        Standing::Asked => far("import-recipe-whole-asked", 0),
        Standing::Writing => far("import-recipe-whole-broken", 0),
        Standing::Row(stopped) => far(
            match stopped.why {
                RowStop::Deleted => "import-recipe-whole-row-deleted",
                RowStop::Refused => "import-recipe-whole-row-refused",
            },
            stopped.row,
        ),
    };
    let untitled = review.review.review.counts.untitled;
    let (shown, previous_url, next_url) = paging(t, batch, page, at.changed.max(untitled));
    Ok(Confirmation::Came(Box::new(WholeConfirmed {
        standing,
        done: at.standing == Standing::Done,
        goes_on: matches!(at.standing, Standing::Asked | Standing::Writing),
        review_again: matches!(at.standing, Standing::Row(_)),
        import: at
            .import
            .map(|number| (number, format!("{}/{number}", crate::past_imports::PATH))),
        changed: (at.changed > 0)
            .then(|| t.get_numbers("import-recipe-whole-changed", &[("count", at.changed)])),
        changes: changes
            .iter()
            .map(|one| (one.row, one.item_row, said_key(one.said), said_key(one.was)))
            .collect(),
        left_out: (untitled > 0)
            .then(|| t.get_numbers("import-recipe-untitled-done", &[("count", untitled)])),
        untitled: untitled_rows(&review.review.review.untitled),
        again: RecipeAgain {
            revision: ended.revision,
            canonical: String::from_utf8(canonical).map_err(|_| unreadable())?,
            matching: matching_name(request.matching),
            create: request.on_match == OnMatch::Create,
            without_barcode: request.allow_missing_barcode,
            stamp: review.stamp.clone(),
        },
        shown,
        previous_url,
        next_url,
    })))
}

const fn said_key(said: Said) -> &'static str {
    match said {
        Said::New => "import-recipe-whole-as-new",
        Said::Imported => "import-recipe-whole-as-imported",
        Said::Differs => "import-recipe-whole-as-differs",
        Said::Matched => "import-recipe-whole-as-matched",
    }
}

/// Which rows of lists whose longest has `longest` are on `page`, when there
/// are more than one shows, and the addresses of the pages beside it.
fn paging(
    t: &I18n,
    batch: &str,
    page: u64,
    longest: u64,
) -> (Option<String>, Option<String>, Option<String>) {
    let listed = u64::try_from(LISTED).unwrap_or(u64::MAX);
    let to = |page: u64| format!("{}?pagina={page}", address(batch));
    let positions = [
        ("first", (page - 1).saturating_mul(listed) + 1),
        ("last", page.saturating_mul(listed).min(longest)),
    ];
    (
        (longest > listed).then(|| t.get_numbers("import-recipe-whole-shown", &positions)),
        (page > 1).then(|| to(page - 1)),
        (page < longest.div_ceil(listed)).then(|| to(page + 1)),
    )
}
