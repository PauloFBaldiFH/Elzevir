// SPDX-License-Identifier: GPL-3.0-or-later
//! Notes longer than a field of ISO 2709 in every format that leaves, and records that
//! cannot be written (docs/specs/marc/writing.md, items 8 and 9; docs/specs/opac/
//! oai-pmh.md, item 18; docs/specs/catalog/command-line.md, items 9 to 9e).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

mod oai_client;

use std::path::Path;
use std::process::{Command, Output};
use std::sync::Arc;

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewNote, NewRecord};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::{
    RecordExportError, RecordFormat, TooLong, export_record, left_out_of, stored_record,
};
use elzevir_app::import::{ImportOptions, import_marc21, import_marcxml};
use elzevir_domain::catalog::{InstanceId, NoteKind};
use elzevir_marc::{Field, Limits, Record, RecordRef};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

use oai_client::{app, empty_index, get, token};

fn open(dir: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// `letters` letters of words, each with its number, so a lost one is seen.
fn words(letters: usize) -> String {
    (1..=letters)
        .map(|number| format!("palavra{number}"))
        .scan(0, |len, word| {
            *len += word.len() + 1;
            (*len <= letters).then_some(word)
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn add(store: &ElzevirStore, title: &str, notes: Vec<(NoteKind, String)>) {
    let record = NewRecord {
        work_title: title.to_owned(),
        instance: NewInstance {
            title: title.to_owned(),
            notes: notes
                .into_iter()
                .map(|(kind, text)| NewNote {
                    visibility: None,
                    kind,
                    text,
                })
                .collect(),
            ..NewInstance::default()
        },
        ..NewRecord::default()
    };
    submit(store, record);
}

fn submit(store: &ElzevirStore, record: NewRecord) {
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
}

fn exported(
    store: &ElzevirStore,
    instance: i64,
    format: RecordFormat,
) -> Result<Vec<u8>, RecordExportError> {
    export_record(store, InstanceId(instance), format, &Limits::default())
        .map(|record| record.unwrap())
}

/// The `$a` of each field `tag` of an ISO 2709 record.
fn notes_of(bytes: &[u8], tag: [u8; 3]) -> Vec<String> {
    Record::from_ref(&RecordRef::parse(bytes, &Limits::default()).unwrap())
        .fields
        .iter()
        .filter(|field| *field.tag().as_bytes() == tag)
        .flat_map(|field| match field {
            Field::Data { subfields, .. } => subfields.clone(),
            Field::Control { .. } => Vec::new(),
        })
        .map(|subfield| String::from_utf8(subfield.value).unwrap())
        .collect()
}

#[test]
fn a_note_of_twelve_thousand_letters_leaves_whole_in_every_format() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open(dir.path()));
    let long = words(12_000);
    add(
        &store,
        "Obra de nota longa",
        vec![(NoteKind::General, long.clone())],
    );

    for (format, tag) in [
        (RecordFormat::Marc21, *b"500"),
        (RecordFormat::Unimarc, *b"300"),
    ] {
        let bytes = exported(&store, 1, format).unwrap();
        let notes = notes_of(&bytes, tag);
        assert_eq!(notes.len(), 2, "{format:?}");
        assert_eq!(notes.join(" "), long, "{format:?}");
    }
    for format in [RecordFormat::MarcXml, RecordFormat::UnimarcXml] {
        let xml = String::from_utf8(exported(&store, 1, format).unwrap()).unwrap();
        assert!(xml.contains(&format!(">{long}<")), "{format:?}");
    }
    // Nor is the day the record was made, which goes in a control field, told as lost.
    for format in [RecordFormat::Marc21, RecordFormat::Unimarc] {
        let left = left_out_of(store.as_ref(), InstanceId(1), format, &Limits::default());
        let left = left.unwrap().unwrap();
        assert!(left.is_empty(), "{format:?}: {left:?}");
    }

    let (app, events) = app(&store, empty_index(), 50);
    for format in ["marc21", "marcxml", "oai_dc", "bibframe"] {
        let page = get(&app, &[("verb", "ListRecords"), ("metadataPrefix", format)]);
        // Dublin Core takes the summary and no general note.
        assert_eq!(page.contains(&long), format != "oai_dc", "{format}");
        assert!(!page.contains("deleted"), "{format}");
    }
    assert!(events.lock().unwrap().iter().all(|e| e.broken.is_empty()));
}

/// The audit's other record: twelve contents notes that fit one by one and not together.
#[test]
fn a_record_too_long_for_iso_2709_is_refused_there_and_goes_whole_in_xml() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open(dir.path()));
    let note = words(8_800);
    add(
        &store,
        "Obra de doze sumários",
        vec![(NoteKind::Contents, note.clone()); 12],
    );
    for format in [RecordFormat::Marc21, RecordFormat::Unimarc] {
        let Err(RecordExportError::Failure(failure)) = exported(&store, 1, format) else {
            panic!("{format:?} should be refused");
        };
        assert!(
            matches!(failure.too_long(), Some(TooLong::Record { len }) if len > 99_999),
            "{failure:?}"
        );
    }
    for format in [RecordFormat::MarcXml, RecordFormat::UnimarcXml] {
        let xml = String::from_utf8(exported(&store, 1, format).unwrap()).unwrap();
        assert_eq!(xml.matches(&note).count(), 12, "{format:?}");
    }
    let (app, _) = app(&store, empty_index(), 50);
    let page = get(
        &app,
        &[("verb", "ListRecords"), ("metadataPrefix", "marc21")],
    );
    assert_eq!(page.matches(&note).count(), 12);
}

