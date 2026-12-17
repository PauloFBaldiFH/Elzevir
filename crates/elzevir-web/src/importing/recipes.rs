// SPDX-License-Identifier: GPL-3.0-or-later
//! Authenticated review of an import recipe against one private source set.
use super::{AppState, ImportSession, tokens_match};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, RecipeReview, SourceReview,
};
use elzevir_app::import::recipe::{Recipe, Status};
use elzevir_web_templates::{ImportView, RecipeView};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct Review {
    csrf: String,
    revision: u64,
    recipe: String,
}

/// Checks and rehearses the posted recipe; nothing is stored or imported.
pub(super) async fn review(
    State(state): State<AppState>,
    session: ImportSession,
    Path(id): Path<String>,
    Form(form): Form<Review>,
) -> Response {
    if !session.can_inventory_sources() || !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    // The parse error names the rule that failed and never echoes the text.
    let recipe = match Recipe::parse(form.recipe.as_bytes()) {
        Ok(recipe) => recipe,
        Err(err) => return session.failure(&state, BatchError::Invalid(err.to_string())),
    };
    match session
        .run(BatchCommand::Recipe(id, form.revision, Box::new(recipe)))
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

fn present(review: SourceReview<RecipeReview>) -> Result<RecipeView, BatchError> {
    let canonical = review
        .report
        .recipe
        .canonical()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| BatchError::Unavailable("cannot write the canonical recipe".into()))?;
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
    })
}
