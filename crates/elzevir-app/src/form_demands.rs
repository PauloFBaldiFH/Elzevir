// SPDX-License-Identifier: GPL-3.0-or-later
//! What a record template asks of a record that a person creates or saves
//! (docs/specs/catalog/record-templates.md, items 8 to 9).

use elzevir_domain::catalog::{NoteKind, WorkRelationKind};
use elzevir_domain::form_template::{Demand, FieldName, FormTemplate, RecordKinds, TemplateField};
use elzevir_domain::statement::{Description, EntityKind, Value};

use crate::catalog::NewRecord;
use crate::form_templates::{FormChoice, FormLens, KeptTemplate, lens, lens_by_kind};
use crate::hosts::described_host;

/// The template whose demands hold for a record of `kinds` (item 8a): the one chosen, or
/// the one of its kind, also while the form shows every field.
#[must_use]
pub fn in_force<'a>(
    templates: &'a [KeptTemplate],
    choice: Option<FormChoice>,
    kinds: &RecordKinds,
) -> Option<&'a KeptTemplate> {
    let drawn = match choice {
        Some(FormChoice::Complete) | None => lens_by_kind(templates, kinds),
        Some(FormChoice::Template(_)) => lens(templates, choice, kinds),
    };
    match drawn {
        FormLens::Template(kept) => Some(kept),
        FormLens::Complete | FormLens::Tied(_) => None,
    }
}

/// A record as a form leaves it: what it has, and whether its "Contained in" field, which
/// is no part of it, names a host.
#[derive(Debug, Clone, Copy)]
pub struct Left<'a> {
    /// The record.
    pub record: &'a NewRecord,
    /// Whether it has a host.
    pub host: bool,
}

impl<'a> Left<'a> {
    /// A record as it is stored: a host is one of its statements.
    #[must_use]
    pub fn stored(record: &'a NewRecord) -> Self {
        let mut statements = record.instance.description.statements.iter();
        Self {
            record,
            host: statements.any(|statement| described_host(statement).is_some()),
        }
    }
}

/// The fields of `entity` that `template` requires and the new record `left` has not.
#[must_use]
pub fn missing_in_new<'a>(
    template: &'a FormTemplate,
    entity: EntityKind,
    left: Left<'_>,
) -> Vec<&'a TemplateField> {
    required(template, entity)
        .filter(|kept| !has_value(left, kept.field))
        .collect()
}

/// The fields of `entity` that `template` requires, that `before` had and that a save
/// leaves empty. What the record already lacked is not refused.
#[must_use]
pub fn emptied<'a>(
    template: &'a FormTemplate,
    entity: EntityKind,
    before: Left<'_>,
    after: Left<'_>,
) -> Vec<&'a TemplateField> {
    required(template, entity)
        .filter(|kept| has_value(before, kept.field) && !has_value(after, kept.field))
        .collect()
}

fn required(template: &FormTemplate, entity: EntityKind) -> impl Iterator<Item = &TemplateField> {
    template
        .fields()
        .filter(move |kept| kept.demand == Demand::Required && kept.field.entity() == entity)
        // A record without a title is refused before any template is read.
        .filter(|kept| !kept.field.is_fixed())
}

/// Whether the record has a value in `field`, in its own place or as a statement: the same
/// answer as the list of incomplete records gives of what is stored (item 8b). Of an Item
/// it says nothing, so it is taken as filled (item 8c).
#[must_use]
pub fn has_value(left: Left<'_>, field: FieldName) -> bool {
    field.entity() == EntityKind::Item || values(left, field) > 0
}

/// How many values the record has in `field`, in its own place and as statements; none for
/// an Item.
#[must_use]
pub(crate) fn values(left: Left<'_>, field: FieldName) -> usize {
    let Left { record, host } = left;
    let related = |kind| {
        let relations = record.relations.iter();
        relations.filter(|relation| relation.kind == kind).count()
    };
    let (own, description) = match field.entity() {
        EntityKind::Work => (
            match field.property() {
                "title" => one(Some(&record.work_title)),
                "contribution" => record.contributions.len(),
                "subject" => record.subjects.len(),
                "language" => record.languages.len(),
                "classification" => one(record.classification.as_deref()),
                "summary" => one(record.summary.as_deref()),
                "intendedAudience" => one(record.audience.as_deref()),
                "translationOf" => related(WorkRelationKind::TranslationOf),
                "derivativeOf" => related(WorkRelationKind::AdaptationOf),
                "partOf" => related(WorkRelationKind::PartOf),
                "supplementTo" => related(WorkRelationKind::SupplementTo),
                "continues" => related(WorkRelationKind::ContinuationOf),
                _ => 0,
            },
            &record.work_description,
        ),
        EntityKind::Instance => {
            let instance = &record.instance;
            let noted = |contents: bool| {
                let notes = instance.notes.iter();
                notes
                    .filter(|note| (note.kind == NoteKind::Contents) == contents)
                    .count()
            };
            (
                match field.property() {
                    "title" => one(Some(&instance.title)),
                    "editionStatement" => one(instance.edition.as_deref()),
                    "provisionActivity.place" => one(instance.place.as_deref()),
                    "provisionActivity.agent" => one(instance.publisher.as_deref()),
                    "provisionActivity.date" => one(instance.date.as_deref()),
                    "extent" => one(instance.extent.as_deref()),
                    "seriesStatement" => one(instance.series.as_deref()),
                    "identifiedBy" => instance.identifiers.len(),
                    "note" => noted(false),
                    "tableOfContents" => noted(true),
                    "partOf" => usize::from(host),
                    _ => 0,
                },
                &instance.description,
            )
        }
        EntityKind::Hub | EntityKind::Item => return 0,
    };
    own + stated(description, field.property()).count()
}

/// One for a text that says something.
fn one(text: Option<&str>) -> usize {
    usize::from(text.is_some_and(|text| !text.trim().is_empty()))
}

/// The values that the statements of `property` say.
pub(crate) fn stated<'a>(
    description: &'a Description,
    property: &str,
) -> impl Iterator<Item = &'a Value> {
    description
        .statements
        .iter()
        .filter(move |statement| statement.property == property)
        .map(|statement| &statement.value)
        .filter(|value| match value {
            Value::Literal { text, .. } => !text.trim().is_empty(),
            _ => true,
        })
}

#[cfg(test)]
#[path = "form_demands_tests.rs"]
mod tests;
