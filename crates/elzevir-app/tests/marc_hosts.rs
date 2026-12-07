// SPDX-License-Identifier: GPL-3.0-or-later
//! Host item entries (`773`) read into the Instance and written back
//! (docs/specs/catalog/parts-and-host.md, items 2, 9, 10 and 13 to 16). The records are
//! fictional, shaped like the three records of the oracle copy that have a `773`.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::hosts::{ControlNumber, described_host, host_keys, own_control_number};
use elzevir_app::marc_mapping::{bibframe_to_marc, marc_to_bibframe};
use elzevir_domain::statement::{Statement, Value};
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

fn control(tag: [u8; 3], value: &str) -> Field {
    Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    }
}

/// A record with `fields` after its control number and title.
fn record(fields: Vec<Field>) -> Record {
    let mut all = vec![
        control(*b"001", "70001"),
        control(*b"003", "XX-Ficticia"),
        data(
            *b"245",
            *b"10",
            &[(b'a', "Um capítulo inventado /"), (b'c', "Ana Exemplo.")],
        ),
    ];
    all.extend(fields);
    Record {
        leader: *b"00000naa a2200000 a 4500",
        fields: all,
    }
}

/// Written as ISO 2709 and read back, as the store keeps it.
fn round(record: &Record) -> Record {
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    Record::from_ref(&RecordRef::parse(&bytes, &Limits::default()).unwrap())
}

fn iso(record: &Record) -> Vec<u8> {
    let mut bytes = Vec::new();
    record.write_iso2709(&mut bytes).unwrap();
    bytes
}

fn fields_773(record: &Record) -> Vec<&Field> {
    record
        .fields
        .iter()
        .filter(|f| f.tag().as_bytes() == b"773")
        .collect()
}

fn entries(statements: &[Statement]) -> Vec<&Statement> {
    statements
        .iter()
        .filter(|s| described_host(s).is_some())
        .collect()
}

/// Like the copy's first two records: do not display, two control numbers of another
/// catalog, the place, coded enumeration and the control subfield, no title.
fn hidden_with_numbers() -> Field {
    data(
        *b"773",
        *b"18",
        &[
            (b'w', "(XX-Outro)616000001"),
            (b'w', "(XX-Mais)961600002"),
            (b'g', "A1, Exercícios"),
            (b'q', "A1,Ex.2011"),
            (b'7', "nnam"),
        ],
    )
}

/// Like the copy's third record: a journal named by title, with publication and ISSN.
fn journal() -> Field {
    data(
        *b"773",
        *b"0 ",
        &[
            (b'd', "Cidade Exemplo, XX : Editora Fictícia, 2019."),
            (b't', "Revista Inventada"),
            (b'x', "0000-0019"),
        ],
    )
}

#[test]
fn a_host_item_entry_becomes_a_host_entry_of_the_instance() {
    let model = marc_to_bibframe(&record(vec![hidden_with_numbers(), journal()]), None).unwrap();
    let statements = &model.instance.description.statements;
    let found = entries(statements);
    assert_eq!(found.len(), 2);
    assert_eq!(
        host_keys(statements),
        vec![
            vec![
                ControlNumber::parse("(XX-Outro)616000001").unwrap(),
                ControlNumber::parse("(XX-Mais)961600002").unwrap(),
            ],
            Vec::new(),
        ]
    );
    assert_eq!(
        own_control_number(statements),
        ControlNumber::parse("(XX-Ficticia)70001")
    );
    let journal = described_host(found[1]).unwrap();
    let labels: Vec<String> = journal
        .statements
        .iter()
        .map(|s| match &s.value {
            Value::Literal { text, .. } => format!("{} {text}", s.property),
            Value::Resource(r) => format!(
                "{} {}",
                s.property,
                r.label
                    .clone()
                    .unwrap_or_else(|| format!("{:?}", r.statements))
            ),
            other => format!("{} {other:?}", s.property),
        })
        .collect();
    assert_eq!(
        labels,
        [
            r#"title [Statement { property: "mainTitle", value: Literal { text: "Revista Inventada", language: None } }]"#,
            "provisionActivityStatement Cidade Exemplo, XX : Editora Fictícia, 2019",
            "identifiedBy 0000-0019",
        ]
    );
    // The place is `$g`, not the coded `$q`, and the work stays without relations.
    let Value::Resource(relation) = &found[0].value else {
        panic!("a host entry is a relation");
    };
    let places: Vec<&Statement> = relation
        .statements
        .iter()
        .filter(|s| s.property == "part")
        .collect();
    assert_eq!(places.len(), 1);
    assert!(matches!(&places[0].value, Value::Literal { text, .. } if text == "A1, Exercícios"));
}

