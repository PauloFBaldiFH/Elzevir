// SPDX-License-Identifier: GPL-3.0-or-later
//! Making an authority, and what the library writes of it: variant forms, notes and facts
//! (docs/specs/catalog/authorities.md, items 105 to 117).

use elzevir_domain::authority_note::AuthorityNoteKind;
use elzevir_domain::catalog::SubjectKind;
use serde::{Deserialize, Serialize};

use crate::author_facts::MAX_FACT_CHARS;
use crate::authorities::MAX_HEADING;
use crate::authority_duplicates::folded;
use crate::authority_unlink::LinkedAuthority;
use crate::editing::FieldError;

/// Most variant forms the library writes of one authority (item 107).
pub const MAX_VARIANTS: usize = 100;
/// Most notes, and most facts, it writes of one (items 108 and 109).
pub const MAX_NOTES: usize = 100;
/// Most characters of a note.
pub const MAX_NOTE_CHARS: usize = 2_000;

/// One note or fact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityNote {
    /// What it is about.
    pub kind: AuthorityNoteKind,
    /// In words.
    pub text: String,
}

/// What the library writes of an authority, beside what its record says.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityText {
    /// Its variant forms, in order.
    pub variants: Vec<String>,
    /// Its notes and facts, by kind and in order.
    pub notes: Vec<AuthorityNote>,
}

/// `catalog.make_authority`: an authority no Work names yet (item 105).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewAuthority {
    /// Its class. One of an agent makes an agent, and any other a subject.
    pub kind: SubjectKind,
    /// Its name.
    pub heading: String,
    /// The thesaurus of a subject, by its code.
    pub thesaurus: Option<String>,
    /// What the library writes of it.
    pub text: AuthorityText,
}

/// `catalog.describe_authority`: what the library writes of an authority, replaced whole
/// (items 106 to 111).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityDescription {
    /// The authority.
    pub authority: LinkedAuthority,
    /// The `row_version` the page read.
    pub version: i64,
    /// Its name corrected, which the page offers only while no Work names it.
    pub heading: Option<String>,
    /// What the library writes of it.
    pub text: AuthorityText,
}

/// An authority as its page shows it (item 106).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthorityPage {
    /// The authority.
    pub authority: LinkedAuthority,
    /// Its class.
    pub kind: SubjectKind,
    /// Its name.
    pub heading: String,
    /// The thesaurus of a subject.
    pub thesaurus: Option<String>,
    /// Its version, which saving names.
    pub version: i64,
    /// How many Works use it, by themselves or in one of their editions.
    pub works: usize,
    /// What the library wrote.
    pub text: AuthorityText,
    /// What its imported record says, when it has one (item 111).
    pub record: Option<AuthorityText>,
}

/// The variant forms and the notes as they are kept: each on one line, none empty, none
/// twice, none equal to `heading`.
///
/// # Errors
///
/// The fields with too many lines, or with one too long (item 110).
pub fn checked(
    kind: SubjectKind,
    heading: &str,
    text: &AuthorityText,
) -> Result<AuthorityText, Vec<FieldError>> {
    let mut errors = Vec::new();
    let mut seen = vec![folded(heading)];
    let variants: Vec<String> = text
        .variants
        .iter()
        .map(|variant| one_line(variant))
        .filter(|variant| {
            let key = folded(variant);
            let new = !key.is_empty() && !seen.contains(&key);
            seen.push(key);
            new
        })
        .collect();
    if variants.len() > MAX_VARIANTS || variants.iter().any(|v| v.chars().count() > MAX_HEADING) {
        errors.push(FieldError {
            field: "variants",
            message_key: "authority-page-error-variants",
        });
    }
    let mut notes: Vec<AuthorityNote> = Vec::new();
    for kind in AuthorityNoteKind::ALL
        .into_iter()
        .filter(|note| !note.of_agents() || kind.agent().is_some())
    {
        for note in text.notes.iter().filter(|note| note.kind == kind) {
            let note = AuthorityNote {
                kind,
                text: one_line(&note.text),
            };
            if !note.text.is_empty() && !notes.contains(&note) {
                notes.push(note);
            }
        }
    }
    errors.extend(AuthorityNoteKind::ALL.into_iter().filter_map(|kind| {
        let (most, message_key) = if kind.of_agents() {
            (MAX_FACT_CHARS, "authority-page-error-fact")
        } else {
            (MAX_NOTE_CHARS, "authority-page-error-note")
        };
        notes
            .iter()
            .any(|note| note.kind == kind && note.text.chars().count() > most)
            .then_some(FieldError {
                field: kind.name(),
                message_key,
            })
    }));
    for (facts, field) in [(false, "source"), (true, "activity")] {
        let count = notes
            .iter()
            .filter(|note| note.kind.of_agents() == facts)
            .count();
        if count > MAX_NOTES {
            errors.push(FieldError {
                field,
                message_key: "authority-page-error-many",
            });
        }
    }
    if errors.is_empty() {
        Ok(AuthorityText { variants, notes })
    } else {
        Err(errors)
    }
}

/// The name of an authority as it is kept.
///
/// # Errors
///
/// When it is empty or too long.
pub fn checked_heading(heading: &str) -> Result<String, FieldError> {
    let heading = one_line(heading);
    if heading.is_empty() || heading.chars().count() > MAX_HEADING {
        return Err(FieldError {
            field: "heading",
            message_key: "edit-error-heading-empty",
        });
    }
    Ok(heading)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use elzevir_domain::author_facts::FactKind;

    use super::*;

    fn note(kind: AuthorityNoteKind, text: &str) -> AuthorityNote {
        AuthorityNote {
            kind,
            text: text.to_owned(),
        }
    }

    #[test]
    fn a_line_equal_to_another_or_to_the_name_is_dropped() {
        let text = AuthorityText {
            variants: ["Clemens,  Samuel", "", "CLEMENS, SAMUEL", "twain, mark"]
                .map(str::to_owned)
                .to_vec(),
            notes: vec![
                note(AuthorityNoteKind::Staff, "Conferido"),
                note(AuthorityNoteKind::Source, " Uma  fonte "),
                note(AuthorityNoteKind::Source, "Uma fonte"),
            ],
        };
        let kept = checked(SubjectKind::Person, "Twain, Mark", &text).unwrap();
        assert_eq!(kept.variants, ["Clemens, Samuel"]);
        assert_eq!(
            kept.notes,
            [
                note(AuthorityNoteKind::Source, "Uma fonte"),
                note(AuthorityNoteKind::Staff, "Conferido")
            ]
        );
    }

    #[test]
    fn a_topic_has_no_facts_of_a_person() {
        let text = AuthorityText {
            variants: Vec::new(),
            notes: vec![note(
                AuthorityNoteKind::Fact(FactKind::BirthPlace),
                "Cidade Fictícia",
            )],
        };
        let kept = checked(SubjectKind::Topic, "Pontes", &text).unwrap();
        assert!(kept.notes.is_empty());
    }

    #[test]
    fn a_long_line_is_refused_beside_its_field_and_never_cut() {
        let text = AuthorityText {
            variants: vec!["a".repeat(MAX_HEADING + 1)],
            notes: vec![note(
                AuthorityNoteKind::Biography,
                &"a".repeat(MAX_NOTE_CHARS + 1),
            )],
        };
        let refused = checked(SubjectKind::Person, "Twain, Mark", &text).unwrap_err();
        let fields: Vec<&str> = refused.iter().map(|error| error.field).collect();
        assert_eq!(fields, ["variants", "biography"]);
    }
}
