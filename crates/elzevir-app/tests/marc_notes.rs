// SPDX-License-Identifier: GPL-3.0-or-later
//! The notes, the thesis and the summaries after the first, both ways
//! (docs/specs/catalog/marc21-mapping.md, section 1.3, and docs/specs/catalog/thesis.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::NewRecord;
use elzevir_app::export::{RecordFormat, left_out};
use elzevir_app::marc_mapping::{bibframe_to_marc, left_in_source, marc_to_bibframe};
use elzevir_domain::statement::{Statement, Value};
use elzevir_marc::{Field, Limits, Record, Subfield, Tag};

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

/// A recording with every field of this item, as another library sends it.
fn source() -> Record {
    Record {
        leader: *b"00000njm a2200000 a 4500",
        fields: vec![
            data(*b"245", *b"10", &[(b'a', "Concerto inventado")]),
            data(
                *b"502",
                *b"  ",
                &[
                    (b'b', "Mestrado em Música"),
                    (b'c', "Universidade Fictícia"),
                    (b'd', "2005"),
                ],
            ),
            data(*b"508", *b"  ", &[(b'a', "Gravação, Ana Exemplo.")]),
            data(
                *b"510",
                *b"4 ",
                &[(b'a', "Catálogo Fictício,"), (b'c', "n. 12")],
            ),
            data(
                *b"510",
                *b"1 ",
                &[(b'a', "Índice Fictício"), (b'b', "1980-1990")],
            ),
            data(*b"511", *b"0 ", &[(b'a', "Bruno Exemplo, piano.")]),
            data(*b"520", *b"  ", &[(b'a', "O primeiro resumo.")]),
            data(*b"520", *b"4 ", &[(b'a', "Um aviso.")]),
            data(
                *b"520",
                *b"3 ",
                &[(b'a', "O segundo resumo."), (b'b', "Mais dele.")],
            ),
            data(*b"524", *b"  ", &[(b'a', "Cite como: Concerto.")]),
            data(*b"525", *b"  ", &[(b'a', "Tem um suplemento.")]),
            data(*b"563", *b"  ", &[(b'a', "Capa em couro.")]),
            data(*b"586", *b"8 ", &[(b'a', "Prêmio Fictício, 2006.")]),
            data(*b"587", *b"0 ", &[(b'a', "Catálogo"), (b'b', "a data")]),
        ],
    }
}

fn labels(statements: &[Statement], property: &str) -> Vec<String> {
    statements
        .iter()
        .filter(|statement| statement.property == property)
        .filter_map(|statement| match &statement.value {
            Value::Resource(resource) => resource.label.clone(),
            _ => None,
        })
        .collect()
}

fn model() -> NewRecord {
    marc_to_bibframe(&source(), None).unwrap()
}

/// The fields of `tag`.
fn of(record: &Record, tag: [u8; 3]) -> Vec<Field> {
    (record.fields.iter())
        .filter(|field| *field.tag().as_bytes() == tag)
        .cloned()
        .collect()
}

#[test]
fn everything_comes_in_and_an_unchanged_record_leaves_as_it_came() {
    let model = model();
    assert_eq!(left_in_source(&source()).fields, []);
    assert_eq!(model.summary.as_deref(), Some("O primeiro resumo"));
    let work = &model.work_description.statements;
    assert_eq!(labels(work, "summary"), ["O segundo resumo. Mais dele."]);
    assert_eq!(
        labels(work, "note"),
        [
            "Gravação, Ana Exemplo.",
            "Bruno Exemplo, piano.",
            "Um aviso.",
            "Tem um suplemento.",
            "Prêmio Fictício, 2006.",
            "Catálogo a data",
        ]
    );
    assert_eq!(
        labels(&model.instance.description.statements, "note"),
        [
            "Catálogo Fictício, n. 12",
            "Cite como: Concerto.",
            "Capa em couro.",
        ]
    );
    assert_eq!(bibframe_to_marc(&model, Some(&source())), source());
}

