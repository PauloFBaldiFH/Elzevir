// SPDX-License-Identifier: GPL-3.0-or-later
//! The words of a batch of records: what it changes, the values and why a record is left
//! (docs/specs/catalog/record-batches.md, items 29 and 31).

use elzevir_app::record_batches::{Action, Obstacle, PropertyValue, RecordChange};
use elzevir_web_templates::I18n;

use crate::card_summary::value_text;

/// The message that counts the records left for `obstacle`.
pub(crate) const fn obstacle_key(obstacle: Obstacle) -> &'static str {
    match obstacle {
        Obstacle::ChangedMeanwhile => "record-batch-left-changed-meanwhile",
        Obstacle::Gone => "record-batch-left-gone",
        Obstacle::HasAnother => "record-batch-left-has-another",
        Obstacle::NoTitle => "record-batch-left-no-title",
        // Only an undoing leaves a record partly, and it has no preview by count.
        Obstacle::DoesNotFit | Obstacle::Partly => "record-batch-left-does-not-fit",
        Obstacle::Itself => "record-batch-left-itself",
        Obstacle::HeadingNotInCatalog => "record-batch-left-heading-not-in-catalog",
    }
}

/// One value as a person reads it.
fn value_words(t: &I18n, value: &PropertyValue) -> String {
    match value {
        PropertyValue::Text(text) => text.clone(),
        PropertyValue::Class(class) => elzevir_data::bibframe::class(class)
            .map_or_else(|| class.clone(), |known| t.ontology(class, known.label)),
        PropertyValue::Language(code) => crate::concepts::language(t, code),
        PropertyValue::Classification { number, scheme } => match scheme {
            Some(scheme) => format!("{number} ({scheme})"),
            None => number.clone(),
        },
        PropertyValue::Contribution(contribution) => {
            let role = contribution
                .role_term
                .as_ref()
                .or(contribution.role.as_ref());
            match role {
                Some(role) => format!("{} ({role})", contribution.heading),
                None => contribution.heading.clone(),
            }
        }
        PropertyValue::Subject(subject) => subject.heading.clone(),
        PropertyValue::Note(note) => note.text.clone(),
        PropertyValue::Work(work) => {
            t.get_with("record-batch-number", "number", &work.0.to_string())
        }
        PropertyValue::Statement(value) => {
            value_text(t, value).unwrap_or_else(|| t.get("record-batch-linked"))
        }
    }
}

fn all(t: &I18n, values: &[PropertyValue]) -> String {
    if values.is_empty() {
        return t.get("record-batch-nothing");
    }
    let words: Vec<_> = values.iter().map(|value| value_words(t, value)).collect();
    words.join("; ")
}

/// What a record says before or `after` the change.
pub(crate) fn values_text(
    t: &I18n,
    change: &RecordChange,
    values: &[PropertyValue],
    after: bool,
) -> String {
    match change {
        RecordChange::Property { .. } => all(t, values),
        RecordChange::ShownToPublic(shown) => t.get(if *shown == after {
            "record-batch-public"
        } else {
            "record-batch-hidden"
        }),
    }
}

/// What a batch changes, in one sentence.
pub(crate) fn said(t: &I18n, change: &RecordChange) -> String {
    let (property, action) = match change {
        RecordChange::ShownToPublic(shown) => {
            return t.get(if *shown {
                "record-batch-how-show"
            } else {
                "record-batch-how-hide"
            });
        }
        RecordChange::Property { property, action } => (*property, action),
    };
    let name = crate::record_batches::property_name(t, property);
    match &**action {
        Action::Add(value) => t.get_texts(
            "record-batch-said-add",
            &[("property", &name), ("value", &value_words(t, value))],
        ),
        Action::Remove(value) => t.get_texts(
            "record-batch-said-remove",
            &[("property", &name), ("value", &value_words(t, value))],
        ),
        Action::Swap { from, to } => t.get_texts(
            "record-batch-said-swap",
            &[
                ("property", &name),
                ("from", &value_words(t, from)),
                ("to", &value_words(t, to)),
            ],
        ),
        Action::Set(values) if values.is_empty() => {
            t.get_with("record-batch-said-clear", "property", &name)
        }
        Action::Set(values) => t.get_texts(
            "record-batch-said-set",
            &[("property", &name), ("value", &all(t, values))],
        ),
        Action::ReplaceText { find, with, whole } => t.get_texts(
            if *whole {
                "record-batch-said-replace-whole"
            } else {
                "record-batch-said-replace"
            },
            &[("property", &name), ("from", find), ("to", with)],
        ),
    }
}
