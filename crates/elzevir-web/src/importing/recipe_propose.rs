// SPDX-License-Identifier: GPL-3.0-or-later
//! The catalog recipe proposed for a source set, with the references in
//! doubt for the operator to choose (ADR 0036, spec `import-recipe.md`,
//! "Choosing among alternatives").
use super::{AppState, ImportSession, tokens_match};
use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use elzevir_app::import::batches::{
    BatchCommand, BatchError, BatchReply, CatalogProposal, ProposeRequest, SourceReview,
};
use elzevir_app::import::recipe::propose::{Alternatives, Choice, Disagreement, Proposal};
use elzevir_app::import::recipe::ready::{CopiesAt, Known};
use elzevir_app::import::recipe::{Chosen, Recipe};
use elzevir_web_templates::{
    AlternativeOption, AlternativesView, ImportView, KnownTablesView, ProposalView,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Most choices one form may carry, as many as a member's foreign keys.
const MAX_CHOICES: usize = 64;

/// Reads the form once: a repeated, unknown or malformed field refuses it.
fn submission(form: Vec<(String, String)>) -> Result<(u64, ProposeRequest), String> {
    let invalid = "invalid proposal form";
    let mut fields = BTreeMap::new();
    for (key, value) in form {
        if fields.insert(key, value).is_some() {
            return Err(invalid.into());
        }
    }
    // The handler checked the token before the form was read.
    fields.remove("csrf");
    let number = |value: String| value.parse().map_err(|_| invalid);
    let revision = number(fields.remove("revision").ok_or(invalid)?)?;
    let subject = fields
        .remove("subject")
        .map(|value| value.parse().map_err(|_| invalid))
        .transpose()?;
    // Both, or neither: a copy needs a branch and a policy.
    let copies = match (fields.remove("branch"), fields.remove("policy")) {
        (Some(branch), Some(policy)) if !branch.is_empty() && !policy.is_empty() => {
            Some(CopiesAt { branch, policy })
        }
        _ => None,
    };
    let mut choices = Vec::new();
    for (key, value) in fields {
        let child = key.strip_prefix("choose-").ok_or(invalid)?;
        if value.is_empty() {
            continue;
        }
        let (member, columns) = child.split_once('-').ok_or(invalid)?;
        let choice: Choice = format!("{member}:{columns}={value}")
            .parse()
            .map_err(|_| invalid)?;
        choices.push(choice);
    }
    if choices.len() > MAX_CHOICES {
        return Err(invalid.into());
    }
    Ok((
        revision,
        ProposeRequest {
            subject,
            copies,
            choices,
        },
    ))
}

/// Proposes a catalog draft for the set, applying the posted choices.
/// Nothing is stored; the draft goes to the recipe review from there.
pub(super) async fn propose(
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
    let first = !form.iter().any(|(key, _)| key == "subject");
    let (revision, mut request) = match submission(form) {
        Ok(form) => form,
        Err(err) => return session.failure(&state, BatchError::Invalid(err)),
    };
    let places = places(&state).await;
    // A library with one branch and one policy has nothing to choose.
    if first && let ([branch], [policy]) = (places.0.as_slice(), places.1.as_slice()) {
        request.copies = Some(CopiesAt {
            branch: branch.clone(),
            policy: policy.clone(),
        });
    }
    let copies = request.copies.clone().unwrap_or_default();
    match session
        .run(BatchCommand::Propose(id, revision, Box::new(request)))
        .await
    {
        Ok(BatchReply::Proposal(review)) => match present(*review, places, copies) {
            Ok(view) => session.page(
                &state,
                ImportView::Proposal(Box::new(view)),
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

/// The names of the branches and of the circulation policies; none when they
/// cannot be read, and the draft then has no copy.
pub(super) async fn places(state: &AppState) -> (Vec<String>, Vec<String>) {
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let codes = tokio::task::spawn_blocking(move || catalog.codes_for_new_items()).await;
    let Ok(Ok(codes)) = codes else {
        return Default::default();
    };
    (
        codes.branches.into_iter().map(|row| row.name).collect(),
        codes.policies.into_iter().map(|row| row.name).collect(),
    )
}

/// Names a key as its table's file name and its columns' headers.
fn side(recipe: &Recipe, files: &[String], member: usize, columns: &[usize]) -> String {
    let file = member
        .checked_sub(1)
        .and_then(|index| files.get(index))
        .map_or("?", String::as_str);
    let headers: Vec<&str> = columns
        .iter()
        .map(|&position| {
            member
                .checked_sub(1)
                .and_then(|index| recipe.source.members.get(index))
                .and_then(|m| position.checked_sub(1).and_then(|p| m.columns.get(p)))
                .map_or("?", |column| column.header.as_str())
        })
        .collect();
    format!("{member} · {file} · {}", headers.join(" + "))
}

/// Joins positions with `+`, as a choice names them.
fn joined(positions: &[usize]) -> String {
    positions
        .iter()
        .map(usize::to_string)
        .collect::<Vec<_>>()
        .join("+")
}

fn present(
    review: SourceReview<CatalogProposal>,
    (branches, policies): (Vec<String>, Vec<String>),
    copies: CopiesAt,
) -> Result<ProposalView, BatchError> {
    let SourceReview {
        batch,
        revision,
        sources,
        report,
        ..
    } = review;
    let CatalogProposal {
        positions,
        proposal,
        known,
    } = report;
    let known = known.map(|system| KnownTablesView {
        name: match system {
            Known::BibliotecaFacil => "Biblioteca Fácil",
        },
        branches,
        policies,
        branch: copies.branch,
        policy: copies.policy,
    });
    let recipe = &proposal.recipe;
    let files: Vec<String> = positions
        .iter()
        .map(|&position| {
            sources
                .members
                .iter()
                .find(|member| member.position == position)
                .map_or_else(String::new, |member| member.name.clone())
        })
        .collect();
    let members = positions
        .iter()
        .zip(&files)
        .enumerate()
        .map(|(index, (&position, file))| (index + 1, position, file.clone()))
        .collect();
    let (written, chosen) = written(&proposal, &files);
    let primary = proposal
        .declared_primary
        .iter()
        .map(|key| side(recipe, &files, key.member, &key.columns))
        .collect();
    let disagreements = proposal
        .disagreements
        .iter()
        .map(|key| disagreement(recipe, &files, key, &chosen))
        .collect();
    let with_orphans = proposal
        .with_orphans
        .iter()
        .map(|pair| {
            (
                side(recipe, &files, pair.member, &pair.columns),
                side(recipe, &files, pair.parent, &pair.key),
                pair.orphans,
                pair.orphan_values,
            )
        })
        .collect();
    let alternatives = proposal
        .alternatives
        .iter()
        .map(|key| alternatives(recipe, &files, key, &chosen))
        .collect();
    let canonical = String::from_utf8(
        recipe
            .canonical()
            .map_err(|error| BatchError::Invalid(error.to_string()))?,
    )
    .map_err(|error| BatchError::Invalid(error.to_string()))?;
    Ok(ProposalView {
        batch,
        revision,
        members,
        subject: recipe.mapping.subject,
        known,
        primary,
        written,
        disagreements,
        with_orphans,
        alternatives,
        canonical,
    })
}

/// A chosen reference: child member and columns, parent member and key.
type ChosenKey = (usize, Vec<usize>, usize, Vec<usize>);

/// The references in the draft, as child, parent and the text that says who
/// decided it, with the ones a person chose apart so their options show as
/// checked.
fn written(
    proposal: &Proposal,
    files: &[String],
) -> (Vec<(String, String, &'static str)>, Vec<ChosenKey>) {
    let recipe = &proposal.recipe;
    let mut written = Vec::new();
    let mut chosen = Vec::new();
    for (index, member) in recipe.source.members.iter().enumerate() {
        for reference in member.foreign_keys.iter().flatten() {
            let person = reference.chosen == Some(Chosen::Person);
            if person {
                chosen.push((
                    index + 1,
                    reference.columns.clone(),
                    reference.member,
                    reference.key.clone(),
                ));
            }
            let declared = proposal.declared.iter().any(|key| {
                key.member == index + 1
                    && key.columns == reference.columns
                    && key.reference.parent == reference.member
                    && key.reference.key == reference.key
            });
            let by = match (person, declared) {
                (true, _) => "import-propose-by-you",
                (_, true) => "import-propose-by-source",
                _ => "import-propose-by-values",
            };
            written.push((
                side(recipe, files, index + 1, &reference.columns),
                side(recipe, files, reference.member, &reference.key),
                by,
            ));
        }
    }
    (written, chosen)
}

/// One key in doubt as its group of choices.
fn alternatives(
    recipe: &Recipe,
    files: &[String],
    key: &Alternatives,
    chosen: &[ChosenKey],
) -> AlternativesView {
    let options: Vec<AlternativeOption> = key
        .options
        .iter()
        .map(|option| AlternativeOption {
            value: format!("{}:{}", option.parent, joined(&option.key)),
            parent: side(recipe, files, option.parent, &option.key),
            declared: false,
            matched: option.matched,
            orphans: option.orphans,
            weight: option.weight.unwrap_or(0),
            competing: option.competing,
            chosen: chosen.contains(&(
                key.member,
                key.columns.clone(),
                option.parent,
                option.key.clone(),
            )),
        })
        .collect();
    AlternativesView {
        field: format!("choose-{}-{}", key.member, joined(&key.columns)),
        child: side(recipe, files, key.member, &key.columns),
        nonblank: key.nonblank,
        distinct: key.distinct,
        undecided: !options.iter().any(|option| option.chosen),
        options,
    }
}

/// A key on which the source and its values differ, as its group of choices:
/// what the source declares first.
fn disagreement(
    recipe: &Recipe,
    files: &[String],
    key: &Disagreement,
    chosen: &[ChosenKey],
) -> AlternativesView {
    let inferred = Alternatives {
        member: key.member,
        columns: key.columns.clone(),
        nonblank: 0,
        distinct: 0,
        sole: false,
        options: key.inferred.clone(),
    };
    let mut view = alternatives(recipe, files, &inferred, chosen);
    let declared = key.declared.iter().map(|parent| AlternativeOption {
        value: format!("{}:{}", parent.parent, joined(&parent.key)),
        parent: side(recipe, files, parent.parent, &parent.key),
        declared: true,
        matched: 0,
        orphans: 0,
        weight: 0,
        competing: false,
        chosen: chosen.contains(&(
            key.member,
            key.columns.clone(),
            parent.parent,
            parent.key.clone(),
        )),
    });
    view.options.splice(0..0, declared);
    view.undecided = !view.options.iter().any(|option| option.chosen);
    view
}