#[test]
fn a_long_note_comes_in_from_marcxml_and_goes_out_again() {
    let source = tempfile::tempdir().unwrap();
    let first = open(source.path());
    let long = words(25_000);
    add(
        &first,
        "Obra que viaja",
        vec![(NoteKind::General, long.clone())],
    );
    let xml = exported(&first, 1, RecordFormat::MarcXml).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let second = open(dir.path());
    let report = import_marcxml(xml.as_slice(), &second, &ImportOptions::default()).unwrap();
    assert_eq!((report.read, report.imported), (1, 1), "{report:?}");
    let stored = stored_record(&second, InstanceId(1)).unwrap().unwrap();
    let texts: Vec<&str> = stored
        .record
        .instance
        .notes
        .iter()
        .map(|note| note.text.as_str())
        .collect();
    assert_eq!(texts.len(), 3);
    assert_eq!(texts.join(" "), long);

    // A long summary too: its first part is the summary and the others stand beside it.
    let summary = words(12_000);
    let record = NewRecord {
        work_title: "Obra de resumo longo".to_owned(),
        summary: Some(summary.clone()),
        ..NewRecord::default()
    };
    submit(&first, record);
    let xml = exported(&first, 2, RecordFormat::MarcXml).unwrap();
    import_marcxml(xml.as_slice(), &second, &ImportOptions::default()).unwrap();
    let bytes = exported(&second, 2, RecordFormat::Marc21).unwrap();
    assert_eq!(notes_of(&bytes, *b"520").join(" "), summary);

    // What came in as three notes goes out as the same three, and comes in again.
    let bytes = exported(&second, 1, RecordFormat::Marc21).unwrap();
    assert_eq!(notes_of(&bytes, *b"500").join(" "), long);
    let dir = tempfile::tempdir().unwrap();
    let third = open(dir.path());
    let report = import_marc21(bytes.as_slice(), &third, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
}

/// Damages the stored source of `instance`, as a sector of the disk would.
fn damage(dir: &Path, instance: i64) {
    let changed = rusqlite::Connection::open(dir.join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE source_records SET record = CAST('damaged' AS BLOB)
             WHERE instance_id = ?1",
            [instance],
        )
        .unwrap();
    assert_eq!(changed, 1);
}

fn import_short(store: &ElzevirStore, records: i64) {
    let mut file = Vec::new();
    for number in 1..=records {
        let dir = tempfile::tempdir().unwrap();
        let one = open(dir.path());
        add(&one, &format!("Obra {number}"), Vec::new());
        file.extend(exported(&one, 1, RecordFormat::Marc21).unwrap());
    }
    let report = import_marc21(file.as_slice(), store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, u64::try_from(records).unwrap());
}

#[test]
fn a_record_that_cannot_be_written_is_passed_over_and_never_told_as_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(open(dir.path()));
    import_short(&store, 5);
    // One at the end of a page, and the whole page after it.
    for instance in [2, 3, 4] {
        damage(dir.path(), instance);
    }
    let (app, events) = app(&store, empty_index(), 2);
    let ask = |more: (&str, &str)| get(&app, &[("verb", "ListRecords"), more]);

    let first = ask(("metadataPrefix", "oai_dc"));
    assert_eq!(first.matches("<record>").count(), 1);
    assert!(first.contains(":1</identifier>") && !first.contains("deleted"));
    // The page of 3 and 4 has nothing to give, so the next one takes its place.
    let last = ask(("resumptionToken", &token(&first).unwrap()));
    assert_eq!(last.matches("<record>").count(), 1);
    assert!(last.contains(":5</identifier>") && !last.contains("deleted"));
    assert!(last.contains("<resumptionToken cursor=\"1\"/>"), "{last}");
    let broken: Vec<i64> = events
        .lock()
        .unwrap()
        .iter()
        .flat_map(|event| event.broken.clone())
        .collect();
    assert_eq!(broken, [2, 3, 4]);

    let one = get(
        &app,
        &[
            ("verb", "GetRecord"),
            ("identifier", "biblioteca.example:3"),
            ("metadataPrefix", "marc21"),
        ],
    );
    assert!(
        one.contains("<error code=\"cannotDisseminateFormat\">"),
        "{one}"
    );
    assert!(!one.contains("deleted"));

    for instance in [1, 5] {
        damage(dir.path(), instance);
    }
    let none = ask(("metadataPrefix", "oai_dc"));
    assert!(none.contains("<error code=\"noRecordsMatch\">"), "{none}");
}