#[test]
fn a_773_that_names_nothing_is_left_in_the_original() {
    let only_place = data(*b"773", *b"0 ", &[(b'g', "v. 2"), (b'7', "nnas")]);
    let original = round(&record(vec![only_place]));
    let model = marc_to_bibframe(&original, None).unwrap();
    assert!(entries(&model.instance.description.statements).is_empty());
    assert_eq!(
        iso(&bibframe_to_marc(&model, Some(&original))),
        iso(&original)
    );
}

#[test]
fn unedited_host_entries_come_back_byte_for_byte() {
    let original = round(&record(vec![hidden_with_numbers(), journal()]));
    let model = marc_to_bibframe(&original, None).unwrap();
    assert_eq!(
        iso(&bibframe_to_marc(&model, Some(&original))),
        iso(&original)
    );
}

fn set_place(model: &mut elzevir_app::catalog::NewRecord, entry: usize, place: &str) {
    let mut seen = 0;
    for statement in &mut model.instance.description.statements {
        if described_host(statement).is_none() {
            continue;
        }
        if seen == entry
            && let Value::Resource(relation) = &mut statement.value
        {
            relation.statements.retain(|s| s.property != "part");
            relation.statements.push(Statement {
                property: "part".to_owned(),
                value: Value::Literal {
                    text: place.to_owned(),
                    language: None,
                },
            });
        }
        seen += 1;
    }
}

#[test]
fn a_new_place_changes_only_dollar_g() {
    let original = round(&record(vec![hidden_with_numbers(), journal()]));
    let mut model = marc_to_bibframe(&original, None).unwrap();
    set_place(&mut model, 0, "A2, Exercícios");
    set_place(&mut model, 1, "v. 3, n. 1, p. 5-9");
    let exported = bibframe_to_marc(&model, Some(&original));
    let written = fields_773(&exported);
    assert_eq!(
        written[0],
        &data(
            *b"773",
            *b"18",
            &[
                (b'w', "(XX-Outro)616000001"),
                (b'w', "(XX-Mais)961600002"),
                (b'g', "A2, Exercícios"),
                (b'q', "A1,Ex.2011"),
                (b'7', "nnam"),
            ],
        )
    );
    assert_eq!(
        written[1],
        &data(
            *b"773",
            *b"0 ",
            &[
                (b'd', "Cidade Exemplo, XX : Editora Fictícia, 2019."),
                (b't', "Revista Inventada"),
                (b'x', "0000-0019"),
                (b'g', "v. 3, n. 1, p. 5-9"),
            ],
        )
    );
    // Everything else is untouched, and the record reads back with the new places.
    let others = |r: &Record| -> Vec<Field> {
        r.fields
            .iter()
            .filter(|f| f.tag().as_bytes() != b"773")
            .cloned()
            .collect()
    };
    assert_eq!(others(&exported), others(&original));
    let again = marc_to_bibframe(&round(&exported), None).unwrap();
    assert_eq!(
        entries(&again.instance.description.statements),
        entries(&model.instance.description.statements)
    );
}

