// SPDX-License-Identifier: GPL-3.0-or-later
//! Authenticated review of an import recipe against one private source set.
use super::recipe_links::{link_roles, links_view, page_links, refused_title};
use super::recipe_patrons::part;
use super::recipe_propose::places;
use super::{AppState, ImportSession, tokens_match};
use super::{recipe_columns, recipe_own};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_TYPE};
use axum::response::{IntoResponse, Response};
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, RecipeReview, SourceReview,
};
use elzevir_app::import::recipe::item_write::ItemRefusal;
use elzevir_app::import::recipe::links::LinkRole;
use elzevir_app::import::recipe::rehearse::ItemCount;
use elzevir_app::import::recipe::write::{Change, Matching, OnMatch, PageReview, WriteRequest};
use elzevir_app::import::recipe::{
    NoTitle, Recipe, Status, Untitled, UntitledCount, UntitledRow, item_targets,
};
use elzevir_app::import::sheet;
use elzevir_domain::catalog::MatchRule;
use elzevir_web_templates::{
    ImportView, RecipeItemsView, RecipeUntitledView, RecipeView, RecipeWriteItems, RecipeWriteView,
    ReviewExtent,
};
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
    recipe_own::choose(&mut recipe, &mut fields)?;
    if let Some(items) = &mut recipe.mapping.items {
        for decision in &mut items.columns {
            if let Some(target) = fields.remove(&format!("item-target-{}", decision.position)) {
                target.trim().clone_into(&mut decision.target);
            }
        }
    }
    if let Some(patrons) = &mut recipe.mapping.patrons {
        for decision in &mut patrons.columns {
            if let Some(target) = fields.remove(&format!("patron-target-{}", decision.position)) {
                target.trim().clone_into(&mut decision.target);
            }
        }
    }
    recipe_own::choose_copies(&mut recipe, &mut fields);
    recipe.mapping.untitled = match fields.remove("untitled").as_deref() {
        // The form shows the choice only when there is such a row.
        None => recipe.mapping.untitled,
        Some("stop") => None,
        Some("leave_out") => Some(Untitled::LeaveOut),
        Some(_) => return Err(invalid.into()),
    };
    recipe_columns::declare(&mut recipe.source, &mut fields)?;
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
        Ok(BatchReply::Recipe(review)) => match present(*review, places(&state).await) {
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

/// A posted request to review, or to confirm, the next recipe page.
pub(super) struct WriteForm {
    pub(super) revision: u64,
    pub(super) request: WriteRequest,
}

/// Reads the write form once: a repeated, unknown or out-of-range field refuses it.
pub(super) fn write_submission(form: Vec<(String, String)>) -> Result<WriteForm, String> {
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
    let recipe = Recipe::parse(text.as_bytes()).map_err(|error| error.to_string())?;
    let matching = match fields.remove("match").as_deref() {
        None | Some("default") => Matching::Default,
        Some("isbn") => Matching::Isbn,
        Some("issn") => Matching::Issn,
        Some("none") => Matching::None,
        Some(_) => return Err(invalid.into()),
    };
    let on_match = match fields.remove("create").as_deref() {
        None => OnMatch::Keep,
        Some("on") => OnMatch::Create,
        Some(_) => return Err(invalid.into()),
    };
    let allow_missing_barcode = match fields.remove("without_barcode").as_deref() {
        None => false,
        Some("on") => true,
        Some(_) => return Err(invalid.into()),
    };
    let approval = fields.remove("approval");
    if !fields.is_empty() {
        return Err(invalid.into());
    }
    Ok(WriteForm {
        revision,
        request: WriteRequest {
            recipe,
            matching,
            on_match,
            approval,
            allow_missing_barcode,
        },
    })
}

/// Reviews the next page of an offerable recipe, or writes it when the form
/// carries the stamp of that review.
pub(super) async fn write(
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
    let form = match write_submission(form) {
        Ok(form) => form,
        Err(err) => return session.failure(&state, BatchError::Invalid(err)),
    };
    let request = form.request;
    let Some(canonical) = request
        .recipe
        .canonical()
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
    else {
        return session.failure(
            &state,
            BatchError::Unavailable("cannot write the canonical recipe".into()),
        );
    };
    let roles = link_roles(&request.recipe);
    let patrons = request.recipe.mapping.patrons.is_some();
    let picked = (
        request.matching,
        request.on_match,
        request.allow_missing_barcode,
    );
    match session
        .run(BatchCommand::RecipeWrite(
            id.clone(),
            form.revision,
            Box::new(request),
        ))
        .await
    {
        Ok(BatchReply::RecipeWrite(review)) => {
            let mut view = present_page(id, form.revision, canonical, picked, &roles, *review);
            view.patrons = patrons;
            session.page(
                &state,
                ImportView::RecipeWrite(Box::new(view)),
                StatusCode::OK,
                None,
                None,
            )
        }
        Err(err) => session.failure(&state, err),
        Ok(_) => session.error(
            &state,
            StatusCode::SERVICE_UNAVAILABLE,
            "import-unavailable",
            None,
        ),
    }
}

/// Shapes one page review for the staff screen.
pub(super) fn present_page(
    batch: String,
    revision: u64,
    canonical: String,
    (matching, on_match, without_barcode): (Matching, OnMatch, bool),
    roles: &[LinkRole],
    page: PageReview,
) -> RecipeWriteView {
    let review = page.review;
    let counts = &review.counts;
    let rule = match review.choice.rule {
        Some(MatchRule::Isbn) => "import-recipe-match-isbn",
        Some(MatchRule::Issn) => "import-recipe-match-issn",
        // A recipe's choice never holds the rules of a MARC record's own numbers.
        Some(MatchRule::KohaBiblionumber | MatchRule::ControlNumber) | None => {
            "import-recipe-match-none"
        }
    };
    RecipeWriteView {
        batch,
        revision,
        canonical,
        matching: matching_name(matching),
        create: on_match == OnMatch::Create,
        rule,
        committed: review.page.committed,
        end: review.page.end,
        total: review.page.total,
        counts: vec![
            ("import-recipe-new", counts.new),
            ("import-recipe-imported", counts.imported),
            ("import-recipe-differs", counts.differs),
            ("import-recipe-matched", counts.matched),
            ("import-recipe-refused", counts.refused),
            ("import-recipe-blank", counts.blank),
            ("import-recipe-left-out", counts.left_out),
            (
                "import-recipe-preserved",
                u64::try_from(counts.preserved_columns).unwrap_or(u64::MAX),
            ),
            (
                "import-recipe-other-members",
                u64::try_from(counts.other_members).unwrap_or(u64::MAX),
            ),
        ],
        differs: review
            .differs
            .iter()
            .map(|listed| {
                let change = listed.change.map(|change| match change {
                    Change::EditedInElzevir => "import-recipe-edited-here",
                    Change::ChangedInSource => "import-recipe-changed-source",
                });
                (listed.row, listed.properties.join(", "), change)
            })
            .collect(),
        refused: review.refused.iter().map(refused_title).collect(),
        untitled: untitled_rows(&review.untitled),
        preserved: review
            .preserved
            .iter()
            .map(|kept| (kept.header.clone(), kept.cells))
            .collect(),
        sample: review
            .sample
            .iter()
            .map(|record| record.work_title.clone())
            .collect(),
        stamp: page.stamp,
        written: page.written.map(|written| (written.created, written.bound)),
        without_barcode,
        items: review.items.as_ref().map(|items| RecipeWriteItems {
            counts: vec![
                ("import-recipe-items-new", items.counts.new),
                ("import-recipe-items-imported", items.counts.imported),
                ("import-recipe-items-differs", items.counts.differs),
                ("import-recipe-items-matched", items.counts.matched),
                ("import-recipe-items-refused", items.counts.refused),
            ],
            differs: items
                .differs
                .iter()
                .map(|listed| (listed.row, listed.fields.join(", ")))
                .collect(),
            refused: items
                .refused
                .iter()
                .map(|listed| (listed.row, refusal_key(listed.refusal.as_ref())))
                .collect(),
            sample: items
                .sample
                .iter()
                .map(|fields| (fields.barcode.clone(), fields.call_number.clone()))
                .collect(),
            left_out: items.left_out.as_ref().map(|left| {
                let rows: Vec<String> = left.rows.iter().map(u64::to_string).collect();
                (left.count, rows.join(", "))
            }),
            written: page
                .written
                .as_ref()
                .map(|written| (written.items_created, written.items_bound)),
        }),
        links: page_links(roles, &review.links),
        patrons: false,
        extent: ReviewExtent::Page,
    }
}

/// The rows left out for having no usable title, with their reasons.
pub(super) fn untitled_rows(rows: &[UntitledRow]) -> Vec<(u64, &'static str)> {
    rows.iter()
        .map(|one| {
            let reason = match one.reason {
                NoTitle::Blank => "import-recipe-untitled-blank",
                NoTitle::Refused => "import-recipe-untitled-refused",
            };
            (one.row, reason)
        })
        .collect()
}

/// The rows without a usable title, when the recipe may choose what becomes
/// of them: one whose copies come from another member may not.
fn untitled_view(recipe: &Recipe, found: Option<UntitledCount>) -> Option<RecipeUntitledView> {
    let left_out = recipe.mapping.untitled.is_some();
    if recipe.mapping.items.is_some() || (found.is_none() && !left_out) {
        return None;
    }
    Some(RecipeUntitledView {
        counts: vec![
            (
                "import-recipe-untitled-blank",
                found.map_or(0, |found| found.blank),
            ),
            (
                "import-recipe-untitled-refused",
                found.map_or(0, |found| found.refused),
            ),
        ],
        first: found.map(|found| found.first),
        left_out,
    })
}

/// The operator's matching pick as the forms send it.
pub(super) const fn matching_name(matching: Matching) -> &'static str {
    match matching {
        Matching::Default => "default",
        Matching::Isbn => "isbn",
        Matching::Issn => "issn",
        Matching::None => "none",
    }
}

