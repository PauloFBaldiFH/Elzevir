// SPDX-License-Identifier: GPL-3.0-or-later
//! A record found in another catalog beside the stored one, and the parts of it that
//! complete the stored one (docs/specs/catalog/copy-cataloging.md, items 25, 25a and 29).

use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use elzevir_app::catalog::{InstanceUpdate, InstanceView, NewRecord, WorkUpdate};
use elzevir_app::draft_comparison::{
    Block, Compared, Part, Said, Standing, compare, instance_completion, work_completion,
};
use elzevir_app::editing::{Edit, FieldError, validate_instance_changes, validate_work_changes};
use elzevir_data::bibframe;
use elzevir_domain::catalog::InstanceId;
use elzevir_web_templates::{
    BesideRow, ComparedBlock, ComparedValue, DraftComparison, FieldValue, I18n,
};
use serde::Deserialize;

use crate::editing::{apply, authorize, invalid};
use crate::new_record::{Drafted, drafted, refused};
use crate::record_comparing::Names;
use crate::record_fields::{
    agent_key, identifier_key, joined, note_key, plain, read_record, subject_key,
};
use crate::{AppState, concepts, render};

pub(crate) fn routes() -> Router<AppState> {
    Router::new()
        .route("/equipe/acervo/instancia/{id}/comparar", get(comparison))
        .route("/equipe/acervo/instancia/{id}/completar", post(complete))
}

/// Query string of the comparison.
#[derive(Deserialize)]
pub(crate) struct ComparisonParams {
    /// The key of the draft.
    rascunho: String,
    /// `obra` when the record is another Instance of the same Work.
    so: Option<String>,
}

/// `GET /equipe/acervo/instancia/{id}/comparar`: the parts of the draft beside those of
/// the Instance and of its Work, as an HTML fragment.
async fn comparison(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<ComparisonParams>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let found = match drafted(&state, &params.rascunho) {
        Ok(Drafted { start, .. }) => start,
        Err(refused) => return *refused,
    };
    // The versions first: a change made in between makes the page stale, never wrong.
    let view = match view(&state, InstanceId(id)).await {
        Ok(view) => view,
        Err(refused) => return refused,
    };
    let stored = match read_record(&state, InstanceId(id)).await {
        Ok((stored, _)) => stored,
        Err(refused) => return refused,
    };
    let t = &state.inner.i18n;
    let block = |block, version| ComparedBlock {
        name: name_of(block),
        version,
        rows: compare(block, &stored, &found)
            .iter()
            .map(|compared| row(t, block, compared))
            .collect(),
    };
    let mut blocks = vec![block(Block::Work, view.work_version)];
    if params.so.as_deref() != Some("obra") {
        blocks.push(block(Block::Instance, view.version));
    }
    render(&DraftComparison {
        t,
        endpoint: format!("/equipe/acervo/instancia/{id}/completar"),
        draft: params.rascunho,
        title: view.title,
        blocks,
    })
}

async fn view(state: &AppState, id: InstanceId) -> Result<InstanceView, Response> {
    let catalog = std::sync::Arc::clone(&state.inner.opac.catalog);
    match tokio::task::spawn_blocking(move || catalog.instance(id)).await {
        Ok(Ok(Some(view))) => Ok(view),
        Ok(Ok(None)) => Err((StatusCode::NOT_FOUND, "no such record").into_response()),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response()),
    }
}

/// What the cataloger marked in one block.
#[derive(Deserialize)]
struct Marked {
    /// The key of the draft.
    draft: String,
    /// `work` or `instance`.
    block: String,
    /// The version of the block when it was compared.
    version: i64,
    /// The names of the parts.
    parts: Vec<String>,
}

/// `POST /equipe/acervo/instancia/{id}/completar`: adds the marked parts of the draft to
/// one block, by the command of that block.
async fn complete(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<Marked>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let found = match drafted(&state, &body.draft) {
        Ok(Drafted { start, .. }) => start,
        Err(_) => return refusal(&state, "draft", "draft-expired"),
    };
    let (view, stored) = match (
        view(&state, InstanceId(id)).await,
        read_record(&state, InstanceId(id)).await,
    ) {
        (Ok(view), Ok((stored, _))) => (view, stored),
        (Err(refused), _) | (_, Err(refused)) => return refused,
    };
    let marked: BTreeSet<Part> = body
        .parts
        .iter()
        .filter_map(|name| Part::named(name))
        .collect();
    match edit(&view, &body, &stored, &found, &marked) {
        Ok(Some(edit)) => apply(&state, &session, edit).await,
        Ok(None) => refusal(&state, "parts", "draft-complete-nothing"),
        Err(errors) => invalid(&state, &errors),
    }
}

