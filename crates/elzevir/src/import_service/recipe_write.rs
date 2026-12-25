// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and confirm the pages a complete recipe writes to the catalog
//! (spec `import-recipe.md`, Writing a recipe; ADR 0016).
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, registration};
use crate::import_batches::Last;
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::{
        independent::fingerprint,
        joint_catalog::{Checkpoint, Page},
        recipe::{
            Recipe,
            item_write::ItemChoice,
            project::{Projector, Window},
            whole::{EndedReview, LastReview, Whole, WholeReview},
            write::{
                Choice, Lineage, Page as WritePage, PageReview, Review, WriteRequest, Written,
            },
        },
    },
};
use elzevir_store::RecipeReviewer;
use std::path::{Path, PathBuf};

/// What a request asks, read from its recipe and its choices.
pub(super) struct Asked<'a> {
    pub(super) actor: i64,
    pub(super) id: String,
    pub(super) projector: Projector<'a>,
    pub(super) choice: Choice,
    pub(super) items: Option<ItemChoice>,
    /// Names the batch, the recipe and the matching in the page cursor.
    pub(super) selection: String,
    /// Data rows written already.
    pub(super) committed: usize,
    pub(super) db: PathBuf,
}

impl<'a> Asked<'a> {
    pub(super) fn of(
        data: &Path,
        operator: u64,
        batch: &Batch,
        request: &'a WriteRequest,
    ) -> Result<Self, BatchError> {
        // A catalog recipe never reads a set captured for patrons or authorities.
        if batch.class.is_some() {
            return Err(BatchError::Missing("inaccessible batch".into()));
        }
        let actor =
            i64::try_from(operator).map_err(|_| BatchError::Invalid("invalid operator".into()))?;
        let projector = Projector::new(&request.recipe)
            .map_err(|error| BatchError::Invalid(error.to_string()))?;
        let choice = Choice::picked(
            request.matching,
            request.on_match,
            projector.targets().iter().map(String::as_str),
        );
        let id = batch.summary().id;
        let selection = fingerprint(&(
            "recipe-catalog-cursor-v1",
            &id,
            projector.recipe_sha256(),
            choice,
        ))
        .map_err(|_| BatchError::Invalid("invalid recipe selection".into()))?;
        let db = data.join("elzevir.db");
        let committed = elzevir_store::catalog_cursor(&db, actor, &id, &selection)
            .map_err(BatchError::Conflict)?;
        let mapped = projector.item_fields();
        let items = (!mapped.is_empty()).then(|| ItemChoice {
            mapped,
            allow_missing_barcode: request.allow_missing_barcode,
            member_sha256: projector
                .item_member()
                .map(|member| member.member().sha256.clone()),
        });
        Ok(Self {
            actor,
            id,
            projector,
            choice,
            items,
            selection,
            committed,
            db,
        })
    }

    /// Names what a review of everything answers: who asks, what is read, how
    /// it is matched and where it starts.
    pub(super) fn question(&self, batch: &Batch) -> Result<String, BatchError> {
        fingerprint(&(
            "recipe-catalog-whole-v1",
            self.actor,
            (&self.id, batch.revision),
            self.projector.recipe_sha256(),
            &self.projector.subject().sha256,
            (self.choice, &self.items),
            self.committed,
        ))
        .map_err(|_| BatchError::Invalid("invalid recipe review".into()))
    }

    /// A review as it is shown, stamped over the question and its outcomes.
    fn answer(
        &self,
        question: &str,
        review: Whole,
        digest: &str,
    ) -> Result<WholeReview, BatchError> {
        Ok(WholeReview {
            review,
            recipe_sha256: self.projector.recipe_sha256().to_owned(),
            stamp: fingerprint(&(question, digest))
                .map_err(|_| BatchError::Invalid("invalid recipe review".into()))?,
        })
    }

