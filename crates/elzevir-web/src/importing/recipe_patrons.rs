// SPDX-License-Identifier: GPL-3.0-or-later
//! A recipe's patrons: the rehearsal and pages of a set captured for
//! patrons, and the patron pages of a mixed set after its catalog pages
//! (spec `import-recipe.md`, "Writing patrons", point 12). The pages show
//! counts, decisions and row numbers, never a patron's data.
use super::recipe_columns;
use super::scoped::{root, select};
use super::{AppState, ImportSession, tokens_match};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, PatronProposalNotes, PatronRecipeReview, SourceReview,
};
use elzevir_app::import::independent::Class;
use elzevir_app::import::recipe::patron_rows::PatronReason;
use elzevir_app::import::recipe::patron_write::{PatronPageReply, PatronWriteRequest};
use elzevir_app::import::recipe::patrons::{BRANCH, CATEGORY, PATRON_TARGETS, PatronMapping};
use elzevir_app::import::recipe::propose_patrons::Evidence;
use elzevir_app::import::recipe::rehearse::PatronCount;
use elzevir_app::import::recipe::{Choice, Document, PatronRecipe, Status};
use elzevir_web_templates::{
    ImportView, PatronChoiceView, PatronPartView, PatronProposalView, PatronRecipeView,
    PatronWriteView,
};
use std::collections::BTreeMap;

/// A posted recipe, its revision and, on a write, the approval.
struct Submission<T> {
    revision: u64,
    recipe: T,
    approval: Option<String>,
}

