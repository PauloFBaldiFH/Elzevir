// SPDX-License-Identifier: GPL-3.0-or-later
//! "+ Work": a new Work beside a stored one, as another expression in its Hub or as a
//! related Work (docs/specs/catalog/record-creation.md, items 23 to 28).

use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use elzevir_app::catalog::{InstanceChange, NewRecord, NewWorkRelation, WorkChange};
use elzevir_app::creating::new_record;
use elzevir_app::editing::FieldError;
use elzevir_app::expression::NewWorkKind;
use elzevir_app::form_demands::Left;
use elzevir_domain::catalog::{InstanceId, WorkId, WorkRelationKind};
use elzevir_domain::form_template::RecordKinds;
use elzevir_domain::statement::Description;
use elzevir_web_templates::{FormPart, I18n, NewRecordForm, RelationChoice, RelationOption};
use serde::Deserialize;

use crate::creating::{BOTH, from_draft};
use crate::editing::{FormChange, apply, authorize, instance_changes, invalid, work_changes};
use crate::form_sections::{instance_sections, work_sections};
use crate::form_templates::demands::refused_new;
use crate::form_templates::lens::Lenses;
use crate::new_record::{FromDraft, blank, drafted, draw, mark, read, refused};
use crate::{AppState, render};

/// The parts of the stored Work the new one starts with, marked "inherited" until the
/// cataloguer confirms them (item 25): an expression keeps its creator, subjects and
/// classification, and a related Work most often shares them too.
const CARRIED_WORK: &[&str] = &["Classes", "Contributions", "Subjects", "Classifications"];

/// `GET /equipe/acervo/instancia/{id}/nova-obra`: the "+ Work" form beside the Work of
/// Instance `{id}` (items 23 to 25).
pub(crate) async fn new_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(params): Query<FromDraft>,
) -> Response {
    if let Some(refused) = refused(&state, &headers) {
        return refused;
    }
    let source = match read(&state, InstanceId(id)).await {
        Ok(Some(record)) => record,
        Ok(None) => return (StatusCode::NOT_FOUND, "no such record").into_response(),
        Err(response) => return response,
    };
    let catalog = Arc::clone(&state.inner.opac.catalog);
    let Ok(Ok(Some(view))) =
        tokio::task::spawn_blocking(move || catalog.instance(InstanceId(id))).await
    else {
        return (StatusCode::SERVICE_UNAVAILABLE, "catalog unavailable").into_response();
    };
    let t = &state.inner.i18n;
    let mut lenses = Lenses::load(&state, None, params.modelo).await;
    let mut form = work_form(t, view.work, &source);
    let mut start = started_from(&source);
    if let Some(key) = &params.rascunho {
        let drafted = match drafted(&state, key) {
            Ok(drafted) => drafted,
            Err(refused) => return *refused,
        };
        // The draft says its own contributors and subjects: nothing is carried over.
        for part in &mut form.parts {
            part.sections = if part.name == "work" {
                work_sections(t, &drafted.start)
            } else {
                instance_sections(t, &drafted.start)
            };
        }
        form.draft = Some(drafted.note);
        start = drafted.start;
    } else {
        lenses = lenses.fresh(&state);
    }
    draw(&mut form, &lenses, &start);
    render(&form)
}

/// The form: the relation first, then a Work and its first Instance as in a new family.
fn work_form<'a>(t: &'a I18n, of: WorkId, source: &NewRecord) -> NewRecordForm<'a> {
    let start = started_from(source);
    NewRecordForm {
        t,
        endpoint: format!("/equipe/acervo/obra/{}/obras", of.0),
        // Shaped as a family: a Work part and an Instance part.
        create: "family",
        heading_key: "new-work-heading",
        submit_key: "new-create",
        parts: vec![
            FormPart {
                name: "work",
                heading_key: "new-work-part",
                sections: mark(
                    CARRIED_WORK,
                    work_sections(t, &start),
                    Some("new-work-inherited"),
                ),
            },
            FormPart {
                name: "instance",
                heading_key: "new-instance-part",
                sections: instance_sections(t, &start),
            },
        ],
        station: None,
        draft: None,
        authority_station: None,
        relation: Some(RelationChoice {
            work_title: source.work_title.clone(),
            options: NewWorkKind::ALL.into_iter().map(option).collect(),
        }),
        starts: Vec::new(),
        lens: None,
        keeps_defaults: false,
    }
}

/// What the new Work starts with: the stored Work's classes, content, creator and other
/// contributors, subjects and classification, and the Instance's classes. Its title,
/// languages and summary are its own, so they start empty.
fn started_from(source: &NewRecord) -> NewRecord {
    let mut start = blank();
    start.work_description = Description {
        classes: source.work_description.classes.clone(),
        statements: source
            .work_description
            .statements
            .iter()
            // The classifications go with the main number, so its edition goes too.
            .filter(|statement| matches!(statement.property.as_str(), "content" | "classification"))
            .cloned()
            .collect(),
    };
    start.contributions.clone_from(&source.contributions);
    start.subjects.clone_from(&source.subjects);
    start.classification.clone_from(&source.classification);
    start
        .classification_scheme
        .clone_from(&source.classification_scheme);
    start
        .instance
        .description
        .classes
        .clone_from(&source.instance.description.classes);
    start
}