fn elzevir(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_elzevir"))
        .args(args)
        .env_remove("ELZEVIR_SERIAL")
        .output()
        .unwrap()
}

#[test]
fn the_export_command_says_by_its_code_that_records_stayed_out() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    std::fs::create_dir(&data).unwrap();
    {
        let store = open(&data);
        add(&store, "Obra curta", Vec::new());
    }
    let output = dir.path().join("catalog.mrc");
    let export = |data: &Path| {
        elzevir(&[
            "export",
            "--data-dir",
            data.to_str().unwrap(),
            "--output",
            output.to_str().unwrap(),
        ])
    };
    let whole = export(&data);
    assert_eq!(whole.status.code(), Some(0), "{whole:?}");
    let good = std::fs::read(&output).unwrap();

    {
        let store = open(&data);
        add(
            &store,
            "Obra de doze sumários",
            vec![(NoteKind::Contents, words(8_800)); 12],
        );
    }
    let partial = export(&data);
    assert_eq!(partial.status.code(), Some(3), "{partial:?}");
    let said = String::from_utf8(partial.stderr).unwrap();
    assert!(said.contains("record 2 not exported"), "{said}");
    // The file is whole without it.
    assert_eq!(std::fs::read(&output).unwrap(), good);

    // An export that stops keeps the file that was there.
    rusqlite::Connection::open(data.join("elzevir.db"))
        .unwrap()
        .execute_batch("ALTER TABLE instances RENAME COLUMN title TO title_gone")
        .unwrap();
    let stopped = export(&data);
    assert_eq!(stopped.status.code(), Some(1), "{stopped:?}");
    assert_eq!(std::fs::read(&output).unwrap(), good);
    let files: Vec<_> = std::fs::read_dir(dir.path()).unwrap().collect();
    assert_eq!(files.len(), 2, "{files:?}");
}