/// Reads the form once: a repeated or unknown field refuses it. `kind`
/// takes the parsed document and refuses the wrong kind; `approval` is taken
/// only when `write` is set.
fn submission<T>(
    form: Vec<(String, String)>,
    write: bool,
    kind: impl FnOnce(Document, &mut BTreeMap<String, String>) -> Result<T, String>,
) -> Result<Submission<T>, String> {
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
    let document = Document::parse(text.as_bytes()).map_err(|error| error.to_string())?;
    let recipe = kind(document, &mut fields)?;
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

/// A recipe with patrons only; a `target-N` field replaces the decision of
/// column N.
fn patrons_only(
    document: Document,
    fields: &mut BTreeMap<String, String>,
) -> Result<PatronRecipe, String> {
    let Document::Patrons(mut recipe) = document else {
        return Err("this set takes a recipe with patrons only".into());
    };
    for decision in &mut recipe.mapping.patrons.columns {
        if let Some(target) = fields.remove(&format!("target-{}", decision.position)) {
            target.trim().clone_into(&mut decision.target);
        }
    }
    recipe_columns::declare(&mut recipe.source, fields)?;
    Ok(recipe)
}

/// A catalog recipe that maps patrons, as a mixed set takes.
fn with_patrons(document: Document, _: &mut BTreeMap<String, String>) -> Result<Document, String> {
    match document {
        Document::Catalog(ref recipe) if recipe.mapping.patrons.is_some() => Ok(document),
        _ => Err("this set takes a catalog recipe that maps patrons".into()),
    }
}

/// Checks the class, the token and the form; the class is patrons.
fn accept(
    state: &AppState,
    session: &ImportSession,
    name: &str,
    form: Vec<(String, String)>,
    write: bool,
) -> Result<Submission<PatronRecipe>, Box<Response>> {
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
    submission(form, write, patrons_only)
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

/// The form of the "Propose recipe" button: the token and the revision.
#[derive(serde::Deserialize)]
pub(super) struct ProposeForm {
    csrf: String,
    revision: u64,
}

/// Proposes a patron draft for the set, then rehearses and keeps it like a
/// posted recipe (spec `import-recipe.md`, "Writing patrons", point 13).
pub(super) async fn propose(
    State(state): State<AppState>,
    session: ImportSession,
    Path((name, id)): Path<(String, String)>,
    Form(form): Form<ProposeForm>,
) -> Response {
    if select(&name, &session) != Some(Class::Patrons) {
        return StatusCode::NOT_FOUND.into_response();
    }
    if !tokens_match(&session.active.csrf, &form.csrf) {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    match session
        .run(BatchCommand::PatronPropose(id, form.revision))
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
    let back = format!("{}/{id}", root(Class::Patrons));
    let action = format!("{back}/receita/gravar");
    let page = Page {
        id,
        revision: form.revision,
        back,
        action,
    };
    run_page(
        &state,
        &session,
        page,
        Document::Patrons(form.recipe),
        form.approval,
    )
    .await
}

/// Reviews the next patron page of a mixed set, or writes it when the form
/// carries the stamp of that review; the store refuses it until every
/// catalog page is written. Taking sources needs the patrons permission, so
/// only such an operator reaches it.
pub(super) async fn mixed_write(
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
        || !csrf.is_some_and(|c| tokens_match(&session.active.csrf, c))
    {
        return session.error(&state, StatusCode::FORBIDDEN, "import-forbidden", None);
    }
    let form = match submission(form, true, with_patrons) {
        Ok(form) => form,
        Err(error) => return session.failure(&state, BatchError::Invalid(error)),
    };
    let back = format!("/equipe/acervo/importar/{id}");
    let action = format!("{back}/receita/leitores");
    let page = Page {
        id,
        revision: form.revision,
        back,
        action,
    };
    run_page(&state, &session, page, form.recipe, form.approval).await
}

/// Where one patron page is reviewed and written.
struct Page {
    id: String,
    revision: u64,
    back: String,
    action: String,
}

/// Sends one patron page to the batch and shows its review.
async fn run_page(
    state: &AppState,
    session: &ImportSession,
    page: Page,
    document: Document,
    approval: Option<String>,
) -> Response {
    let text = match &document {
        Document::Patrons(recipe) => canonical(recipe),
        Document::Catalog(recipe) => recipe
            .canonical()
            .ok()
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .ok_or_else(|| BatchError::Unavailable("cannot write the canonical recipe".into())),
    };
    let text = match text {
        Ok(text) => text,
        Err(error) => return session.failure(state, error),
    };
    let request = PatronWriteRequest { document, approval };
    match session
        .run(BatchCommand::PatronWrite(
            page.id.clone(),
            page.revision,
            Box::new(request),
        ))
        .await
    {
        Ok(BatchReply::PatronWrite(reply)) => session.page(
            state,
            ImportView::PatronWrite(Box::new(present_page(page, text, *reply))),
            StatusCode::OK,
            None,
            None,
        ),
        Err(error) => session.failure(state, error),
        Ok(_) => session.error(
            state,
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
        proposal,
    } = review.report;
    let canonical = canonical(&recipe)?;
    Ok(PatronRecipeView {
        root: root(Class::Patrons).into(),
        batch: review.batch,
        revision: review.revision,
        sha256: rehearsal.recipe_sha256.clone(),
        complete: rehearsal.status == Status::Complete,
        offerable,
        diagnosis: recipe_columns::view(
            &recipe.source,
            Some(recipe.mapping.patrons.member),
            &rehearsal.columns,
        ),
        part: part(recipe.mapping.patrons, Some(&rehearsal.patrons)),
        canonical,
        proposal: proposal.map(proposal_view),
    })
}

/// What a proposal wrote, and the other single-column keys of its patron
/// member; the first candidate is the key the draft already uses.
fn proposal_view(notes: PatronProposalNotes) -> PatronProposalView {
    PatronProposalView {
        proposed: notes
            .proposed
            .into_iter()
            .map(|proposed| {
                let evidence = match proposed.evidence {
                    Evidence::Header => "import-recipe-patrons-evidence-header",
                    Evidence::Cpf => "import-recipe-patrons-evidence-cpf",
                    Evidence::Email => "import-recipe-patrons-evidence-email",
                };
                (proposed.position, proposed.target.to_owned(), evidence)
            })
            .collect(),
        other_keys: notes
            .primary_candidates
            .into_iter()
            .skip(1)
            .filter_map(|candidate| match candidate.columns.as_slice() {
                [position] => Some(*position),
                _ => None,
            })
            .collect(),
    }
}

/// The patron member of a recipe with what its rehearsal counted, when it
/// was counted.
pub(super) fn part(mapping: PatronMapping, count: Option<&PatronCount>) -> PatronPartView {
    PatronPartView {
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
        counts: count
            .map(|count| {
                vec![
                    ("import-recipe-patrons-rows", count.rows),
                    ("import-recipe-valid", count.valid),
                    ("import-recipe-invalid", count.refused_rows()),
                    ("import-recipe-blank", count.blank),
                ]
            })
            .unwrap_or_default(),
        reasons: count
            .map(|count| {
                count
                    .refused
                    .iter()
                    .map(|refused| (reason_key(refused.reason), refused.rows))
                    .collect()
            })
            .unwrap_or_default(),
        first_refused: count
            .and_then(|count| count.first_refused)
            .map(|first| (first.row, reason_key(first.reason))),
    }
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
fn present_page(page: Page, canonical: String, reply: PatronPageReply) -> PatronWriteView {
    let review = reply.review;
    let counts = &review.counts;
    PatronWriteView {
        back: page.back,
        action: page.action,
        revision: page.revision,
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
