// SPDX-License-Identifier: GPL-3.0-or-later
//! Review and confirm the pages a recipe's patron member writes (spec
//! `import-recipe.md`, "Writing patrons"; ADR 0020).
use super::{Batch, BatchError, BatchReply, Batches, LiveStore, registration};
use elzevir_app::{
    commands::{WriteCommand, WriteOutput},
    import::{
        independent::{Class, fingerprint},
        joint_catalog::{Checkpoint, Page},
        recipe::{
            Document,
            patron_write::{CURSOR_SUFFIX, PatronPage, PatronPageReply, PatronWriteRequest},
        },
    },
};
use std::path::Path;

/// Reads the next page of the recipe's patron member and reviews it, or,
/// with an approval, writes it.
pub(super) fn run(
    data: &Path,
    operator: u64,
    live: LiveStore<'_>,
    batches: Batches,
    batch: Batch,
    request: &PatronWriteRequest,
) -> Result<BatchReply, BatchError> {
    let document = &request.document;
    // A patron-set recipe reads a set captured for patrons; a mixed recipe
    // reads a mixed set (point 10).
    let mixed = match (document, batch.class) {
        (Document::Patrons(_), Some(Class::Patrons)) => false,
        (Document::Catalog(_), None) => true,
        _ => return Err(BatchError::Missing("inaccessible batch".into())),
    };
    let mapping = document
        .patrons()
        .ok_or_else(|| BatchError::Invalid("the recipe maps no patrons".into()))?;
    let agency = mapping.agency.clone().unwrap_or_default();
    let actor =
        i64::try_from(operator).map_err(|_| BatchError::Invalid("invalid operator".into()))?;
    let recipe_sha256 = match document {
        Document::Catalog(recipe) => recipe.recipe_sha256(),
        Document::Patrons(recipe) => recipe.recipe_sha256(),
    }
    .map_err(|error| BatchError::Invalid(error.to_string()))?;
    let member_sha256 = match document {
        Document::Catalog(recipe) => &recipe.source.members,
        Document::Patrons(recipe) => &recipe.source.members,
    }
    .get(mapping.member.saturating_sub(1))
    .map(|member| member.sha256.clone())
    .ok_or_else(|| BatchError::Invalid("the recipe names a member it does not have".into()))?;
    let id = batch.summary().id;
    let selection = fingerprint(&("recipe-patrons-cursor-v1", &id, &recipe_sha256))
        .map_err(|_| BatchError::Invalid("invalid recipe selection".into()))?;
    let db = data.join("elzevir.db");
    let (committed, catalog_committed) =
        elzevir_store::recipe_patron_cursor(&db, actor, mixed, (&id, &selection))
            .map_err(BatchError::Conflict)?;
    let prepared = batches
        .patron_window(batch, document, committed)
        .map_err(BatchError::Invalid)?;
    let origin = prepared.sources.origin.clone();
    let window = prepared.report;
    if window
        .catalog_total
        .is_some_and(|total| catalog_committed.unwrap_or(0) < total)
    {
        return Err(BatchError::Conflict(
            "write the catalog pages before the patron pages".into(),
        ));
    }
    if window.committed >= window.total {
        return Err(BatchError::Conflict(
            "every patron page is already written".into(),
        ));
    }
    let checkpoint = Checkpoint {
        batch: format!("{id}{CURSOR_SUFFIX}"),
        selection,
        page: Page {
            committed: window.committed,
            end: window.end,
            total: window.total,
            source_without_barcode: None,
        },
    };
    let (review, command) = elzevir_store::review_recipe_patron_page(
        &db,
        actor,
        (&origin, &agency, mixed),
        window.rows,
        (window.blank, checkpoint),
    )
    .map_err(BatchError::Conflict)?;
    let stamp = fingerprint(&(
        "recipe-patrons-page-v1",
        actor,
        &id,
        prepared.revision,
        &recipe_sha256,
        &member_sha256,
        &command.stamp,
    ))
    .map_err(|_| BatchError::Invalid("invalid recipe page".into()))?;
    let (batches, mut current) = registration::checked_batch(
        data,
        operator,
        &id,
        prepared.revision,
        &origin,
        request.approval.as_deref(),
        &stamp,
    )?;
    let created = if request.approval.is_some() {
        Some(confirm(data, live, actor, command)?)
    } else {
        current.preview_sha256 = Some(stamp.clone());
        batches.save(&current).map_err(BatchError::Unavailable)?;
        None
    };
    Ok(BatchReply::PatronWrite(Box::new(PatronPageReply {
        review,
        recipe_sha256,
        stamp,
        created,
    })))
}

/// Writes a reviewed page's new rows; its refused rows are skipped and the
/// page still advances (point 7).
fn confirm(
    data: &Path,
    live: LiveStore<'_>,
    actor: i64,
    command: PatronPage,
) -> Result<usize, BatchError> {
    let output = registration::submit_output(
        data,
        live,
        actor,
        WriteCommand::ImportRecipePatrons(Box::new(command)),
    )?;
    match output {
        WriteOutput::RecipePatronsImported { created } => Ok(created),
        _ => Err(BatchError::Conflict(
            "the page requires a new review".into(),
        )),
    }
}