#[test]
fn a_new_host_entry_is_written_in_koha_order_and_reads_back() {
    let full = data(
        *b"773",
        *b"08",
        &[
            (b'i', "Separata de:"),
            (b'a', "Exemplo, Ana"),
            (b't', "Livro inventado"),
            (b'b', "2. ed."),
            (b's', "Obra inventada"),
            (b'd', "Cidade : Editora, 2020"),
            (b'k', "Coleção fictícia ; 4"),
            (b'h', "300 p."),
            (b'x', "0000-0027"),
            (b'z', "9780000000002"),
            (b'o', "ABC-1"),
            (b'w', "(XX-Ficticia)70000"),
            (b'n', "Nota inventada"),
            (b'g', "p. 10-20"),
        ],
    );
    let source = record(vec![full]);
    let model = marc_to_bibframe(&source, None).unwrap();
    // From scratch: no original record to reuse.
    let written = bibframe_to_marc(&model, None);
    let field = fields_773(&written)[0].clone();
    assert_eq!(
        field,
        data(
            *b"773",
            *b"08",
            &[
                (b'i', "Separata de"),
                (b'a', "Exemplo, Ana"),
                (b't', "Livro inventado"),
                (b'b', "2. ed"),
                (b's', "Obra inventada"),
                (b'd', "Cidade : Editora, 2020"),
                (b'k', "Coleção fictícia ; 4"),
                (b'h', "300 p."),
                (b'x', "0000-0027"),
                (b'z', "9780000000002"),
                (b'o', "ABC-1"),
                (b'w', "(XX-Ficticia)70000"),
                (b'n', "Nota inventada"),
                (b'g', "p. 10-20"),
            ],
        )
    );
    let again = marc_to_bibframe(&round(&written), None).unwrap();
    assert_eq!(
        entries(&again.instance.description.statements),
        entries(&model.instance.description.statements)
    );
}

#[test]
fn a_removed_host_entry_removes_its_field() {
    let original = round(&record(vec![hidden_with_numbers(), journal()]));
    let mut model = marc_to_bibframe(&original, None).unwrap();
    let mut first = true;
    model.instance.description.statements.retain(|s| {
        if described_host(s).is_some() && first {
            first = false;
            return false;
        }
        true
    });
    let exported = bibframe_to_marc(&model, Some(&original));
    assert_eq!(fields_773(&exported), fields_773(&original)[1..].to_vec());
}

#[test]
fn a_constituent_unit_entry_names_a_part_and_comes_back() {
    use elzevir_app::hosts::{described_part, part_keys};
    let parts = vec![
        data(
            *b"774",
            *b"0 ",
            &[
                (b'a', "Exemplo, Ana"),
                (b't', "Primeiro conto"),
                (b'w', "(XX-Ficticia)70002"),
            ],
        ),
        data(
            *b"774",
            *b"0 ",
            &[(b't', "Segundo conto"), (b'g', "p. 30-41")],
        ),
    ];
    let original = round(&record(parts));
    let model = marc_to_bibframe(&original, None).unwrap();
    let statements = &model.instance.description.statements;
    assert_eq!(
        statements
            .iter()
            .filter(|s| described_part(s).is_some())
            .count(),
        2
    );
    assert!(entries(statements).is_empty(), "a 774 names no host");
    assert_eq!(
        part_keys(statements),
        vec![
            vec![ControlNumber::parse("(XX-Ficticia)70002").unwrap()],
            Vec::new()
        ]
    );
    assert_eq!(
        iso(&bibframe_to_marc(&model, Some(&original))),
        iso(&original)
    );
    // Written from scratch, each part goes back to a 774 that reads the same.
    let written = bibframe_to_marc(&model, None);
    let again = marc_to_bibframe(&round(&written), None).unwrap();
    let parts_of = |statements: &[Statement]| -> Vec<Statement> {
        statements
            .iter()
            .filter(|s| described_part(s).is_some())
            .cloned()
            .collect()
    };
    assert_eq!(
        parts_of(&again.instance.description.statements),
        parts_of(statements)
    );
    assert_eq!(
        written
            .fields
            .iter()
            .filter(|f| f.tag().as_bytes() == b"774")
            .count(),
        2
    );
}