/// The translated key of why an Item row cannot be written.
fn refusal_key(refusal: Option<&ItemRefusal>) -> &'static str {
    match refusal {
        Some(ItemRefusal::Title) => "import-recipe-item-refused-title",
        Some(ItemRefusal::RepeatedIdentity) => "import-recipe-item-refused-repeated-identity",
        // The sheet form's detail is English text, so only its kind is shown.
        Some(ItemRefusal::Field { .. }) | None => "import-recipe-item-refused-field",
        Some(ItemRefusal::MissingBarcode) => "import-recipe-item-refused-missing-barcode",
        Some(ItemRefusal::RepeatedBarcode) => "import-recipe-item-refused-repeated-barcode",
        Some(ItemRefusal::BarcodeTaken) => "import-recipe-item-refused-barcode-taken",
        Some(ItemRefusal::OtherInstance) => "import-recipe-item-refused-other-instance",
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

fn present(
    review: SourceReview<RecipeReview>,
    places: (Vec<String>, Vec<String>),
) -> Result<RecipeView, BatchError> {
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
    let columns = recipe_own::columns(recipe, headers);
    let key = recipe_own::keys(recipe);
    let items = items_view(recipe, review.report.rehearsal.items.as_ref(), places);
    let links = links_view(recipe, &review.report.rehearsal.links);
    // Taking sources needs the patrons permission, so whoever sees this
    // page may see the patron part of a mixed set (point 12).
    let patrons = recipe
        .mapping
        .patrons
        .clone()
        .map(|mapping| part(mapping, review.report.rehearsal.patrons.as_ref()));
    let member = recipe.mapping.patrons.as_ref().map(|part| part.member);
    let diagnosis = recipe_columns::view(&recipe.source, member, &review.report.rehearsal.columns);
    let rehearsal = review.report.rehearsal;
    let untitled = untitled_view(recipe, rehearsal.untitled);
    Ok(RecipeView {
        batch: review.batch,
        revision: review.revision,
        sha256: rehearsal.recipe_sha256,
        complete: rehearsal.status == Status::Complete,
        counts: vec![
            ("import-recipe-valid", rehearsal.valid),
            ("import-recipe-invalid", rehearsal.invalid),
            ("import-recipe-blank", rehearsal.blank),
            ("import-recipe-left-out", rehearsal.left_out),
        ],
        first_invalid: rehearsal.first_invalid,
        untitled,
        keys: rehearsal
            .keys
            .iter()
            .map(|k| (k.member, k.blank, k.duplicate))
            .collect(),
        references: rehearsal
            .references
            .iter()
            .map(|r| {
                (
                    r.member,
                    r.index,
                    r.blank,
                    r.unresolved,
                    r.orphans.is_some(),
                )
            })
            .collect(),
        personal: rehearsal
            .personal
            .iter()
            .map(|column| (column.position, column.header.clone()))
            .collect(),
        offerable: review.report.offerable,
        canonical,
        columns,
        own_links: recipe_own::offered(),
        key,
        targets: sheet::description_targets(),
        items,
        item_targets: item_targets(),
        links,
        patrons,
        diagnosis,
    })
}

/// The Items part of a recipe review: the item member's columns with their
/// targets, or a note that the Items are on the subject, and the rehearsal's
/// item row counts.
fn items_view(
    recipe: &Recipe,
    counted: Option<&ItemCount>,
    (branches, policies): (Vec<String>, Vec<String>),
) -> Option<RecipeItemsView> {
    let mapping = recipe.mapping.items.as_ref();
    let member = mapping
        .map(|items| items.member)
        .or_else(|| counted.map(|count| count.member))?;
    let headers = member
        .checked_sub(1)
        .and_then(|index| recipe.source.members.get(index))
        .map(|member| member.columns.as_slice())
        .unwrap_or_default();
    let columns = mapping
        .map(|items| {
            items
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
                .collect()
        })
        .unwrap_or_default();
    let choices = recipe.copy_choices().unwrap_or_default();
    Some(RecipeItemsView {
        member,
        on_subject: mapping.is_none(),
        counts: counted
            .map(|count| {
                vec![
                    ("import-recipe-valid", count.valid),
                    ("import-recipe-invalid", count.invalid),
                    ("import-recipe-blank", count.blank),
                ]
                .into_iter()
                .chain(
                    count
                        .copies
                        .map(|copies| ("import-recipe-copies-found", copies)),
                )
                .collect()
            })
            .unwrap_or_default(),
        first_invalid: counted.and_then(|count| count.first_invalid),
        columns,
        branch: recipe_own::copy_choice(choices.branch, branches),
        policy: recipe_own::copy_choice(choices.policy, policies),
        lack_place: recipe.copies_lack_place(),
    })
}
