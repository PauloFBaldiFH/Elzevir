// SPDX-License-Identifier: GPL-3.0-or-later
//! What a MARC export leaves out (docs/specs/catalog/marc-left-out.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{NewContribution, NewIdentifier, NewRecord};
use elzevir_app::export::{RecordFormat, left_out};
use elzevir_app::marc_mapping::{bibframe_to_marc, linked_host_entry, marc_to_bibframe};
use elzevir_data::bibframe::{Entity, PropertyKind, properties_of};
use elzevir_domain::catalog::{AgentKind, IdentifierKind};
use elzevir_domain::statement::{Resource, Statement, Value};
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};

const STAFF_EXPORT: &[u8] = include_bytes!("data/koha-staff-bibs-1-200.mrc");

const FORMATS: [RecordFormat; 4] = [
    RecordFormat::Marc21,
    RecordFormat::MarcXml,
    RecordFormat::Unimarc,
    RecordFormat::UnimarcXml,
];

fn text(property: &str, text: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

fn concept(property: &str, scheme: &str, code: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    }
}

/// An ordinary book, as the form of a new record makes it.
fn book() -> NewRecord {
    let mut record = NewRecord {
        work_title: "Livro fictício".to_owned(),
        languages: vec!["por".to_owned()],
        summary: Some("Um resumo inventado.".to_owned()),
        contributions: vec![NewContribution {
            kind: AgentKind::Person,
            heading: "Exemplo, Ana".to_owned(),
            role: Some("aut".to_owned()),
            role_term: None,
            primary: true,
            name_parts: Vec::new(),
            identifiers: Vec::new(),
            authority: None,
        }],
        ..NewRecord::default()
    };
    record.work_description.classes = vec!["Text".to_owned(), "Monograph".to_owned()];
    record.work_description.statements = vec![concept("content", "contentTypes", "txt")];
    "Livro fictício".clone_into(&mut record.instance.title);
    record.instance.place = Some("São Paulo".to_owned());
    record.instance.publisher = Some("Editora Fictícia".to_owned());
    record.instance.date = Some("2020".to_owned());
    record.instance.extent = Some("120 p.".to_owned());
    record.instance.description.classes = vec!["Print".to_owned()];
    record.instance.identifiers = vec![NewIdentifier {
        kind: IdentifierKind::Isbn,
        value: "9788535914849".to_owned(),
        qualifier: None,
    }];
    record
}

/// A journal, as an import brings it.
fn journal() -> Record {
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields: vec![
            control(*b"001", "90001"),
            control(*b"003", "XX-Ficticia"),
            data(*b"022", &[(b'a', "1234-5679")]),
            data(*b"245", &[(b'a', "Revista fictícia de exemplos")]),
        ],
    }
}

/// The article of a journal, as created here from its host.
fn article() -> NewRecord {
    let mut record = book();
    record.instance.identifiers.clear();
    record
        .instance
        .description
        .statements
        .push(linked_host_entry(&journal(), Some("v. 2, n. 3, p. 10-20")).unwrap());
    record
}

fn control(tag: [u8; 3], value: &str) -> Field {
    Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    }
}

