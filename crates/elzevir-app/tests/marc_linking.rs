// SPDX-License-Identifier: GPL-3.0-or-later
//! Linking entries (`760` to `787`) read into relations and written back
//! (docs/specs/catalog/linking-entries.md, items 1 to 10). The records are fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::NewRecord;
use elzevir_app::linking::chain_titles;
use elzevir_app::marc_mapping::{bibframe_to_marc, marc_to_bibframe, source_links};
use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};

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

/// A serial with `fields` after its title, as the store keeps it.
fn record(fields: Vec<Field>) -> Record {
    let mut all = vec![data(*b"245", *b"00", &[(b'a', "Revista do Farol.")])];
    all.extend(fields);
    let record = Record {
        leader: *b"00000nas a2200000 a 4500",
        fields: all,
    };
    Record::from_ref(&RecordRef::parse(&iso(&record), &Limits::default()).unwrap())
}

fn iso(record: &Record) -> Vec<u8> {
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

fn model(record: &Record) -> NewRecord {
    marc_to_bibframe(record, None).unwrap()
}

fn relations(statements: &[Statement]) -> Vec<&Resource> {
    statements
        .iter()
        .filter(|s| s.property == "relation")
        .map(|s| match &s.value {
            Value::Resource(relation) => Some(relation),
            _ => None,
        })
        .map(Option::unwrap)
        .collect()
}

fn relationship(relation: &Resource) -> &str {
    relation
        .statements
        .iter()
        .find_map(|s| match &s.value {
            Value::Concept { code, .. } if s.property == "relationship" => Some(code.as_str()),
            _ => None,
        })
        .unwrap()
}

/// The linking fields of a record, in order.
fn links(record: &Record) -> Vec<Field> {
    record
        .fields
        .iter()
        .filter(|f| f.tag().as_bytes()[0] == b'7')
        .cloned()
        .collect()
}

/// The former title as a real record writes it: ISBD marks, a control subfield, a first
/// indicator that hides the note and a field link.
fn former() -> Field {
    data(
        *b"780",
        *b"10",
        &[
            (b'8', "1\\x"),
            (b'a', "Sociedade do Farol."),
            (b't', "Boletim do Farol"),
            (b'd', "Cidade Exemplo : Farol, 1950-1961."),
            (b'g', "Vol. 1, no. 1 (1950)-v. 12 (1961)"),
            (b'x', "0000-0019"),
            (b'w', "(XX-Ficticia)70001"),
            (b'w', "(OCoLC)616000001"),
            (b'7', "cnas"),
        ],
    )
}

#[test]
fn a_preceding_entry_is_a_relation_of_the_work_described_in_place() {
    let model = model(&record(vec![former()]));
    let found = relations(&model.work_description.statements);
    assert_eq!(found.len(), 1);
    assert!(relations(&model.instance.description.statements).is_empty());
    insta::assert_yaml_snapshot!(found);
}

#[test]
fn the_second_indicator_says_which_relation_it_is() {
    let codes = |tag: [u8; 3]| -> Vec<String> {
        b"012345678 "
            .iter()
            .map(|second| {
                let field = data(tag, [b'0', *second], &[(b't', "Outro título")]);
                let model = model(&record(vec![field]));
                relationship(relations(&model.work_description.statements)[0]).to_owned()
            })
            .collect()
    };
    assert_eq!(
        codes(*b"780"),
        [
            "continuationof",
            "continuedinpart",
            "replacementof",
            "replacementinpartof",
            "mergerof",
            "absorptionof",
            "absorptioninpartof",
            "separatedfrom",
            "precededby",
            "precededby",
        ]
    );
    assert_eq!(
        codes(*b"785"),
        [
            "continuedby",
            "continuedinpartby",
            "replacedby",
            "replacedinpartby",
            "absorbedby",
            "absorbedinpartby",
            "splitinto",
            "mergedtoform",
            "continuedby",
            "succeededby",
        ]
    );
}

/// Every linking tag, the way a cataloger writes a new one.
fn every_link() -> Vec<Field> {
    let mut fields = Vec::new();
    for (tag, second) in [
        (b"760", b' '),
        (b"762", b' '),
        (b"765", b' '),
        (b"767", b' '),
        (b"770", b' '),
        (b"772", b' '),
        (b"776", b'8'),
        (b"777", b' '),
        (b"780", b'0'),
        (b"780", b'6'),
        (b"785", b'5'),
        (b"785", b'7'),
        (b"786", b' '),
        (b"787", b'8'),
    ] {
        let mut subfields = Vec::new();
        if second == b'8' {
            subfields.push((b'i', "Edição em linha"));
        }
        subfields.extend([
            (b'a', "Farol, Sociedade do"),
            (b't', "Outro título"),
            (b's', "Outro título (Cidade Exemplo)"),
            (b'b', "2. ed"),
            (b'd', "Cidade Exemplo, 1962"),
            (b'k', "Cadernos"),
            (b'h', "30 cm"),
            (b'x', "0000-0027"),
            (b'z', "9780000000002"),
            (b'y', "FAROL9"),
            (b'r', "F-12"),
            (b'u', "PB-1"),
            (b'o', "A-7"),
            (b'w', "(XX-Ficticia)70002"),
            (b'n', "Suspensa em 1970"),
            (b'g', "No. 1 (1962)"),
        ]);
        fields.push(data(*tag, [b'0', second], &subfields));
    }
    fields
}

#[test]
fn every_linking_entry_is_written_back_as_it_was_read() {
    let original = record(every_link());
    let from_scratch = bibframe_to_marc(&model(&original), None);
    assert_eq!(links(&from_scratch), links(&original));
    // By generation: what was written says the same again.
    let again = model(&record(links(&from_scratch)));
    assert_eq!(
        again.work_description.statements,
        model(&original).work_description.statements
    );
}

#[test]
fn the_other_form_and_the_issued_with_are_relations_of_the_instance() {
    let model = model(&record(every_link()));
    let codes: Vec<&str> = relations(&model.instance.description.statements)
        .into_iter()
        .map(relationship)
        .collect();
    assert_eq!(codes, ["otherphysicalformat", "issuedwith"]);
    assert_eq!(relations(&model.work_description.statements).len(), 12);
}

#[test]
fn unedited_entries_come_back_byte_for_byte() {
    let original = record(vec![
        former(),
        data(*b"785", *b"18", &[(b't', "Farol (Cidade)"), (b'5', "XX")]),
        data(*b"787", *b"1 ", &[(b't', "Anuário do Farol /")]),
        data(*b"785", *b"07", &[(b'g', "v. 3"), (b'7', "nnas")]),
    ]);
    assert_eq!(
        iso(&bibframe_to_marc(&model(&original), Some(&original))),
        iso(&original)
    );
}

/// An edit of one entry writes only that one again: the others keep their bytes and tags,
/// also the `787` that a new record would say as a `740`.
#[test]
fn an_edited_entry_is_the_only_one_rewritten() {
    let related = data(*b"787", *b"1 ", &[(b't', "Anuário do Farol /")]);
    let next = data(*b"785", *b"10", &[(b't', "Farol :"), (b'7', "cnas")]);
    let original = record(vec![former(), next, related.clone()]);
    let mut edited = model(&original);
    edited.work_description.statements.retain(|s| {
        !matches!(&s.value, Value::Resource(r)
            if s.property == "relation" && relationship(r) == "continuedby")
    });
    let new = model(&record(vec![data(
        *b"785",
        *b"04",
        &[(b't', "Mar e Farol"), (b'x', "0000-0035")],
    )]));
    edited.work_description.statements.extend(
        new.work_description
            .statements
            .into_iter()
            .filter(|s| s.property == "relation"),
    );
    let out = bibframe_to_marc(&edited, Some(&original));
    let written = data(
        *b"785",
        *b"04",
        &[(b't', "Mar e Farol"), (b'x', "0000-0035")],
    );
    assert_eq!(links(&out), [former(), written, related]);
}

#[test]
fn an_entry_that_names_nothing_stays_in_the_original_only() {
    let original = record(vec![data(
        *b"780",
        *b"00",
        &[(b'g', "v. 2"), (b'a', "Farol")],
    )]);
    let read = model(&original);
    assert!(relations(&read.work_description.statements).is_empty());
    assert_eq!(
        iso(&bibframe_to_marc(&read, Some(&original))),
        iso(&original)
    );
}

#[test]
fn only_the_titles_before_and_after_are_of_the_chain() {
    let model = model(&record(vec![
        former(),
        data(*b"785", *b"00", &[(b't', "Mar e Farol")]),
        data(*b"770", *b"0 ", &[(b't', "Suplemento infantil")]),
    ]));
    assert_eq!(
        chain_titles(&model.work_description),
        ["Boletim do Farol", "Mar e Farol"]
    );
}

/// The pass over stored records reads the linking entries and nothing else, so what a
/// cataloger took out of the others does not come back.
#[test]
fn the_pass_reads_only_the_linking_entries() {
    let source = iso(&record(vec![
        data(*b"740", *b"02", &[(b'a', "A Democracia")]),
        former(),
        data(
            *b"776",
            *b"08",
            &[(b't', "Revista do Farol"), (b'x', "0000-0043")],
        ),
        data(*b"830", *b" 0", &[(b'a', "Grandes vultos")]),
    ]));
    let (work, instance) = source_links(&source).unwrap();
    assert_eq!(work.len(), 1);
    assert_eq!(relationship(relations(&work)[0]), "continuationof");
    assert_eq!(relationship(relations(&instance)[0]), "otherphysicalformat");
}
