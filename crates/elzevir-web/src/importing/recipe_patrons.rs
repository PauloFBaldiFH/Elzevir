// SPDX-License-Identifier: GPL-3.0-or-later
//! A recipe for a set captured for patrons: its rehearsal and its pages
//! (spec `import-recipe.md`, "Writing patrons", point 12). The pages show
//! counts, decisions and row numbers, never a patron's data.
use super::scoped::{root, select};
use super::{AppState, ImportSession, tokens_match};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, PatronRecipeReview, SourceReview,
};
use elzevir_app::import::independent::Class;
use elzevir_app::import::recipe::patron_rows::PatronReason;
use elzevir_app::import::recipe::patron_write::{PatronPageReply, PatronWriteRequest};
use elzevir_app::import::recipe::patrons::{BRANCH, CATEGORY, PATRON_TARGETS};
use elzevir_app::import::recipe::{Choice, Document, PatronRecipe, Status};
use elzevir_web_templates::{ImportView, PatronChoiceView, PatronRecipeView, PatronWriteView};
use std::collections::BTreeMap;

/// A posted recipe, its revision and, on a write, the approval.
struct Submission {
    revision: u64,
    recipe: PatronRecipe,
    approval: Option<String>,
}

/// Reads the form once: a repeated or unknown field refuses it. A
/// `target-N` field replaces the decision of column N; `approval` is taken
/// only when `write` is set.
fn submission(form: Vec<(String, String)>, write: bool) -> Result<Submission, String> {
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
    let Document::Patrons(mut recipe) =
        Document::parse(text.as_bytes()).map_err(|error| error.to_string())?
    else {
        return Err("this set takes a recipe with patrons only".into());
    };
    for decision in &mut recipe.mapping.patrons.columns {
        if let Some(target) = fields.remove(&format!("target-{}", decision.position)) {
            target.trim().clone_into(&mut decision.target);
        }
    }
    let approval = if write {
        fields.remove("approval")
    } else {
        None
    };
    if !fields.is_empty() {
        return Err(invalid.into());
    }
    Ok(Submission {
        revision,
        recipe,
        approval,
    })
}

/// Checks the class, the token and the form; the class is patrons.
fn accept(
    state: &AppState,
    session: &ImportSession,
    name: &str,
    form: Vec<(String, String)>,
    write: bool,
) -> Result<Submission, Box<Response>> {
    if select(name, session) != Some(Class::Patrons) {
        return Err(Box::new(StatusCode::NOT_FOUND.into_response()));
    }
    let csrf = form
        .iter()
        .find(|(key, _)| key == "csrf")
        .map(|(_, value)| value.as_str());
    if !csrf.is_some_and(|c| tokens_match(&session.active.csrf, c)) {
        return Err(Box::new(session.error(
            state,
            StatusCode::FORBIDDEN,
            "import-forbidden",
            None,
        )));
    }
    submission(form, write)
        .map_err(|error| Box::new(session.failure(state, BatchError::Invalid(error))))
}

/// The canonical text of a recipe, sent back with every form.
fn canonical(recipe: &PatronRecipe) -> Result<String, BatchError> {
    recipe
        .canonical()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .ok_or_else(|| BatchError::Unavailable("cannot write the canonical recipe".into()))
}