fn data(tag: [u8; 3], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators: *b"  ",
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

fn said(record: &Record) -> String {
    let mut all = String::new();
    for field in &record.fields {
        if let Field::Data { subfields, .. } = field {
            for subfield in subfields {
                all.push_str(&String::from_utf8_lossy(&subfield.value));
                all.push('\n');
            }
        }
    }
    all
}

#[test]
fn an_ordinary_book_and_an_article_lose_nothing() {
    for format in FORMATS {
        for record in [book(), article()] {
            let left = left_out(&record, format, &Limits::default()).unwrap();
            assert!(left.is_empty(), "{format:?}: {left:#?}");
        }
    }
}

#[test]
fn an_imported_record_that_nobody_changed_loses_nothing_in_marc21() {
    for raw in STAFF_EXPORT
        .split_inclusive(|&byte| byte == 0x1d)
        .filter(|raw| raw.len() > 1)
    {
        let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
        record.marc21_to_utf8();
        let mut source = Vec::new();
        record.write_iso2709(&mut source).unwrap();
        let mut model = marc_to_bibframe(&record, None).unwrap();
        model.source = Some(source);
        let left = left_out(&model, RecordFormat::Marc21, &Limits::default()).unwrap();
        assert!(left.is_empty(), "{left:#?}");
    }
}

/// A book with every property of the ontology that takes a text, and those texts.
fn full() -> (NewRecord, Vec<String>) {
    let mut record = book();
    let mut texts = Vec::new();
    for (entity, name) in [(Entity::Work, "obra"), (Entity::Instance, "edição")] {
        let description = match entity {
            Entity::Work => &mut record.work_description,
            _ => &mut record.instance.description,
        };
        for property in properties_of(entity) {
            if !matches!(property.kind, PropertyKind::Datatype) {
                continue;
            }
            let value = format!("valor de {name} em {}", property.name);
            description.statements.push(text(property.name, &value));
            texts.push(value);
        }
    }
    (record, texts)
}

/// Each text is in the file or in the report, never in neither, which is what the study
/// found (BF-2).
#[test]
fn every_text_of_a_full_record_is_in_the_file_or_in_the_report() {
    let (record, texts) = full();
    assert!(texts.len() > 20, "{}", texts.len());
    let file = said(&bibframe_to_marc(&record, None));
    let left = left_out(&record, RecordFormat::Marc21, &Limits::default()).unwrap();
    let report = format!("{left:?}");
    for value in &texts {
        assert_ne!(
            file.contains(value.as_str()),
            report.contains(&format!("{value:?}")),
            "{value}"
        );
    }
    assert!(!left.work.statements.is_empty() && !left.instance.statements.is_empty());
}

#[test]
fn a_role_in_words_stays_out_of_unimarc_alone() {
    let mut record = book();
    record.contributions[0].role = None;
    record.contributions[0].role_term = Some("quem costurou".to_owned());
    let left = |format| left_out(&record, format, &Limits::default()).unwrap();
    assert!(left(RecordFormat::Marc21).is_empty());
    assert_eq!(left(RecordFormat::Unimarc).roles, record.contributions);
}

#[test]
fn a_short_text_is_not_taken_for_a_part_of_another() {
    let mut record = book();
    // "20" stands inside "2020" and "120 p.", and has no place of its own.
    let duration = text("duration", "20");
    record
        .instance
        .description
        .statements
        .push(duration.clone());
    let left = left_out(&record, RecordFormat::Marc21, &Limits::default()).unwrap();
    assert_eq!(left.instance.statements, [duration]);
}

#[test]
fn an_article_leaves_as_a_part_and_a_volume_as_a_whole() {
    let level = |record: &NewRecord| char::from(bibframe_to_marc(record, None).leader[7]);
    assert_eq!(level(&book()), 'm');
    assert_eq!(level(&article()), 'a');
    let mut volume = article();
    volume.instance.identifiers = book().instance.identifiers;
    assert_eq!(level(&volume), 'm');
    let mut serial = article();
    serial.work_description.classes = vec!["Text".to_owned(), "Serial".to_owned()];
    assert_eq!(level(&serial), 'b');
    serial.instance.description.statements.clear();
    assert_eq!(level(&serial), 's');
}

#[test]
fn an_imported_level_stays_when_something_else_changes() {
    for level in *b"am" {
        let mut leader = *b"00000nam a2200000 a 4500";
        leader[7] = level;
        let original = Record {
            leader,
            fields: vec![
                data(*b"245", &[(b'a', "Capítulo inventado")]),
                data(*b"773", &[(b't', "Livro inventado"), (b'g', "p. 3-9")]),
            ],
        };
        let mut model = marc_to_bibframe(&original, None).unwrap();
        model.summary = Some("Um resumo novo.".to_owned());
        assert_eq!(bibframe_to_marc(&model, Some(&original)).leader[7], level);
    }
}

#[test]
fn a_note_of_publications_about_the_material_stays_in_581_when_edited() {
    let original = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            data(*b"245", &[(b'a', "Coleção inventada")]),
            data(*b"544", &[(b'a', "Outros papéis em um arquivo.")]),
            data(*b"581", &[(b'a', "Descrita em um catálogo.")]),
        ],
    };
    let mut model = marc_to_bibframe(&original, None).unwrap();
    let mut edited = 0;
    for statement in &mut model.instance.description.statements {
        if let Value::Resource(Resource {
            label: Some(label), ..
        }) = &mut statement.value
            && label == "Descrita em um catálogo."
        {
            "Descrita em dois catálogos.".clone_into(label);
            edited += 1;
        }
    }
    assert_eq!(edited, 1);
    let out = bibframe_to_marc(&model, Some(&original));
    assert_eq!(out.fields[1], original.fields[1]);
    assert_eq!(
        out.fields[2],
        data(*b"581", &[(b'a', "Descrita em dois catálogos.")])
    );
    assert_eq!(out.fields.len(), 3);
}

