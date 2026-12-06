// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the `362` mapping, case by case as LC's `ConvSpec-3XX.xsl` reads the field.

use elzevir_marc::{Field, Record, Subfield, Tag};

use super::*;

fn record(fields: &[([u8; 2], &str)]) -> Record {
    Record {
        leader: *b"00000nas a2200000 i 4500",
        fields: fields
            .iter()
            .map(|(indicators, text)| Field::Data {
                tag: Tag::new(TAG),
                indicators: *indicators,
                subfields: vec![Subfield {
                    code: b'a',
                    value: text.as_bytes().to_vec(),
                }],
            })
            .collect(),
    }
}

fn read(indicators: [u8; 2], text: &str) -> Vec<Numbering> {
    let record = record(&[(indicators, text)]);
    Marc(&record).data(&TAG).flat_map(of_field).collect()
}

fn issues(first: Option<&str>, last: Option<&str>) -> Numbering {
    Numbering::Issues {
        first: first.map(str::to_owned),
        last: last.map(str::to_owned),
    }
}

fn note_of(text: &str) -> Numbering {
    Numbering::Note(text.to_owned())
}

#[test]
fn a_formatted_field_splits_into_first_and_last_issue() {
    assert_eq!(
        read(*b"0 ", "Vol. 1, no. 1 (Jan. 1990)-v. 5, no. 4 (Dec. 1994)."),
        [issues(
            Some("Vol. 1, no. 1 (Jan. 1990)"),
            Some("v. 5, no. 4 (Dec. 1994)")
        )]
    );
    assert_eq!(
        read(*b"0 ", "1990-1999"),
        [issues(Some("1990"), Some("1999"))]
    );
    // Still published: no last issue.
    assert_eq!(
        read(*b"0 ", "v. 1, n. 1 (2001)-"),
        [issues(Some("v. 1, n. 1 (2001)"), None)]
    );
    // `)-` splits even with more hyphens after it; what is left is only punctuation.
    assert_eq!(
        read(*b"0 ", "Vol.1,n.1(jan./mar.1997)-    . -"),
        [issues(Some("Vol.1,n.1(jan./mar.1997)"), None)]
    );
}

#[test]
fn a_field_that_does_not_split_is_a_numbering_note() {
    // Unformatted.
    assert_eq!(
        read(*b"1 ", "Began with: Vol. 1 (1970)."),
        [note_of("Began with: Vol. 1 (1970).")]
    );
    // No hyphen, a semicolon, or several hyphens without `)-`.
    for text in ["1970", "No. 1-2 ; no. 3-4", "No. 1-no. 4-"] {
        assert_eq!(read(*b"0 ", text), [note_of(text)], "{text}");
    }
    // Neither side has text.
    assert_eq!(read(*b"0 ", " - "), [note_of("-")]);
}

#[test]
fn parallel_statements_split_each_on_their_own() {
    assert_eq!(
        read(*b"0 ", "v. 1 (1999)- = t. 1 (1999)-"),
        [
            issues(Some("v. 1 (1999)"), None),
            issues(Some("t. 1 (1999)"), None)
        ]
    );
    assert_eq!(
        read(*b"0 ", "1990-1999 = Annual report 1"),
        [
            issues(Some("1990"), Some("1999")),
            note_of("Annual report 1")
        ]
    );
    // More than two statements is a note, as is a field with nothing in `$a`.
    assert_eq!(
        read(*b"0 ", "1-2 = 1-2 = 1-2"),
        [note_of("1-2 = 1-2 = 1-2")]
    );
    assert_eq!(read(*b"0 ", "  "), []);
}

#[test]
fn the_statements_say_again_what_the_field_said() {
    let numberings = vec![
        issues(Some("v. 1 (1999)"), Some("v. 3 (2001)")),
        issues(Some("t. 1 (1999)"), None),
        note_of("Suspended 1990-1992."),
        issues(None, Some("No. 20")),
    ];
    let instance = Description {
        classes: Vec::new(),
        statements: statements(&numberings),
    };
    assert_eq!(instance.statements.len(), 5);
    assert_eq!(of_description(&instance), numberings);
}
