// SPDX-License-Identifier: GPL-3.0-or-later
//! Dates of publication and sequential designation (`362`) of a serial, after the Library
//! of Congress conversion (`marc2bibframe2`, `ConvSpec-3XX.xsl`, and `bibframe2marc`,
//! `06-3XX.xml` and `07-5XX.xml` in reverse): Instance `bf:firstIssue` and `bf:lastIssue`,
//! or a `bf:Note` of type numbering when the text does not split (bibframe-completo.md,
//! item 29, part 10.2a).

use elzevir_domain::statement::{Description, Resource, Statement, Value};

use super::notes::{note, note_code};
use super::{DataField, Marc, text};

/// The field of this module.
pub(super) const TAG: [u8; 3] = *b"362";

/// What one statement of a `362` field says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Numbering {
    /// The first and the last issue, each when known (a `362 0#` that splits).
    Issues {
        /// `bf:firstIssue`.
        first: Option<String>,
        /// `bf:lastIssue`.
        last: Option<String>,
    },
    /// A note of type numbering, the text as written (`362 1#`, or a `0#` that does not
    /// split).
    Note(String),
}

/// The statements of a field, as LC's conversion reads `$a`: a formatted field
/// (first indicator `0`) splits at `)-` or at its only hyphen, and at its only `=` into
/// two parallel statements; anything else is a note.
pub(super) fn of_field(field: DataField<'_>) -> Vec<Numbering> {
    let Some(text) = field.raw(b'a') else {
        return Vec::new();
    };
    if field.indicators[0] != b'0' || text.contains(';') || !text.contains('-') {
        return vec![Numbering::Note(text)];
    }
    let parallel: Vec<&str> = text.split('=').collect();
    match parallel.as_slice() {
        [whole] => vec![split(whole).unwrap_or_else(|| Numbering::Note(text.clone()))],
        [first, second] => [first, second]
            .into_iter()
            .map(|statement| {
                let statement = statement.trim();
                split(statement).unwrap_or_else(|| Numbering::Note(statement.to_owned()))
            })
            .collect(),
        _ => vec![Numbering::Note(text)],
    }
}

/// The first and last issue of `text`, split at `)-` or else at its only hyphen; `None`
/// when it has several hyphens and no `)-`, or gives neither issue.
fn split(text: &str) -> Option<Numbering> {
    let (first, last) = if let Some((before, after)) = text.split_once(")-") {
        (format!("{before})"), after.to_owned())
    } else {
        let (before, after) = text.split_once('-')?;
        if after.contains('-') {
            return None;
        }
        (before.to_owned(), after.to_owned())
    };
    let first = text::clean(first.as_bytes());
    let last = text::clean(last.as_bytes());
    (first.is_some() || last.is_some()).then_some(Numbering::Issues { first, last })
}

/// The statements of every `362` of the record, in field order.
pub(super) fn of_instance(marc: &Marc<'_>) -> Vec<Statement> {
    let numberings: Vec<Numbering> = marc.data(&TAG).flat_map(of_field).collect();
    statements(&numberings)
}

/// The Instance statements of `numberings`.
pub(super) fn statements(numberings: &[Numbering]) -> Vec<Statement> {
    let mut statements = Vec::new();
    for numbering in numberings {
        match numbering {
            Numbering::Issues { first, last } => {
                statements.extend(first.clone().map(|text| literal("firstIssue", text)));
                statements.extend(last.clone().map(|text| literal("lastIssue", text)));
            }
            Numbering::Note(text) => statements.push(note("number", text.clone())),
        }
    }
    statements
}

/// What the Instance's statements say, in their order: each first issue opens a pair that
/// the next last issue closes, as LC's reverse conversion pairs them by position; a last
/// issue with no open pair stands alone.
pub(super) fn of_description(instance: &Description) -> Vec<Numbering> {
    let mut numberings: Vec<Numbering> = Vec::new();
    for statement in &instance.statements {
        match (&*statement.property, &statement.value) {
            ("firstIssue", Value::Literal { text, .. }) => numberings.push(Numbering::Issues {
                first: Some(text.clone()),
                last: None,
            }),
            ("lastIssue", Value::Literal { text, .. }) => {
                if let Some(Numbering::Issues {
                    last: open @ None, ..
                }) = numberings.last_mut()
                {
                    *open = Some(text.clone());
                } else {
                    numberings.push(Numbering::Issues {
                        first: None,
                        last: Some(text.clone()),
                    });
                }
            }
            ("note", Value::Resource(resource)) if is_numbering_note(resource) => {
                numberings.extend(resource.label.clone().map(Numbering::Note));
            }
            _ => {}
        }
    }
    numberings
}

/// Whether a note is of type numbering.
fn is_numbering_note(note: &Resource) -> bool {
    note.statements.iter().any(|statement| {
        statement.property == "noteType"
            && matches!(&statement.value, Value::Literal { text, .. }
                if note_code(text) == Some("number"))
    })
}

fn literal(property: &str, text: String) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text,
            language: None,
        },
    }
}

#[cfg(test)]
#[path = "numbering_tests.rs"]
mod tests;
