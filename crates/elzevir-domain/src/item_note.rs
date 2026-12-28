// SPDX-License-Identifier: GPL-3.0-or-later
//! The public and the staff note of an Item, and its parts (docs/specs/catalog/item-batches.md, item 19).
//!
//! Both are `bf:note` statements of the Item: a `bf:Note` whose label is the text. The
//! staff note has the `bf:noteType` "internal" (`mnotetype/internal`), so the public
//! outputs leave it out; the public note has no note type. The parts the Item comes with
//! are a third note, of the type "accompanying material" (`mnotetype/accmat`), which the desk
//! reads (docs/specs/circulation/check-in.md, item 34). A note of any other type is none of
//! them, and stays as the Item form wrote it.

use serde::{Deserialize, Serialize};

use crate::statement::{MAX_LITERAL, Resource, Statement, Value};

/// The `bf:noteType` of a staff note: the label of `mnotetype/internal`.
pub const STAFF_NOTE_TYPE: &str = "internal";

/// The `bf:noteType` of the parts an Item comes with: the label of `mnotetype/accmat`.
pub const PARTS_NOTE_TYPE: &str = "accompanying material";

/// The notes Koha keeps on an Item: `itemnotes` (`952$z`), `itemnotes_nonpublic` (`952$x`)
/// and `materials` (`952$3`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemNotes {
    /// The note shown in the OPAC.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub public: Option<String>,
    /// The note shown only to staff.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staff: Option<String>,
    /// The parts it comes with, such as the discs of a book.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parts: Option<String>,
}

/// Which of the notes a statement is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Public,
    Staff,
    Parts,
}

impl ItemNotes {
    /// The notes `statements` hold: the label of the first note of each kind.
    #[must_use]
    pub fn of(statements: &[Statement]) -> Self {
        let first = |wanted| {
            statements
                .iter()
                .filter(|statement| kind(statement) == Some(wanted))
                .find_map(|statement| match &statement.value {
                    Value::Resource(note) => note.label.clone(),
                    _ => None,
                })
        };
        Self {
            public: first(Kind::Public),
            staff: first(Kind::Staff),
            parts: first(Kind::Parts),
        }
    }

    /// Whether the Item has none of them.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.public.is_none() && self.staff.is_none() && self.parts.is_none()
    }

    /// Each kind with its text, in the order they are written.
    const fn kinds(&self) -> [(Kind, &Option<String>); 3] {
        [
            (Kind::Public, &self.public),
            (Kind::Staff, &self.staff),
            (Kind::Parts, &self.parts),
        ]
    }

    /// `statements` with these notes set: each note given replaces the text of the first
    /// note of its kind, or is added after the others; a note not given stays as it was.
    /// A note that is only spaces is not given; one longer than a statement's text may be
    /// is cut there (item 20).
    #[must_use]
    pub fn set_on(&self, statements: &[Statement]) -> Vec<Statement> {
        let mut statements = statements.to_vec();
        for (wanted, text) in self.kinds() {
            let Some(text) = text.as_deref().and_then(fitted) else {
                continue;
            };
            let first = statements
                .iter_mut()
                .find(|statement| kind(statement) == Some(wanted));
            match first.map(|statement| &mut statement.value) {
                Some(Value::Resource(note)) => note.label = Some(text),
                _ => statements.push(note(text, wanted)),
            }
        }
        statements
    }

    /// `statements` with exactly these notes: each note given replaces the text of the
    /// first note of its kind, or is added after the others; a note not given removes
    /// every note of its kind (a batch's "Clear", item 21). Notes of other types stay.
    #[must_use]
    pub fn replace_on(&self, statements: &[Statement]) -> Vec<Statement> {
        let given = Self {
            public: self.public.as_deref().and_then(fitted),
            staff: self.staff.as_deref().and_then(fitted),
            parts: self.parts.as_deref().and_then(fitted),
        };
        let mut kept: Vec<Statement> = statements.to_vec();
        for (wanted, text) in given.kinds() {
            if text.is_none() {
                kept.retain(|statement| kind(statement) != Some(wanted));
            }
        }
        given.set_on(&kept)
    }
}

/// What a batch change does to one note (item 21).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteEdit {
    /// The note becomes this text.
    Set(String),
    /// The note goes.
    Clear,
    /// This text goes at the end of the note, after a space.
    Append(String),
}