    fn checkpoint(&self, window: &Window) -> Checkpoint {
        Checkpoint {
            batch: self.id.clone(),
            selection: self.selection.clone(),
            page: Page {
                committed: window.committed,
                end: window.end,
                total: window.total,
                source_without_barcode: None,
            },
        }
    }

    /// Adds to a page's review what its rows do not say: the rows and the
    /// columns that write nothing.
    fn complete(&self, review: &mut Review, window: &Window) {
        review.counts.blank = u64::try_from(window.blank).unwrap_or(u64::MAX);
        if let Some(items) = review.items.as_mut() {
            items.left_out.clone_from(&window.left_out_items);
        }
        review.counts.preserved_columns = self.projector.preserved_columns();
        review.list_preserved(&self.projector.preserved_headers());
        review.counts.other_members = self.projector.other_members();
    }
}

/// Reads the next page of the recipe's subject member and reviews it, or,
/// with an approval, writes it.
pub(super) fn run(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    request: &WriteRequest,
) -> Result<BatchReply, BatchError> {
    let asked = Asked::of(data, operator, &batch, request)?;
    let (actor, projector) = (asked.actor, &asked.projector);
    let prepared = batches
        .recipe_window(batch, projector, &request.recipe, asked.committed)
        .map_err(BatchError::Invalid)?;
    let origin = prepared.sources.origin.clone();
    let mut window = prepared.report;
    let checkpoint = asked.checkpoint(&window);
    let end = window.end;
    let rows = std::mem::take(&mut window.rows);
    let (mut review, command) = elzevir_store::review_recipe_page(
        &asked.db,
        actor,
        &origin,
        (
            asked.choice,
            projector.targets().to_vec(),
            asked.items.clone(),
        ),
        rows,
        checkpoint,
        lineage(projector, &request.recipe)?,
    )
    .map_err(BatchError::Conflict)?;
    asked.complete(&mut review, &window);
    let stamp = fingerprint(&(
        "recipe-catalog-page-v1",
        actor,
        &asked.id,
        prepared.revision,
        projector.recipe_sha256(),
        &projector.subject().sha256,
        &command.stamp,
    ))
    .map_err(|_| BatchError::Invalid("invalid recipe page".into()))?;
    let (batches, mut current) = registration::checked_batch(
        data,
        operator,
        &asked.id,
        prepared.revision,
        &origin,
        request.approval.as_deref(),
        &stamp,
    )?;
    let written = if request.approval.is_some() {
        let written = confirm(data, live, actor, &review, command)?;
        review.page.committed = end;
        Some(written)
    } else {
        current.preview_sha256 = Some(stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
        None
    };
    Ok(BatchReply::RecipeWrite(Box::new(PageReview {
        review,
        recipe_sha256: projector.recipe_sha256().to_owned(),
        stamp,
        written,
    })))
}

/// Reviews every row that is still to be written, or, with `from`, shows more
/// of the rows the last review of the same question listed (ADR 0048).
pub(super) fn whole(
    data: &Path,
    operator: u64,
    batches: Batches,
    batch: Batch,
    request: &WriteRequest,
    from: u64,
) -> Result<BatchReply, BatchError> {
    let asked = Asked::of(data, operator, &batch, request)?;
    let (actor, projector) = (asked.actor, &asked.projector);
    let question = asked.question(&batch)?;
    if from > 0 {
        let review = kept(&batches, &batch, &asked, from)?.ok_or_else(|| {
            BatchError::Conflict("review everything before listing more of its rows".into())
        })?;
        return Ok(BatchReply::RecipeWhole(Box::new(review)));
    }
    let origin = batch
        .sources
        .as_ref()
        .map(|sources| sources.origin.clone())
        .ok_or_else(|| BatchError::Missing("inaccessible batch".into()))?;
    let targets = projector.targets().to_vec();
    let choices = (asked.choice, targets, asked.items.clone());
    let mut reviewer = RecipeReviewer::open(&asked.db, actor, &origin, choices)
        .map_err(BatchError::Unavailable)?;
    let prepared = batches
        .recipe_whole(
            batch,
            projector,
            asked.committed,
            (&question, request),
            |window| {
                let mut page = reviewer.page(&window.rows, &asked.checkpoint(window))?;
                asked.complete(&mut page.review, window);
                Ok(page)
            },
        )
        .map_err(BatchError::Invalid)?;
    let (review, digest) = prepared.report;
    let review = asked.answer(&question, review, &digest)?;
    let (batches, mut current) = registration::checked_batch(
        data,
        operator,
        &asked.id,
        prepared.revision,
        &origin,
        None,
        &review.stamp,
    )?;
    current.preview_sha256 = Some(review.stamp.clone());
    batches.save(&current).map_err(BatchError::Unavailable)?;
    Ok(BatchReply::RecipeWhole(Box::new(review)))
}

/// The kept review that answers what was asked, with the rows it listed
/// after the first `from` of each list.
pub(super) fn kept(
    batches: &Batches,
    batch: &Batch,
    asked: &Asked<'_>,
    from: u64,
) -> Result<Option<WholeReview>, BatchError> {
    let question = asked.question(batch)?;
    batches
        .kept_whole(batch, &question, from)
        .map_err(BatchError::Unavailable)?
        .map(|(review, digest)| asked.answer(&question, review, &digest))
        .transpose()
}

/// The last review of everything of the batch, whatever it was asked.
pub(super) fn last(
    data: &Path,
    operator: u64,
    batches: &Batches,
    batch: &Batch,
    from: u64,
) -> Result<BatchReply, BatchError> {
    let last = match batches.last_whole(batch).map_err(BatchError::Unavailable)? {
        Last::Absent => LastReview::Absent,
        Last::Midway(done, total) => LastReview::Midway(done, total),
        Last::Ended(revision, request) => {
            let review = match Asked::of(data, operator, batch, &request) {
                Ok(asked) => kept(batches, batch, &asked, from)?,
                // Rows were written with another recipe or matching since.
                Err(BatchError::Conflict(_)) => None,
                Err(error) => return Err(error),
            };
            LastReview::Ended(Box::new(EndedReview {
                revision,
                request: *request,
                review,
            }))
        }
    };
    Ok(BatchReply::LastRecipeWhole(last))
}

/// What a written page records about its import (spec `import-recipe.md`,
/// Keeping preserved cells and lineage, point 1). The clock is read here,
/// at the boundary.
pub(super) fn lineage(projector: &Projector<'_>, recipe: &Recipe) -> Result<Lineage, BatchError> {
    let subject = projector.subject();
    let engine = serde_json::to_string(&serde_json::json!({
        "recipe": recipe.version,
        "reader": subject.reader,
        "engine": recipe.engine,
    }))
    .map_err(|_| BatchError::Invalid("invalid recipe engine".into()))?;
    Ok(Lineage {
        kind: "source_set".into(),
        member_sha256: subject.sha256.clone(),
        recipe_sha256: projector.recipe_sha256().to_owned(),
        engine,
        at: jiff::Timestamp::now().to_string(),
    })
}

/// Writes a reviewed page; a page with a refused row is never written.
fn confirm(
    data: &Path,
    live: LiveStore<'_>,
    actor: i64,
    review: &Review,
    command: WritePage,
) -> Result<Written, BatchError> {
    let items_refused = review
        .items
        .as_ref()
        .is_some_and(|items| items.counts.refused > 0);
    if review.counts.refused > 0 || items_refused {
        return Err(BatchError::Conflict(
            "a page with a refused row cannot be confirmed".into(),
        ));
    }
    let output = registration::submit_output(
        data,
        live,
        actor,
        WriteCommand::ImportRecipe(Box::new(command)),
    )?;
    match output {
        WriteOutput::RecipeImported {
            created,
            bound,
            items_created,
            items_bound,
        } => Ok(Written {
            created,
            bound,
            items_created,
            items_bound,
        }),
        _ => Err(BatchError::Conflict(
            "the page requires a new review".into(),
        )),
    }
}
