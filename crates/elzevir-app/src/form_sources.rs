// SPDX-License-Identifier: GPL-3.0-or-later
//! What a person writes in a record that its template does not take: a value from outside
//! the source of the field, or a second value where it takes one
//! (docs/specs/catalog/record-templates.md, items 21 and 24 to 26).

use elzevir_domain::catalog::{AgentKind, SubjectKind};
use elzevir_domain::form_template::{FieldName, FormTemplate, TemplateField, ValueSource};
use elzevir_domain::statement::{EntityKind, Statement, Value};

use crate::catalog::NewRecord;
use crate::form_demands::{Holds, Left, stated, values};
use crate::form_templates::KeptList;

/// Why a field was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Strayed {
    /// This text is not on the library's list.
    NotListed(String),
    /// A text or an address is in the place of a value of the official list.
    NotOfficial,
    /// This heading is of a kind of authority the field does not take, or is a term of no
    /// list of authorities.
    WrongKind(String),
    /// It has more than one value, and more than it had.
    Several,
}

/// The fields of `entity` that `after` fills with something the `template` does not take.
/// What `before` had, the stored record or the draft it comes from, is not refused
/// (item 24).
#[must_use]
pub fn strayed<'a, 'l, H: Holds<'l>>(
    template: &'a FormTemplate,
    entity: EntityKind,
    lists: &[KeptList],
    before: Option<H>,
    after: H,
) -> Vec<(&'a TemplateField, Strayed)> {
    template
        .fields()
        .filter(|kept| kept.field.entity() == entity && !kept.field.is_fixed())
        .filter_map(|kept| Some((kept, strays(kept, lists, before, after)?)))
        .collect()
}

fn strays<'l, H: Holds<'l>>(
    kept: &TemplateField,
    lists: &[KeptList],
    before: Option<H>,
    after: H,
) -> Option<Strayed> {
    let field = kept.field;
    let outside = match kept.source.as_ref() {
        None => None,
        Some(ValueSource::List(id)) => {
            // A list that could not be read says nothing of the values.
            let list = &lists.iter().find(|kept| kept.id == *id)?.list;
            let had = before.map_or_else(Vec::new, |before| before.texts(field));
            after
                .texts(field)
                .into_iter()
                .find(|text| !list.has(text) && !had.contains(text))
                .map(|text| Strayed::NotListed(text.to_owned()))
        }
        Some(ValueSource::Official) => {
            let had = before.map_or_else(Vec::new, |before| before.unlisted(field));
            after
                .unlisted(field)
                .into_iter()
                .any(|value| !had.contains(&value))
                .then_some(Strayed::NotOfficial)
        }
        Some(ValueSource::Authorities(kinds)) => {
            let had = before.map_or_else(Vec::new, |before| before.headings(field));
            after
                .headings(field)
                .into_iter()
                .filter(|heading| !had.contains(heading))
                .find(|(_, kind, free)| *free || !kinds.contains(kind))
                .map(|(heading, ..)| Strayed::WrongKind(heading.to_owned()))
        }
    };
    let several = || {
        let had = before.map_or(0, |before| before.values(field));
        (kept.single && after.values(field) > had.max(1)).then_some(Strayed::Several)
    };
    outside.or_else(several)
}

impl<'a> Holds<'a> for Left<'a> {
    /// Of a copy the record says nothing, so nothing of it is missing here.
    fn values(self, field: FieldName) -> usize {
        match field.entity() {
            EntityKind::Item => 1,
            _ => values(self, field),
        }
    }

    fn texts(self, field: FieldName) -> Vec<&'a str> {
        texts(self.record, field)
    }

    fn unlisted(self, field: FieldName) -> Vec<&'a Value> {
        unlisted(statements(self.record, field), field)
    }

    fn headings(self, field: FieldName) -> Vec<(&'a str, SubjectKind, bool)> {
        headings(self.record, field)
    }
}

/// The statements of the entity `field` is of.
fn statements(record: &NewRecord, field: FieldName) -> &[Statement] {
    match field.entity() {
        EntityKind::Work => &record.work_description.statements,
        _ => &record.instance.description.statements,
    }
}

/// The texts `record` has in `field`.
fn texts(record: &NewRecord, field: FieldName) -> Vec<&str> {
    let instance = &record.instance;
    let own = match (field.entity(), field.property()) {
        (EntityKind::Work, "intendedAudience") => &record.audience,
        (EntityKind::Instance, "editionStatement") => &instance.edition,
        (EntityKind::Instance, "provisionActivity.place") => &instance.place,
        (EntityKind::Instance, "provisionActivity.agent") => &instance.publisher,
        (EntityKind::Instance, "provisionActivity.date") => &instance.date,
        (EntityKind::Instance, "extent") => &instance.extent,
        (EntityKind::Instance, "seriesStatement") => &instance.series,
        _ => &None,
    };
    let stated = stated_texts(statements(record, field), field);
    let texts = own.as_deref().into_iter().map(str::trim).chain(stated);
    texts.filter(|text| !text.is_empty()).collect()
}

/// The texts that the `statements` of `field` say.
pub(crate) fn stated_texts(
    statements: &[Statement],
    field: FieldName,
) -> impl Iterator<Item = &str> {
    stated(statements, field.property())
        .filter_map(|value| match value {
            Value::Literal { text, .. } => Some(text.as_str()),
            Value::Resource(resource) => resource.label.as_deref(),
            _ => None,
        })
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

/// The values of `field` among `statements` that are of no official list.
pub(crate) fn unlisted(statements: &[Statement], field: FieldName) -> Vec<&Value> {
    stated(statements, field.property())
        .filter(|value| !matches!(value, Value::Concept { .. }))
        .collect()
}

/// The kind of authority a contributor is.
const fn named(agent: AgentKind) -> SubjectKind {
    match agent {
        AgentKind::Person => SubjectKind::Person,
        AgentKind::Organization => SubjectKind::Organization,
        AgentKind::Meeting => SubjectKind::Meeting,
        AgentKind::Family => SubjectKind::Family,
    }
}

/// The headings of `field`, each with its kind and whether it is a term of no list.
fn headings(record: &NewRecord, field: FieldName) -> Vec<(&str, SubjectKind, bool)> {
    match field.property() {
        "contribution" => record
            .contributions
            .iter()
            .map(|one| (one.heading.as_str(), named(one.kind), false))
            .collect(),
        "subject" => record
            .subjects
            .iter()
            .map(|one| (one.heading.as_str(), one.kind, one.uncontrolled))
            .collect(),
        _ => Vec::new(),
    }
}

#[cfg(test)]
#[path = "form_sources_tests.rs"]
mod tests;