impl NoteEdit {
    /// The note after this edit, trimmed and cut to [`MAX_LITERAL`] characters.
    ///
    /// "Add to the end" is the regular expression `s/$/ text/` that libraries use in
    /// Koha's batch change: a note that is empty or "0" is left as it is (`next unless
    /// $old_value`), and the text goes before a final line break, where `$` matches.
    ///
    /// Koha: `Koha::Items::batch_update` with `regex_mod`.
    #[must_use]
    pub fn applied(&self, note: Option<&str>) -> Option<String> {
        match self {
            Self::Set(text) => fitted(text),
            Self::Clear => None,
            Self::Append(text) => match note {
                None => None,
                Some(note) if note.is_empty() || note == "0" => fitted(note),
                Some(note) => {
                    let (head, tail) = note
                        .strip_suffix('\n')
                        .map_or((note, ""), |head| (head, "\n"));
                    fitted(&format!("{head} {}{tail}", text.trim()))
                }
            },
        }
    }
}

/// `text` trimmed and cut to [`MAX_LITERAL`] characters; `None` when nothing is left.
fn fitted(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(MAX_LITERAL).collect())
}

/// The `bf:noteType` with this label.
fn note_type(label: &str) -> Statement {
    Statement {
        property: "noteType".to_owned(),
        value: Value::Literal {
            text: label.to_owned(),
            language: None,
        },
    }
}

/// A new note of `kind` holding `text`.
fn note(text: String, kind: Kind) -> Statement {
    let statements = match kind {
        Kind::Public => Vec::new(),
        Kind::Staff => vec![note_type(STAFF_NOTE_TYPE)],
        Kind::Parts => vec![note_type(PARTS_NOTE_TYPE)],
    };
    Statement {
        property: "note".to_owned(),
        value: Value::Resource(Resource {
            class: "Note".to_owned(),
            label: Some(text),
            statements,
        }),
    }
}

/// Whether `statement`, of an Item, of a Work or of an Instance, is a note only the staff
/// may read, whatever shape it came in: its type in words, or as a term of the list.
#[must_use]
pub fn is_staff_note(statement: &Statement) -> bool {
    let Value::Resource(note) = &statement.value else {
        return false;
    };
    statement.property == "note"
        && note.statements.iter().any(|nested| {
            nested.property == "noteType"
                && match &nested.value {
                    Value::Literal { text, .. } => text == STAFF_NOTE_TYPE,
                    Value::Concept { scheme, code } => {
                        scheme == "mnotetype" && code == STAFF_NOTE_TYPE
                    }
                    _ => false,
                }
        })
}

