// SPDX-License-Identifier: GPL-3.0-or-later
//! The review of every row a recipe has still to write, in Staff (ADR 0048,
//! items 1 to 3; spec `import-recipe.md`, "Reviewing everything at once").
//! It goes on in the server whether or not the browser waits for it, and its
//! page is read again until it ends.
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use axum::extract::{Form, Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use elzevir_app::import::batches::{BatchCommand, BatchError, BatchReply};
use elzevir_app::import::recipe::whole::{EndedReview, LISTED, LastReview, Whole};
use elzevir_app::import::recipe::write::PageReview;
use elzevir_web_templates::{
    I18n, ImportView, RecipeWholeEnded, RecipeWholeState, RecipeWholeView, ReviewExtent,
};
use serde::Deserialize;

use super::recipe_links::link_roles;
use super::recipes::{present_page, write_submission};
use super::{AppState, ImportSession, join, tokens_match};
use crate::patrons::shown;
use crate::tasks;

/// How long the button waits for the review before it shows how far it is.
const WAIT: Duration = Duration::from_secs(5);

/// The reviews that go on in this server, by batch, and why one failed until
/// its page has said so.
#[derive(Clone, Default)]
pub(super) struct Reviewing(Arc<Mutex<BTreeMap<String, Option<BatchError>>>>);

enum Standing {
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
    fn standing(&self, batch: &str) -> Standing {
        let mut all = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        match all.remove(batch) {
            None => Standing::Quiet,
            Some(None) => {
                all.insert(batch.to_owned(), None);
                Standing::GoingOn
            }
            Some(Some(failure)) => Standing::Failed(failure),
        }
    }
}

fn address(batch: &str) -> String {
    format!("/equipe/acervo/importar/{batch}/receita/conferencia")
}

/// Starts the review of every row that is left and shows its page.
pub(super) async fn start(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let csrf = form
        .iter()
        .find(|(key, _)| key == "csrf")
        .map(|(_, value)| value.as_str());
    if !session.can_inventory_sources()
        || !csrf.is_some_and(|csrf| tokens_match(&session.active.csrf, csrf))
    {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let form = match write_submission(form) {
        Ok(form) if form.request.approval.is_none() => form,
        Ok(_) => {
            return session.failure(&state, BatchError::Invalid("invalid recipe form".into()));
        }
        Err(error) => return session.failure(&state, BatchError::Invalid(error)),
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
        Standing::Failed(failure) => return session.failure(&state, failure),
        Standing::GoingOn => true,
        Standing::Quiet => false,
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
        // Its first pages are not read yet, or it is about to end.
        (true, _) => RecipeWholeState::GoingOn { done: 0, of: 0 },
        (false, LastReview::Midway(..)) => RecipeWholeState::Interrupted,
        (false, LastReview::Absent) => {
            return Redirect::to(&format!("/equipe/acervo/importar/{id}")).into_response();
        }
        (false, LastReview::Ended(ended)) => {
            let t = session.translations(&state);
            let backup = backup(&state, t).await;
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
    let listed = u64::try_from(LISTED).unwrap_or(u64::MAX);
    let url = address(&batch);
    let to = |page: u64| format!("{url}?pagina={page}");
    let spread = whole
        .spread
        .into_iter()
        .map(|one| (one.row, one.record.work_title))
        .collect();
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
        backup: None,
        shown: (longest > listed).then(|| {
            t.get_numbers(
                "import-recipe-whole-shown",
                &[
                    ("first", (page - 1).saturating_mul(listed) + 1),
                    ("last", page.saturating_mul(listed)),
                ],
            )
        }),
        spread,
        previous_url: (page > 1).then(|| to(page - 1)),
        next_url: (page < longest.div_ceil(listed)).then(|| to(page + 1)),
    }))
}

/// How many rows the longest list has, and how many rows are refused.
fn lengths(whole: &Whole) -> (u64, u64) {
    let titles = &whole.review.counts;
    let mut longest = titles.differs.max(titles.refused);
    let mut refused = titles.refused;
    if let Some(items) = &whole.review.items {
        longest = longest.max(items.counts.differs).max(items.counts.refused);
        refused += items.counts.refused;
    }
    (longest, refused)
}
