// SPDX-License-Identifier: GPL-3.0-or-later
//! The value of a batch as the cataloger types it, in the field the record form has for the
//! property (docs/specs/catalog/record-batches.md, item 28).

use elzevir_domain::statement::Statement;

use super::property::{BatchProperty, PropertyValue};
use crate::catalog::{ClassChoice, InstanceChange, WorkChange};

/// The name of the change that writes the field of `property` in the record form; `None` for
/// a property the form has only as statements.
#[must_use]
pub fn form_change(property: BatchProperty) -> Option<&'static str> {
    use super::ValueKind::{
        Class, Classification, Contribution, Language, Note, Subject, Text, Work,
    };
    Some(match property.field()? {
        Class => "Classes",
        Language => "Languages",
        Classification => "Classifications",
        Contribution => "Contributions",
        Subject => "Subjects",
        Note => "Notes",
        Work => "Relations",
        Text => match property.name() {
            "title" => "Title",
            "summary" => "Summary",
            "intendedAudience" => "Audience",
            "editionStatement" => "Edition",
            "extent" => "Extent",
            "seriesStatement" => "Series",
            "provisionActivity.place" => "Place",
            "provisionActivity.agent" => "Publisher",
            "provisionActivity.date" => "Date",
            _ => return None,
        },
    })
}

fn texts(text: Option<String>) -> Vec<PropertyValue> {
    text.map(PropertyValue::Text).into_iter().collect()
}

fn each<T>(values: Vec<T>, value: fn(T) -> PropertyValue) -> Vec<PropertyValue> {
    values.into_iter().map(value).collect()
}

fn class(choice: ClassChoice) -> PropertyValue {
    PropertyValue::Class(choice.class)
}

fn described(statements: Vec<Statement>) -> Vec<PropertyValue> {
    statements
        .into_iter()
        .map(|statement| PropertyValue::Statement(statement.value))
        .collect()
}

/// The values of `property` among `changes`, the ones the form of a Work sends. A change of
/// another property counts for nothing.
#[must_use]
pub fn of_work(property: BatchProperty, changes: Vec<WorkChange>) -> Vec<PropertyValue> {
    changes
        .into_iter()
        .flat_map(|change| match (property.name(), change) {
            ("type", WorkChange::Classes(classes)) => each(classes, class),
            ("title", WorkChange::Title(title)) => texts(Some(title)),
            ("summary", WorkChange::Summary(text))
            | ("intendedAudience", WorkChange::Audience(text)) => texts(text),
            ("language", WorkChange::Languages(codes)) => each(codes, PropertyValue::Language),
            ("classification", WorkChange::Classification { number, scheme }) => number
                .map(|number| PropertyValue::Classification { number, scheme })
                .into_iter()
                .collect(),
            ("contribution", WorkChange::Contributions(all)) => {
                each(all, PropertyValue::Contribution)
            }
            ("subject", WorkChange::Subjects(all)) => each(all, PropertyValue::Subject),
            (name, WorkChange::Relations(relations)) => relations
                .into_iter()
                .filter(|relation| relation.kind.bibframe_property() == name)
                .map(|relation| PropertyValue::Work(relation.work))
                .collect(),
            (
                name,
                WorkChange::Statements {
                    property,
                    statements,
                },
            ) if name == property => described(statements),
            _ => Vec::new(),
        })
        .collect()
}

/// The values of `property` among `changes`, the ones the form of an Instance sends.
#[must_use]
pub fn of_instance(property: BatchProperty, changes: Vec<InstanceChange>) -> Vec<PropertyValue> {
    changes
        .into_iter()
        .flat_map(|change| match (property.name(), change) {
            ("type", InstanceChange::Classes(classes)) => each(classes, class),
            ("title", InstanceChange::Title(title)) => texts(Some(title)),
            ("editionStatement", InstanceChange::Edition(text))
            | ("extent", InstanceChange::Extent(text))
            | ("seriesStatement", InstanceChange::Series(text))
            | ("provisionActivity.place", InstanceChange::Place(text))
            | ("provisionActivity.agent", InstanceChange::Publisher(text))
            | ("provisionActivity.date", InstanceChange::Date(text)) => texts(text),
            ("note", InstanceChange::Notes(notes)) => each(notes, PropertyValue::Note),
            (
                name,
                InstanceChange::Statements {
                    property,
                    statements,
                },
            ) if name == property => described(statements),
            _ => Vec::new(),
        })
        .collect()
}