/// The kind of `statement`: a `bf:Note` with no type is public, one typed "internal" is
/// the staff note, one typed "accompanying material" has the parts, anything else is none.
fn kind(statement: &Statement) -> Option<Kind> {
    let Value::Resource(note) = &statement.value else {
        return None;
    };
    if statement.property != "note" || note.class != "Note" || note.label.is_none() {
        return None;
    }
    let mut types = note
        .statements
        .iter()
        .filter(|nested| nested.property == "noteType");
    match types.next().map(|nested| &nested.value) {
        None => Some(Kind::Public),
        Some(Value::Literal { text, .. }) if text == STAFF_NOTE_TYPE => Some(Kind::Staff),
        Some(Value::Literal { text, .. }) if text == PARTS_NOTE_TYPE => Some(Kind::Parts),
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str, kind: &str) -> Statement {
        Statement {
            property: "note".to_owned(),
            value: Value::Resource(Resource {
                class: "Note".to_owned(),
                label: Some(text.to_owned()),
                statements: vec![Statement {
                    property: "noteType".to_owned(),
                    value: Value::Literal {
                        text: kind.to_owned(),
                        language: None,
                    },
                }],
            }),
        }
    }

    fn public(text: &str) -> Statement {
        note(text.to_owned(), Kind::Public)
    }

    fn both(public: &str, staff: &str) -> ItemNotes {
        ItemNotes {
            public: Some(public.to_owned()),
            staff: Some(staff.to_owned()),
            parts: None,
        }
    }

    #[test]
    fn the_notes_are_written_and_read_back() {
        let notes = both("Autografado", "Doação de 2025");
        let statements = notes.set_on(&[]);
        assert_eq!(
            statements,
            vec![public("Autografado"), typed("Doação de 2025", "internal")]
        );
        assert_eq!(ItemNotes::of(&statements), notes);
    }

    #[test]
    fn a_staff_note_is_known_by_the_words_or_by_the_term_of_its_type() {
        let term = |code: &str| {
            let mut statement = typed("Conferir lombada", "");
            if let Value::Resource(note) = &mut statement.value {
                note.statements[0].value = Value::Concept {
                    scheme: "mnotetype".to_owned(),
                    code: code.to_owned(),
                };
            }
            statement
        };
        assert!(is_staff_note(&typed("Conferir lombada", "internal")));
        assert!(is_staff_note(&term("internal")));
        assert!(!is_staff_note(&term("binding")));
        assert!(!is_staff_note(&public("Autografado")));
    }

    #[test]
    fn the_parts_are_a_note_of_accompanying_material() {
        let notes = ItemNotes {
            parts: Some("2 discos e 1 livreto".to_owned()),
            ..both("Autografado", "Doação de 2025")
        };
        let statements = notes.set_on(&[]);
        assert_eq!(
            statements[2],
            typed("2 discos e 1 livreto", "accompanying material")
        );
        assert_eq!(ItemNotes::of(&statements), notes);
        // The staff's batch change sets the other two and leaves the parts.
        assert_eq!(ItemNotes::default().set_on(&statements), statements);
        assert!(ItemNotes::default().replace_on(&statements).is_empty());
    }

    #[test]
    fn the_first_note_of_each_kind_counts_and_other_types_are_neither() {
        let statements = vec![
            typed("Encadernado em couro", "binding"),
            typed("Conferir lombada", "internal"),
            public("Primeira"),
            public("Segunda"),
            typed("Outra interna", "internal"),
        ];
        assert_eq!(
            ItemNotes::of(&statements),
            both("Primeira", "Conferir lombada")
        );
        assert!(ItemNotes::of(&[]).is_empty());
    }

    #[test]
    fn setting_replaces_the_first_of_its_kind_and_keeps_the_rest() {
        let stored = vec![
            typed("Encadernado em couro", "binding"),
            public("Primeira"),
            public("Segunda"),
        ];
        let only_staff = ItemNotes {
            public: None,
            staff: Some("Conferir".to_owned()),
            ..ItemNotes::default()
        };
        assert_eq!(
            only_staff.set_on(&stored),
            vec![
                typed("Encadernado em couro", "binding"),
                public("Primeira"),
                public("Segunda"),
                typed("Conferir", "internal"),
            ]
        );
        let new_public = ItemNotes {
            public: Some("Nova".to_owned()),
            staff: None,
            ..ItemNotes::default()
        };
        assert_eq!(
            new_public.set_on(&stored),
            vec![
                typed("Encadernado em couro", "binding"),
                public("Nova"),
                public("Segunda"),
            ]
        );
    }

    #[test]
    fn blank_notes_are_left_out_and_long_ones_are_cut() {
        let notes = ItemNotes {
            public: Some("   ".to_owned()),
            staff: Some("é".repeat(MAX_LITERAL + 5)),
            ..ItemNotes::default()
        };
        let statements = notes.set_on(&[]);
        assert_eq!(statements.len(), 1);
        let read = ItemNotes::of(&statements);
        assert_eq!(read.public, None);
        assert_eq!(
            read.staff.map(|text| text.chars().count()),
            Some(MAX_LITERAL)
        );
    }

    #[test]
    fn replacing_removes_the_notes_not_given() {
        let stored = vec![
            typed("Encadernado em couro", "binding"),
            public("Primeira"),
            typed("Conferir", "internal"),
            public("Segunda"),
        ];
        let only_public = ItemNotes {
            public: Some("Nova".to_owned()),
            staff: None,
            ..ItemNotes::default()
        };
        assert_eq!(
            only_public.replace_on(&stored),
            vec![
                typed("Encadernado em couro", "binding"),
                public("Nova"),
                public("Segunda"),
            ]
        );
        let none = ItemNotes {
            public: Some("  ".to_owned()),
            staff: None,
            ..ItemNotes::default()
        };
        assert_eq!(
            none.replace_on(&stored),
            vec![typed("Encadernado em couro", "binding")]
        );
    }

    #[test]
    fn adding_to_the_end_follows_kohas_regular_expression() {
        let append = NoteEdit::Append(" revisado ".to_owned());
        assert_eq!(
            append.applied(Some("Velho")),
            Some("Velho revisado".to_owned())
        );
        assert_eq!(append.applied(None), None);
        assert_eq!(append.applied(Some("")), None);
        assert_eq!(append.applied(Some("0")), Some("0".to_owned()));
        assert_eq!(
            append.applied(Some("linha 1\nlinha 2\n")),
            Some("linha 1\nlinha 2 revisado".to_owned())
        );
        let long = "é".repeat(MAX_LITERAL);
        assert_eq!(
            append.applied(Some(&long)).map(|note| note.chars().count()),
            Some(MAX_LITERAL)
        );
        assert_eq!(
            NoteEdit::Set(" Nova ".to_owned()).applied(Some("Velho")),
            Some("Nova".to_owned())
        );
        assert_eq!(NoteEdit::Set("  ".to_owned()).applied(Some("Velho")), None);
        assert_eq!(NoteEdit::Clear.applied(Some("Velho")), None);
    }
}
