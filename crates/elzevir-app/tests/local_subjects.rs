// SPDX-License-Identifier: GPL-3.0-or-later
//! Local subjects (`690`) and uncontrolled index terms (`653`) as subjects of the Work, and
//! back to their fields (docs/specs/catalog/local-subjects.md, items 1 to 12).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{NewRecord, NewSubject, WorkChange};
use elzevir_app::editing::validate_work_changes;
use elzevir_app::export::StoredRecord;
use elzevir_app::marc_mapping::{bibframe_to_marc, marc_to_bibframe};
use elzevir_app::rdf::{IriBase, read_turtle, record_graph, records_from, write_turtle};
use elzevir_domain::catalog::{InstanceId, SubjectKind, WorkId};
use elzevir_marc::{Field, Record, Subfield, Tag};

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// A fictional record with a thesaurus heading, uncontrolled terms and local subjects.
fn record() -> Record {
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            data(*b"245", *b"10", &[(b'a', "Contos da vila de exemplo")]),
            data(*b"650", *b" 4", &[(b'a', "Contos.")]),
            data(
                *b"653",
                *b"0 ",
                &[(b'a', "Vila Exemplo"), (b'a', "Rio Fictício")],
            ),
            data(*b"653", *b" 1", &[(b'a', "Souza, Ana")]),
            data(*b"655", *b" 4", &[(b'a', "Ficção.")]),
            data(*b"690", *b"  ", &[(b'a', "Coleção da casa.")]),
            data(
                *b"690",
                *b"  ",
                &[(b'a', "Memória"), (b'x', "Escolas"), (b'2', "larpcal")],
            ),
        ],
    }
}

fn model(record: &Record) -> NewRecord {
    marc_to_bibframe(record, None).unwrap()
}

fn subjects_of(record: &Record) -> Vec<&Field> {
    record
        .fields
        .iter()
        .filter(|field| field.tag().as_bytes()[0] == b'6')
        .collect()
}

fn summary(subject: &NewSubject) -> (SubjectKind, &str, Option<&str>, bool) {
    (
        subject.kind,
        subject.heading.as_str(),
        subject.thesaurus.as_deref(),
        subject.uncontrolled,
    )
}

#[test]
fn local_and_uncontrolled_fields_are_subjects_of_the_work_in_field_order() {
    let model = model(&record());
    let subjects: Vec<_> = model.subjects.iter().map(summary).collect();
    assert_eq!(
        subjects,
        [
            (SubjectKind::Topic, "Contos", None, false),
            (SubjectKind::Topic, "Vila Exemplo", None, true),
            (SubjectKind::Topic, "Rio Fictício", None, true),
            (SubjectKind::Person, "Souza, Ana", None, true),
            (SubjectKind::GenreForm, "Ficção", None, false),
            (SubjectKind::Topic, "Coleção da casa", Some("local"), false),
            (
                SubjectKind::Topic,
                "Memória -- Escolas",
                Some("larpcal"),
                false
            ),
        ]
    );
    // An uncontrolled person has no name parts; no uncontrolled term has subdivisions.
    assert!(model.subjects[3].name_parts.is_empty());
}

#[test]
fn an_unedited_record_exports_its_653_and_690_byte_for_byte() {
    let original = record();
    let exported = bibframe_to_marc(&model(&original), Some(&original));
    assert_eq!(subjects_of(&exported), subjects_of(&original));
}

#[test]
fn a_changed_list_writes_one_653_per_term_and_keeps_untouched_fields() {
    let original = record();
    let mut edited = model(&original);
    // Drop "Rio Fictício", the second term of the first 653.
    edited.subjects.remove(2);
    let exported = bibframe_to_marc(&edited, Some(&original));
    let written = subjects_of(&exported);
    assert_eq!(written[0], subjects_of(&original)[0]);
    assert_eq!(
        written[1],
        &data(*b"653", *b"  ", &[(b'a', "Vila Exemplo")])
    );
    // The other fields come back as they were, the final period of the 690 too.
    assert_eq!(written[2..], subjects_of(&original)[2..]);
    assert_eq!(model(&exported).subjects, edited.subjects);
}

#[test]
fn a_record_written_from_the_model_alone_has_690_and_653() {
    let written = bibframe_to_marc(&model(&record()), None);
    let fields = subjects_of(&written);
    assert!(fields.contains(&&data(*b"690", *b"  ", &[(b'a', "Coleção da casa")])));
    assert!(fields.contains(&&data(*b"653", *b"  ", &[(b'a', "Vila Exemplo")])));
    assert!(fields.contains(&&data(*b"653", *b" 1", &[(b'a', "Souza, Ana")])));
    // A local list other than `local` keeps its code in a 650.
    assert!(fields.contains(&&data(
        *b"650",
        *b" 7",
        &[(b'a', "Memória"), (b'x', "Escolas"), (b'2', "larpcal")]
    )));
    // Written in tag order, they read back as the same subjects.
    let mut again = model(&written).subjects;
    let mut wanted = model(&record()).subjects;
    again.sort_by(|a, b| a.heading.cmp(&b.heading));
    wanted.sort_by(|a, b| a.heading.cmp(&b.heading));
    assert_eq!(again, wanted);
}

#[test]
fn rdf_marks_an_uncontrolled_term_and_names_the_local_source() {
    let base = IriBase::new("https://biblioteca.example/bf/");
    let stored = StoredRecord {
        instance: InstanceId(1),
        work: WorkId(1),
        record: model(&record()),
        edition_contributions: Vec::new(),
        edition_places: Vec::new(),
    };
    let turtle = write_turtle(&record_graph(
        &stored,
        &[],
        &[],
        None,
        &elzevir_app::export::InstanceLinks::default(),
        &base,
    ));
    assert!(
        turtle.contains("<http://id.loc.gov/ontologies/bflc/Uncontrolled>"),
        "{turtle}"
    );
    assert!(turtle.contains("bf:code \"local\""), "{turtle}");
    let read = records_from(&read_turtle(&turtle).unwrap(), &base);
    assert_eq!(read[0].record.subjects, stored.record.subjects);
}

#[test]
fn an_uncontrolled_term_with_a_source_or_subdivisions_is_refused() {
    for (thesaurus, heading) in [(Some("lcsh"), "Vila Exemplo"), (None, "Vila -- Ruas")] {
        let mut subject = model(&record()).subjects[1].clone();
        subject.thesaurus = thesaurus.map(str::to_owned);
        subject.heading = heading.to_owned();
        let mut changes = [WorkChange::Subjects(vec![subject])];
        let errors = validate_work_changes(&mut changes).unwrap_err();
        assert_eq!(errors[0].message_key, "edit-error-uncontrolled");
    }
}