/// The file of `tools/marc-left-out-recorder/record.pl`: what Elzevir writes for the records
/// whose arrival in Koha is recorded. `UPDATE_MARC_LEFT_OUT=1` writes it again.
#[test]
fn the_records_that_koha_received_are_the_ones_written_today() {
    let path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/koha-marc-left-out.mrc");
    let part = bibframe_to_marc(&article(), None);
    let mut whole = part.clone();
    whole.leader[7] = b'm';
    let in_series = |title: &str, name: &str| {
        let mut record = book();
        title.clone_into(&mut record.work_title);
        title.clone_into(&mut record.instance.title);
        record.work_description.statements.push(series(name));
        bibframe_to_marc(&record, None)
    };
    let obsolete = in_series("Volume inventado", "Coleção inventada de exemplos");
    let mut current = in_series("Outro volume inventado", "Biblioteca inventada de amostras");
    let at = (current.fields.iter())
        .position(|field| field.tag().as_bytes() == b"440")
        .unwrap();
    current.fields[at] = data(
        *b"830",
        &[(b'a', "Biblioteca inventada de amostras"), (b'v', "7")],
    );
    let mut transcribed = data(
        *b"490",
        &[(b'a', "Biblioteca inventada de amostras"), (b'v', "7")],
    );
    if let Field::Data { indicators, .. } = &mut transcribed {
        *indicators = *b"1 ";
    }
    current.fields.insert(at, transcribed);
    let mut bytes = Vec::new();
    for record in [
        journal(),
        whole,
        part,
        obsolete,
        current,
        bibframe_to_marc(&full().0, None),
    ] {
        record.write_iso2709(&mut bytes).unwrap();
    }
    if std::env::var_os("UPDATE_MARC_LEFT_OUT").is_some() {
        std::fs::write(&path, &bytes).unwrap();
    }
    assert!(std::fs::read(&path).unwrap() == bytes, "{}", path.display());
}

/// The Work is number 7 of a series, as the form records it.
fn series(name: &str) -> Statement {
    let resource = |property: &str, class: &str, statements: Vec<Statement>| Statement {
        property: property.to_owned(),
        value: Value::Resource(Resource {
            class: class.to_owned(),
            label: None,
            statements,
        }),
    };
    let title = resource("title", "Title", vec![text("mainTitle", name)]);
    resource(
        "relation",
        "Relation",
        vec![
            concept("relationship", "relationship", "series"),
            resource("associatedResource", "Series", vec![title]),
            text("seriesEnumeration", "7"),
        ],
    )
}

/// What Koha answered about the six records of the file above (specification, section 5).
#[test]
fn koha_received_the_records_as_the_report_says() {
    const RECORDING: &str = include_str!("data/koha-marc-left-out.tsv");
    const FILE: &[u8] = include_bytes!("data/koha-marc-left-out.mrc");
    let lines: Vec<Vec<&str>> = RECORDING
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect())
        .collect();
    let of = |kind: &str| -> Vec<&[&str]> {
        (lines.iter().filter(|line| line[0] == kind))
            .map(|line| &line[1..])
            .collect()
    };
    // With the search by control number, Koha takes only an article with Leader/07 `a` for a
    // part of the journal: record 2 has `m`, record 3 is what Elzevir writes.
    assert_eq!(of("components"), [["0", "2,3", "0"], ["1", "3", "0"]]);
    // Both name their host, and where they stand in it.
    assert_eq!(of("host")[2], ["3", "1", "v. 2, n. 3, p. 10-20"]);
    // The series is found by its name in `440` as in `490` and `830`.
    assert_eq!(of("series"), [["4", "4", "0"], ["5", "5", "0"]]);

    // Of the full record, Koha has every field of the file, and so nothing of the report.
    let raw = (FILE.split_inclusive(|&byte| byte == 0x1d)).nth(5).unwrap();
    let sent = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
    let sent: Vec<String> = (sent.fields.iter())
        .filter_map(|field| match field {
            Field::Control { .. } => None,
            Field::Data {
                tag,
                indicators,
                subfields,
            } => Some(format!(
                "{}\t{}\t{}",
                String::from_utf8_lossy(tag.as_bytes()),
                String::from_utf8_lossy(indicators).replace(' ', "#"),
                (subfields.iter())
                    .map(|part| format!(
                        "${} {}",
                        char::from(part.code),
                        String::from_utf8_lossy(&part.value)
                    ))
                    .collect::<Vec<_>>()
                    .join(" ")
            )),
        })
        .collect();
    let stored: Vec<String> = (of("field").iter())
        .filter(|field| !field[0].starts_with("00"))
        .map(|field| field.join("\t"))
        .collect();
    assert_eq!(stored, sent);
    let (record, texts) = full();
    let left = left_out(&record, RecordFormat::Marc21, &Limits::default()).unwrap();
    let report = format!("{left:?}");
    let arrived = stored.join("\n");
    for value in &texts {
        assert_ne!(
            arrived.contains(value.as_str()),
            report.contains(&format!("{value:?}")),
            "{value}"
        );
    }
}