/// The edit that adds `marked`; `None` when it would add nothing.
fn edit(
    view: &InstanceView,
    body: &Marked,
    stored: &NewRecord,
    found: &NewRecord,
    marked: &BTreeSet<Part>,
) -> Result<Option<Edit>, Vec<FieldError>> {
    if body.block == name_of(Block::Work) {
        let mut changes = work_completion(stored, found, marked);
        validate_work_changes(&mut changes)?;
        return Ok((!changes.is_empty()).then(|| {
            Edit::Work(WorkUpdate {
                work: view.work,
                row_version: body.version,
                changes,
            })
        }));
    }
    let mut changes = instance_completion(stored, found, marked);
    validate_instance_changes(&mut changes)?;
    Ok((!changes.is_empty()).then(|| {
        Edit::Instance(InstanceUpdate {
            instance: view.id,
            row_version: body.version,
            changes,
        })
    }))
}

fn refusal(state: &AppState, field: &'static str, message_key: &'static str) -> Response {
    invalid(state, &[FieldError { field, message_key }])
}

const fn name_of(block: Block) -> &'static str {
    match block {
        Block::Work => "work",
        Block::Instance => "instance",
    }
}

fn row(t: &I18n, block: Block, compared: &Compared) -> BesideRow {
    // An added contributor may change on its way (it stops being the main one), so what is
    // added is found by its text.
    let added: Vec<String> = compared
        .adds
        .iter()
        .map(|value| shown(t, value).text)
        .collect();
    let there = compared.there.iter().map(|value| {
        let value = shown(t, value);
        ComparedValue {
            added: added.contains(&value.text),
            value,
        }
    });
    BesideRow {
        name: compared.part.name(),
        label: label(t, block, &compared.part),
        standing_key: match compared.standing {
            Standing::Equal => "draft-beside-equal",
            Standing::OnlyHere => "draft-beside-here",
            Standing::OnlyThere => "draft-beside-there",
            Standing::Different => "draft-beside-different",
        },
        here: compared.here.iter().map(|value| shown(t, value)).collect(),
        there: there.collect(),
    }
}

fn label(t: &I18n, block: Block, part: &Part) -> String {
    t.get(match (part, block) {
        (Part::Title, Block::Work) => "staff-fields-preferred-title",
        (Part::Title, Block::Instance) => "staff-fields-title",
        (Part::Classes, Block::Work) => "staff-fields-work-classes",
        (Part::Classes, Block::Instance) => "staff-fields-instance-classes",
        (Part::Contributions, _) => "staff-fields-contributions",
        (Part::Languages, _) => "staff-fields-languages",
        (Part::Subjects, _) => "staff-fields-subjects",
        (Part::Classification, _) => "staff-fields-classification",
        (Part::Summary, _) => "staff-fields-summary",
        (Part::Audience, _) => "staff-fields-audience",
        (Part::Edition, _) => "staff-fields-edition",
        (Part::Place, _) => "staff-fields-place",
        (Part::Publisher, _) => "staff-fields-publisher",
        (Part::Date, _) => "staff-fields-date",
        (Part::Extent, _) => "staff-fields-extent",
        (Part::Series, _) => "staff-fields-series",
        (Part::Identifiers, _) => "staff-fields-identifiers",
        (Part::Notes, _) => "staff-summary-notes",
        (Part::Property(name), _) => return Names { t, titles: &[] }.property(name),
    })
}

/// A value in one line, with what is said of it after it.
fn shown(t: &I18n, value: &Said) -> FieldValue {
    let (text, qualifier) = match value {
        Said::Text(text) => return plain(text),
        Said::Language(code) => return plain(&concepts::name_and_code(t, "languages", code)),
        Said::Class(name) => {
            let label = bibframe::class(name).map_or(name.as_str(), |class| class.label);
            return plain(&t.ontology(name, label));
        }
        Said::Statement(statement) => return Names { t, titles: &[] }.said(statement),
        Said::Number { number, scheme } => (number, scheme.clone()),
        Said::Contributor(who) => (
            &who.heading,
            who.role
                .clone()
                .or_else(|| Some(t.get(agent_key(who.kind)))),
        ),
        Said::Subject(subject) => (&subject.heading, Some(t.get(subject_key(subject.kind)))),
        Said::Identifier(identifier) => (
            &identifier.value,
            joined(
                [
                    Some(t.get(identifier_key(identifier.kind))),
                    identifier.qualifier.clone(),
                ]
                .into_iter()
                .flatten(),
            ),
        ),
        Said::Note(note) => (&note.text, Some(t.get(note_key(note.kind)))),
    };
    FieldValue {
        text: text.clone(),
        qualifier,
    }
}
