// SPDX-License-Identifier: GPL-3.0-or-later
use elzevir_domain::catalog::{ItemId, NamePartKind};
use elzevir_domain::label_design::Part;
use elzevir_domain::statement::{Description, Resource, Statement, Value};

use super::{LabelSource, label_values};
use crate::catalog::NamePart;

fn literal(property: &str, text: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

fn note(kind: &str, text: &str) -> Statement {
    Statement {
        property: "note".to_owned(),
        value: Value::Resource(Resource {
            class: "Note".to_owned(),
            label: Some(text.to_owned()),
            statements: vec![literal("noteType", kind)],
        }),
    }
}

fn empty() -> LabelSource {
    LabelSource {
        item: ItemId(1),
        branch: None,
        call_number: None,
        copy_number: None,
        accession_number: None,
        barcode: None,
        item_type: None,
        location: None,
        collection: None,
        title: String::new(),
        series: None,
        place: None,
        publisher: None,
        date: None,
        extent: None,
        isbn: None,
        issn: None,
        contributor: None,
        subject: None,
        instance: Description::default(),
    }
}

fn source() -> LabelSource {
    LabelSource {
        item: ItemId(7),
        branch: Some("Biblioteca Fictícia".to_owned()),
        call_number: Some("869.3 A848d".to_owned()),
        copy_number: Some("ex.2".to_owned()),
        accession_number: Some("T-0042".to_owned()),
        barcode: Some("FICT-0001".to_owned()),
        item_type: Some("Livro".to_owned()),
        location: Some("Infantil".to_owned()),
        collection: Some("Literatura".to_owned()),
        title: "Dom Casmurro : romance".to_owned(),
        series: Some("Grandes vultos ; 3".to_owned()),
        place: Some("Rio de Janeiro".to_owned()),
        publisher: Some("Garnier".to_owned()),
        date: Some("1899".to_owned()),
        extent: Some("297 p.".to_owned()),
        isbn: Some("9788535910663".to_owned()),
        issn: None,
        contributor: Some((
            "Assis, Machado de, 1839-1908".to_owned(),
            vec![NamePart {
                kind: NamePartKind::Date,
                start: 19,
            }],
        )),
        subject: Some("Ficção brasileira -- Século XIX".to_owned()),
        instance: Description {
            classes: Vec::new(),
            statements: vec![
                note("physical details", "il."),
                literal("dimensions", "21 cm"),
            ],
        },
    }
}

#[test]
fn every_part_reads_its_place_in_the_model() {
    let values = label_values(&source());
    let value = |part: Part| values.value(&part);
    assert_eq!(value(Part::Title).as_deref(), Some("Dom Casmurro"));
    assert_eq!(value(Part::Subtitle).as_deref(), Some("romance"));
    assert_eq!(
        value(Part::MainContributor).as_deref(),
        Some("Assis, Machado de,")
    );
    assert_eq!(value(Part::ContributorDates).as_deref(), Some("1839-1908"));
    assert_eq!(value(Part::SeriesTitle).as_deref(), Some("Grandes vultos"));
    assert_eq!(value(Part::SeriesNumbering).as_deref(), Some("3"));
    assert_eq!(value(Part::OtherPhysicalDetails).as_deref(), Some("il."));
    assert_eq!(value(Part::Dimensions).as_deref(), Some("21 cm"));
    assert_eq!(value(Part::Subject).as_deref(), Some("Ficção brasileira"));
    assert_eq!(value(Part::Branch).as_deref(), Some("Biblioteca Fictícia"));
    assert_eq!(value(Part::CallNumber).as_deref(), Some("869.3 A848d"));
    assert_eq!(value(Part::ItemType).as_deref(), Some("Livro"));
    assert_eq!(value(Part::Location).as_deref(), Some("Infantil"));
    assert_eq!(value(Part::Collection).as_deref(), Some("Literatura"));
    assert_eq!(value(Part::CopyNumber).as_deref(), Some("ex.2"));
    assert_eq!(value(Part::AccessionNumber).as_deref(), Some("T-0042"));
    assert_eq!(value(Part::Barcode).as_deref(), Some("FICT-0001"));
    assert_eq!(value(Part::Isbn).as_deref(), Some("9788535910663"));
    assert_eq!(value(Part::Issn), None);
    assert_eq!(
        (
            value(Part::PlaceOfPublication),
            value(Part::Publisher),
            value(Part::DateOfPublication),
            value(Part::Extent),
        ),
        (
            Some("Rio de Janeiro".to_owned()),
            Some("Garnier".to_owned()),
            Some("1899".to_owned()),
            Some("297 p.".to_owned())
        )
    );
}

#[test]
fn missing_and_blank_values_give_no_part() {
    let bare = LabelSource {
        item: ItemId(1),
        title: "Sem subtítulo".to_owned(),
        series: Some("Série sem número".to_owned()),
        call_number: Some("   ".to_owned()),
        contributor: Some(("Instituto Fictício".to_owned(), Vec::new())),
        ..empty()
    };
    let values = label_values(&bare);
    assert_eq!(values.value(&Part::Title).as_deref(), Some("Sem subtítulo"));
    assert_eq!(values.value(&Part::Subtitle), None);
    assert_eq!(
        values.value(&Part::SeriesTitle).as_deref(),
        Some("Série sem número")
    );
    assert_eq!(values.value(&Part::SeriesNumbering), None);
    assert_eq!(values.value(&Part::CallNumber), None);
    assert_eq!(
        values.value(&Part::MainContributor).as_deref(),
        Some("Instituto Fictício")
    );
    assert_eq!(values.value(&Part::ContributorDates), None);
    assert_eq!(values.value(&Part::Barcode), None);
    // A fixed text is always its own.
    assert_eq!(
        values
            .value(&Part::FixedText("Biblioteca".to_owned()))
            .as_deref(),
        Some("Biblioteca")
    );
}

#[test]
fn dates_end_where_the_next_part_starts() {
    let heading = "Pedro II, Imperador do Brasil, 1825-1891".to_owned();
    let parts = vec![
        NamePart {
            kind: NamePartKind::Numeration,
            start: 6,
        },
        NamePart {
            kind: NamePartKind::TermsOfAddress,
            start: 10,
        },
        NamePart {
            kind: NamePartKind::Date,
            start: 31,
        },
    ];
    let values = label_values(&LabelSource {
        contributor: Some((heading, parts)),
        ..empty()
    });
    assert_eq!(
        values.value(&Part::MainContributor).as_deref(),
        Some("Pedro")
    );
    assert_eq!(
        values.value(&Part::ContributorDates).as_deref(),
        Some("1825-1891")
    );
}