const fn option(kind: NewWorkKind) -> RelationOption {
    let (label_key, hint_key) = match kind {
        NewWorkKind::Expression => ("new-work-expression", "new-work-expression-hint"),
        NewWorkKind::Translation | NewWorkKind::Related(WorkRelationKind::TranslationOf) => {
            ("new-work-translation", "new-work-translation-hint")
        }
        NewWorkKind::Related(WorkRelationKind::AdaptationOf) => {
            ("new-work-derivative", "new-work-derivative-hint")
        }
        NewWorkKind::Related(WorkRelationKind::PartOf) => {
            ("new-work-part-of", "new-work-part-of-hint")
        }
        NewWorkKind::Related(WorkRelationKind::SupplementTo) => {
            ("new-work-supplement", "new-work-supplement-hint")
        }
        NewWorkKind::Related(WorkRelationKind::ContinuationOf) => {
            ("new-work-continues", "new-work-continues-hint")
        }
    };
    RelationOption {
        property: kind.property(),
        label_key,
        hint_key,
    }
}

/// A new Work as the "+ Work" form sends it.
#[derive(Deserialize)]
pub(crate) struct NewWorkBody {
    /// The BIBFRAME property of the relation chosen (item 24).
    relation: String,
    #[serde(default)]
    work: Vec<FormChange<WorkChange>>,
    #[serde(default)]
    instance: Vec<FormChange<InstanceChange>>,
    /// The key of the draft the new Work comes from (docs/specs/catalog/copy-cataloging.md,
    /// item 27c).
    #[serde(default)]
    draft: Option<String>,
    /// "Create anyway": the possible duplicates were seen (item 33).
    #[serde(default)]
    confirmed: bool,
    /// The choice of its form, by which its record template is known
    /// (docs/specs/catalog/record-templates.md, item 8a).
    #[serde(default)]
    template: Option<String>,
}

/// `POST /equipe/acervo/obra/{id}/obras` (item 26).
pub(crate) async fn create_work(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(body): Json<NewWorkBody>,
) -> Response {
    let session = match authorize(&state, &headers) {
        Ok(session) => session,
        Err(status) => return status.into_response(),
    };
    let Some(kind) = NewWorkKind::parse(&body.relation) else {
        return invalid(
            &state,
            &[FieldError {
                field: "relation",
                message_key: "new-work-relation-unknown",
            }],
        );
    };
    let (work, instance) = match (work_changes(body.work), instance_changes(body.instance)) {
        (Ok(work), Ok(instance)) => (work, instance),
        (work, instance) => {
            let errors: Vec<_> = work
                .err()
                .into_iter()
                .chain(instance.err())
                .flatten()
                .collect();
            return invalid(&state, &errors);
        }
    };
    match new_record(work, instance) {
        Ok(mut record) => {
            let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
            // The relation the form asks first is of the new Work too.
            let mut whole = record.clone();
            (whole.relations).extend(kind.relation().map(|kind| NewWorkRelation {
                kind,
                work: WorkId(id),
            }));
            let left = Left::stored(&whole);
            let draft = body.draft.as_deref();
            let refused = refused_new(&state, body.template, &kinds, &BOTH, left, draft);
            if let Some(refused) = refused.await {
                return refused;
            }
            if let Some(key) = &body.draft {
                record.source = match from_draft(&state, key, &mut record.instance) {
                    Ok(source) => source,
                    Err(refused) => return *refused,
                };
            }
            if !body.confirmed
                && let Some(duplicates) = crate::duplicates::refused(
                    &state,
                    crate::duplicates::Created::Instance(Box::new(record.instance.clone())),
                )
                .await
            {
                return duplicates;
            }
            apply(&state, &session, kind.edit(WorkId(id), record)).await
        }
        Err(errors) => invalid(&state, &errors),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_carried_parts_are_fields_of_the_work_form() {
        let t = I18n::english().unwrap();
        let form = work_form(&t, WorkId(1), &blank());
        let work = form.parts.iter().find(|part| part.name == "work").unwrap();
        let changes: Vec<&str> = work
            .sections
            .iter()
            .flat_map(|section| &section.fields)
            .map(|field| field.change)
            .collect();
        for carried in CARRIED_WORK {
            assert!(changes.contains(carried), "{carried}");
        }
    }

    #[test]
    fn every_relation_has_its_texts_in_both_languages() {
        for t in [I18n::english().unwrap(), I18n::portuguese().unwrap()] {
            for kind in NewWorkKind::ALL {
                let option = option(kind);
                for key in [option.label_key, option.hint_key] {
                    assert_ne!(t.get(key), key, "{key}");
                }
            }
        }
    }
}