/// Checks and rehearses the posted recipe, which the batch then keeps;
/// nothing is imported.
pub(super) async fn review(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let form = match accept(&state, &session, &name, form, false) {
        Ok(form) => form,
        Err(response) => return *response,
    };
    match session
        .run(BatchCommand::PatronRecipe(
            id,
            form.revision,
            Box::new(form.recipe),
        ))
        .await
    {
        Ok(BatchReply::PatronRecipe(review)) => match present(*review) {
            Ok(view) => session.page(
                &state,
                ImportView::PatronRecipe(Box::new(view)),
                StatusCode::OK,
                None,
                None,
            ),
            Err(error) => session.failure(&state, error),
        },
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

/// Reviews the next patron page, or writes it when the form carries the
/// stamp of that review.
pub(super) async fn write(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Form(form): Form<Vec<(String, String)>>,
) -> Response {
    let form = match accept(&state, &session, &name, form, true) {
        Ok(form) => form,
        Err(response) => return *response,
    };
    let text = match canonical(&form.recipe) {
        Ok(text) => text,
        Err(error) => return session.failure(&state, error),
    };
    let request = PatronWriteRequest {
        document: Document::Patrons(form.recipe),
        approval: form.approval,
    };
    match session
        .run(BatchCommand::PatronWrite(
            id.clone(),
            form.revision,
            Box::new(request),
        ))
        .await
    {
        Ok(BatchReply::PatronWrite(reply)) => session.page(
            &state,
            ImportView::PatronWrite(Box::new(present_page(id, form.revision, text, *reply))),
            StatusCode::OK,
            None,
            None,
        ),
        Err(error) => session.failure(&state, error),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

/// Shapes a rehearsal for the staff screen.
fn present(review: SourceReview<PatronRecipeReview>) -> Result<PatronRecipeView, BatchError> {
    let PatronRecipeReview {
        recipe,
        rehearsal,
        offerable,
    } = review.report;
    let canonical = canonical(&recipe)?;
    let mapping = recipe.mapping.patrons;
    let count = &rehearsal.patrons;
    Ok(PatronRecipeView {
        root: root(Class::Patrons).into(),
        batch: review.batch,
        revision: review.revision,
        sha256: rehearsal.recipe_sha256.clone(),
        complete: rehearsal.status == Status::Complete,
        offerable,
        member: mapping.member,
        agency: mapping.agency,
        enrolled: mapping.enrolled.map(|date| date.to_string()),
        branch: choice(&mapping.branch),
        category: choice(&mapping.category),
        decisions: mapping
            .columns
            .into_iter()
            .map(|decision| (decision.position, decision.target))
            .collect(),
        targets: PATRON_TARGETS
            .iter()
            .copied()
            .chain([BRANCH, CATEGORY, "ignore", "pending"])
            .collect(),
        counts: vec![
            ("import-recipe-patrons-rows", count.rows),
            ("import-recipe-valid", count.valid),
            ("import-recipe-invalid", count.refused_rows()),
            ("import-recipe-blank", count.blank),
        ],
        reasons: count
            .refused
            .iter()
            .map(|refused| (reason_key(refused.reason), refused.rows))
            .collect(),
        first_refused: count
            .first_refused
            .map(|first| (first.row, reason_key(first.reason))),
        canonical,
    })
}

/// How the branch or the category is chosen, without the map's values.
fn choice(choice: &Choice) -> PatronChoiceView {
    match choice {
        Choice::Pending(_) => PatronChoiceView::Pending,
        Choice::Fixed(id) => PatronChoiceView::Fixed(*id),
        Choice::Mapped(map) => PatronChoiceView::Mapped(map.column, map.map.len()),
    }
}

/// Shapes one patron page review for the staff screen.
fn present_page(
    batch: String,
    revision: u64,
    canonical: String,
    reply: PatronPageReply,
) -> PatronWriteView {
    let review = reply.review;
    let counts = &review.counts;
    PatronWriteView {
        root: root(Class::Patrons).into(),
        batch,
        revision,
        canonical,
        committed: review.page.committed,
        end: review.page.end,
        total: review.page.total,
        counts: vec![
            ("import-recipe-patrons-new", counts.new),
            ("import-recipe-patrons-matched", counts.matched),
            ("import-recipe-patrons-differs", counts.differs),
            ("import-recipe-patrons-refused", counts.refused),
            ("import-recipe-blank", counts.blank),
        ],
        refused: review
            .refused
            .iter()
            .map(|refused| (refused.row, reason_key(refused.reason)))
            .collect(),
        stamp: reply.stamp,
        created: reply.created,
    }
}

/// The translated key of why a patron row is not written.
const fn reason_key(reason: PatronReason) -> &'static str {
    match reason {
        PatronReason::Key => "import-recipe-patron-key",
        PatronReason::DuplicateKey => "import-recipe-patron-duplicate-key",
        PatronReason::ExternalId => "import-recipe-patron-external-id",
        PatronReason::Cardnumber => "import-recipe-patron-cardnumber",
        PatronReason::Surname => "import-recipe-patron-surname",
        PatronReason::FirstName => "import-recipe-patron-first-name",
        PatronReason::Cpf => "import-recipe-patron-cpf",
        PatronReason::DateOfBirth => "import-recipe-patron-date-of-birth",
        PatronReason::Email => "import-recipe-patron-email",
        PatronReason::Phone => "import-recipe-patron-phone",
        PatronReason::Address => "import-recipe-patron-address",
        PatronReason::Expires => "import-recipe-patron-expires",
        PatronReason::StaffNote => "import-recipe-patron-staff-note",
        PatronReason::Branch => "import-recipe-patron-branch",
        PatronReason::Category => "import-recipe-patron-category",
        PatronReason::DuplicateCardnumber => "import-recipe-patron-duplicate-cardnumber",
        PatronReason::DuplicateCpf => "import-recipe-patron-duplicate-cpf",
        PatronReason::CardnumberTaken => "import-recipe-patron-cardnumber-taken",
        PatronReason::CpfTaken => "import-recipe-patron-cpf-taken",
        PatronReason::RequiredField => "import-recipe-patron-required-field",
    }
}