#[test]
fn a_record_written_without_its_source_says_the_same() {
    let model = model();
    let written = bibframe_to_marc(&model, None);
    let mut back = marc_to_bibframe(&written, None).unwrap();
    let sorted = |record: &mut NewRecord| {
        let mut said: Vec<String> = (record.work_description.statements.iter())
            .chain(&record.instance.description.statements)
            .filter(|s| {
                ["note", "summary", "dissertation", "relation"].contains(&s.property.as_str())
            })
            .map(|statement| format!("{statement:?}"))
            .collect();
        said.sort();
        said
    };
    assert_eq!(sorted(&mut back), sorted(&mut model.clone()));
    let left = left_out(&model, RecordFormat::Marc21, &Limits::default()).unwrap();
    assert_eq!(left.work.statements, []);
    assert_eq!(left.instance.statements, []);
}

#[test]
fn editing_one_summary_leaves_the_others_as_they_came() {
    let mut edited = model();
    for statement in &mut edited.work_description.statements {
        if statement.property == "summary"
            && let Value::Resource(summary) = &mut statement.value
        {
            summary.label = Some("Outro segundo resumo.".to_owned());
        }
    }
    let out = bibframe_to_marc(&edited, Some(&source()));
    let kept = of(&source(), *b"520");
    assert_eq!(
        of(&out, *b"520"),
        [
            kept[0].clone(),
            kept[1].clone(),
            data(*b"520", *b"  ", &[(b'a', "Outro segundo resumo.")]),
        ]
    );
    assert_eq!(out.fields.len(), source().fields.len());

    // Without the first, the second takes its place when the file is read again.
    let mut without = model();
    without.summary = None;
    let out = bibframe_to_marc(&without, Some(&source()));
    assert_eq!(of(&out, *b"520"), kept[1..]);
}

#[test]
fn a_thesis_and_its_parts_reach_unimarc_and_come_back() {
    let left = left_out(&model(), RecordFormat::Unimarc, &Limits::default()).unwrap();
    let said = format!("{left:?}");
    for goes in [
        "Universidade Fictícia",
        "Mestrado em Música",
        "Gravação, Ana Exemplo.",
        "Bruno Exemplo, piano.",
    ] {
        assert!(!said.contains(goes), "{goes}: {said}");
    }
    // UNIMARC has no field for an award, and the export says so.
    assert!(said.contains("Prêmio Fictício, 2006."), "{said}");
}

/// The file of `tools/marc-notes-recorder/record.pl`: the record as Elzevir writes it when it
/// has no source. `UPDATE_MARC_NOTES=1` writes it again.
#[test]
fn the_record_that_koha_received_is_the_one_written_today() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/koha-marc-notes.mrc");
    let mut bytes = Vec::new();
    bibframe_to_marc(&model(), None)
        .write_iso2709(&mut bytes)
        .unwrap();
    if std::env::var_os("UPDATE_MARC_NOTES").is_some() {
        std::fs::write(&path, &bytes).unwrap();
    }
    assert!(std::fs::read(&path).unwrap() == bytes, "{}", path.display());
}

/// Koha 26.05.06 keeps every one of these fields as the file brings it, and shows each as a
/// note, in the order of the record (`koha-marc-notes.tsv`).
#[test]
fn koha_received_the_notes_as_they_are_written() {
    const RECORDING: &str = include_str!("data/koha-marc-notes.tsv");
    let recorded = |kind: &str| -> Vec<String> {
        (RECORDING.lines())
            .filter_map(|line| line.strip_prefix(kind)?.strip_prefix('\t'))
            .map(str::to_owned)
            .collect()
    };
    let written = bibframe_to_marc(&model(), None);
    let mut fields = Vec::new();
    let mut notes = Vec::new();
    for field in &written.fields {
        let Field::Data {
            tag,
            indicators,
            subfields,
        } = field
        else {
            continue;
        };
        let tag = std::str::from_utf8(tag.as_bytes()).unwrap();
        let indicators = std::str::from_utf8(indicators).unwrap().replace(' ', "#");
        let texts: Vec<&str> = (subfields.iter())
            .map(|subfield| std::str::from_utf8(&subfield.value).unwrap())
            .collect();
        let parts: Vec<String> = (subfields.iter().zip(&texts))
            .map(|(subfield, text)| format!("${} {text}", char::from(subfield.code)))
            .collect();
        if tag.starts_with('5') {
            notes.push(texts.join(" "));
        }
        if tag.starts_with('5') || tag == "245" {
            fields.push(format!("{tag}\t{indicators}\t{}", parts.join(" ")));
        }
    }
    assert_eq!(recorded("field"), fields);
    assert_eq!(recorded("note"), notes);
}
