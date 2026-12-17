// SPDX-License-Identifier: GPL-3.0-or-later
//! Authenticated review of an import recipe against one private source set.
use super::{AppState, ImportSession, tokens_match};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, RecipeReview, SourceReview,
};
use elzevir_app::import::recipe::{Recipe, Status};
use elzevir_app::import::sheet;
use elzevir_web_templates::{ImportView, RecipeView};
use std::collections::BTreeMap;

/// A posted recipe with optional column destinations that replace its own.
struct Review {
    revision: u64,
    recipe: Recipe,
}

/// Reads the form once: a repeated, unknown or out-of-range field refuses it.
fn submission(form: Vec<(String, String)>) -> Result<Review, String> {
    let invalid = "invalid recipe form";
    let mut fields = BTreeMap::new();
    for (key, value) in form {
        if fields.insert(key, value).is_some() {
            return Err(invalid.into());
        }
    }
    // The handler checked the token before the form was read.
    fields.remove("csrf");
    let revision = fields
        .remove("revision")
        .ok_or(invalid)?
        .parse()
        .map_err(|_| invalid)?;
    let text = fields.remove("recipe").ok_or(invalid)?;
    // The parse error names the rule that failed and never echoes the text.
    let mut recipe = Recipe::parse(text.as_bytes()).map_err(|error| error.to_string())?;
    for decision in &mut recipe.mapping.columns {
        if let Some(target) = fields.remove(&format!("target-{}", decision.position)) {
            target.trim().clone_into(&mut decision.target);
        }
    }
    if !fields.is_empty() {
        return Err(invalid.into());
    }
    Ok(Review { revision, recipe })
}

/// Checks and rehearses the posted recipe, which the batch then keeps; nothing is imported.
pub(super) async fn review(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let csrf = form
        .iter()
        .find(|(key, _)| key == "csrf")
        .map(|(_, v)| v.as_str());
    if !session.can_inventory_sources()
        || !csrf.is_some_and(|c| tokens_match(&session.active.csrf, c))
    {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let form = match submission(form) {
        Ok(form) => form,
        Err(err) => return session.failure(&state, BatchError::Invalid(err)),
    };
    match session
        .run(BatchCommand::Recipe(
            id,
            form.revision,
            Box::new(form.recipe),
        ))
        .await
    {
        Ok(BatchReply::Recipe(review)) => match present(*review) {
            Ok(view) => session.page(
                &state,
                ImportView::Recipe(Box::new(view)),
                StatusCode::OK,
                None,
                None,
            ),
            Err(err) => session.failure(&state, err),
        },
        Err(err) => session.failure(&state, err),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

/// Downloads the canonical recipe last rehearsed against the batch.
pub(super) async fn download(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
) -> Response {
    if !session.can_inventory_sources() {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    match session.run(BatchCommand::StoredRecipe(id.clone())).await {
        // The batch was found by this identity, so it is a valid file name.
        Ok(BatchReply::StoredRecipe(bytes)) => (
            [
                (CONTENT_TYPE, "application/json".to_owned()),
                (
                    CONTENT_DISPOSITION,
                    format!("attachment; filename=\"recipe-{id}.json\""),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(err) => session.failure(&state, err),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

fn present(review: SourceReview<RecipeReview>) -> Result<RecipeView, BatchError> {
    let canonical = review
        .report
        .recipe
        .canonical()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| BatchError::Unavailable("cannot write the canonical recipe".into()))?;
    let recipe = &review.report.recipe;
    let headers = recipe
        .mapping
        .subject
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .map(|member| member.columns.as_slice())
        .unwrap_or_default();
    let columns = recipe
        .mapping
        .columns
        .iter()
        .map(|decision| {
            let header = headers
                .iter()
                .find(|column| column.position == decision.position)
                .map(|column| column.header.clone())
                .unwrap_or_default();
            (decision.position, header, decision.target.clone())
        })
        .collect();
    let rehearsal = review.report.rehearsal;
    Ok(RecipeView {
        batch: review.batch,
        revision: review.revision,
        sha256: rehearsal.recipe_sha256,
        complete: rehearsal.status == Status::Complete,
        counts: vec![
            ("import-recipe-valid", rehearsal.valid),
            ("import-recipe-invalid", rehearsal.invalid),
            ("import-recipe-blank", rehearsal.blank),
        ],
        first_invalid: rehearsal.first_invalid,
        keys: rehearsal
            .keys
            .iter()
            .map(|k| (k.member, k.blank, k.duplicate))
            .collect(),
        references: rehearsal
            .references
            .iter()
            .map(|r| (r.member, r.index, r.blank, r.unresolved))
            .collect(),
        offerable: review.report.offerable,
        canonical,
        columns,
        targets: sheet::description_targets(),
    })
}
