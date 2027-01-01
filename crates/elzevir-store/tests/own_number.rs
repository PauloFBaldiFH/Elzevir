// SPDX-License-Identifier: GPL-3.0-or-later
//! The number a record leaves with, and the place it comes back to
//! (docs/specs/catalog/authority-export.md, item 4b; record-matching.md, item 5a). Every
//! record is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewRecord};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::{ExportOptions, export_marc21};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::matching::{ItemAction, Matching, OnMatch, OnNoMatch};
use elzevir_domain::catalog::MatchRule;
use elzevir_marc::{Field, Limits, Record, RecordRef, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A leaflet made here, with no ISBN, no ISSN and no control number.
const LEAFLET: &str = "INSERT INTO works (id, title) VALUES (9000, 'As abelhas nativas');
     INSERT INTO instances (id, work_id, title) VALUES (9000, 9000, 'As abelhas nativas');";
const CODE: &str = "UPDATE staff_settings SET organization_code = 'XX-Fic';";

fn sql(dir: &tempfile::TempDir, statements: &str) {
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(statements)
        .unwrap();
}

fn control(tag: [u8; 3], value: &str) -> Field {
    Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    }
}

fn titled(title: &str, controls: &[(&[u8; 3], &str)]) -> Record {
    let mut fields: Vec<Field> = controls
        .iter()
        .map(|(tag, value)| control(**tag, value))
        .collect();
    fields.push(Field::Data {
        tag: Tag::new(*b"245"),
        indicators: *b"00",
        subfields: vec![Subfield {
            code: b'a',
            value: title.as_bytes().to_vec(),
        }],
    });
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
}

fn written(record: &Record) -> Vec<u8> {
    let mut out = Vec::new();
    record.write_iso2709(&mut out).unwrap();
    out
}

fn export(store: &ElzevirStore) -> Vec<Record> {
    let mut out = Vec::new();
    let options = ExportOptions {
        batch: NonZeroUsize::new(10).unwrap(),
        ..ExportOptions::default()
    };
    let report = export_marc21(store, &mut out, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    out.split_inclusive(|&b| b == 0x1d)
        .map(|raw| Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap()))
        .collect()
}

/// `001` and `003` of `record`.
fn numbers(record: &Record) -> [Option<String>; 2] {
    [b"001", b"003"].map(|wanted| {
        record.fields.iter().find_map(|field| match field {
            Field::Control { tag, value } if tag.as_bytes() == wanted => {
                Some(String::from_utf8(value.clone()).unwrap())
            }
            _ => None,
        })
    })
}

fn replacing() -> Matching {
    Matching {
        rule: MatchRule::ControlNumber,
        on_match: OnMatch::Replace,
        on_no_match: OnNoMatch::CreateNew,
        items: ItemAction::Ignore,
    }
}

/// Imports `file` by the control number, reviewed as the screen does.
fn import(store: &ElzevirStore, file: &[u8]) {
    let mut options = ImportOptions {
        matching: Some(replacing()),
        ..ImportOptions::default()
    };
    options.reviewed = store
        .readers()
        .preview_import(file, options.clone())
        .unwrap()
        .scopes
        .into_iter()
        .map(|(_, scope)| scope)
        .collect();
    let report = import_marc21(file, store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

fn titles(store: &ElzevirStore) -> Vec<(i64, String)> {
    store
        .readers()
        .read(|c| {
            c.prepare("SELECT id, title FROM instances ORDER BY id")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                .collect::<rusqlite::Result<_>>()
        })
        .unwrap()
}

#[test]
fn a_record_with_no_number_leaves_with_the_librarys_and_comes_back_to_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    sql(&dir, LEAFLET);
    // A library with no code has no way to say whose number it is.
    assert_eq!(numbers(&export(&store)[0]), [None, None]);

    sql(&dir, CODE);
    let mut left = export(&store);
    assert_eq!(
        numbers(&left[0]),
        [Some("9000".to_owned()), Some("XX-Fic".to_owned())]
    );
    // Nothing was stored.
    let stored: i64 = store
        .readers()
        .read(|c| c.query_row("SELECT count(*) FROM control_numbers", [], |row| row.get(0)))
        .unwrap();
    assert_eq!(stored, 0);

    // Corrected in another program, it comes back twice.
    for field in &mut left[0].fields {
        if let Field::Data { tag, subfields, .. } = field
            && tag.as_bytes() == b"245"
        {
            subfields[0].value = b"As abelhas nativas do Parana".to_vec();
        }
    }
    let file = written(&left[0]);
    for _ in 0..2 {
        import(&store, &file);
        assert_eq!(
            titles(&store),
            [(9000, "As abelhas nativas do Parana".to_owned())]
        );
    }
    // The number is now the record's own, and leaves as it came.
    assert_eq!(
        numbers(&export(&store)[0]),
        [Some("9000".to_owned()), Some("XX-Fic".to_owned())]
    );
}

#[test]
fn a_number_of_someone_else_or_of_a_deleted_record_is_no_match() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    sql(&dir, LEAFLET);
    sql(&dir, CODE);
    let own: &[(&[u8; 3], &str)] = &[(b"001", "9000"), (b"003", "XX-Fic")];
    for arriving in [
        // No agency, and another one.
        titled("As abelhas nativas", &[(b"001", "9000")]),
        titled(
            "As abelhas nativas",
            &[(b"001", "9000"), (b"003", "YY-Outra")],
        ),
        // The record of that number is another book.
        titled("Receitas da serra", own),
    ] {
        import(&store, &written(&arriving));
    }
    assert_eq!(
        titles(&store)
            .into_iter()
            .map(|(_, title)| title)
            .collect::<Vec<_>>(),
        [
            "As abelhas nativas",
            "As abelhas nativas",
            "As abelhas nativas",
            "Receitas da serra"
        ]
    );
}

/// A record brought from the library's Koha may have, under the same code, the number that
/// is another record's here.
#[test]
fn two_records_of_one_number_are_told_apart_by_the_title() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    sql(&dir, LEAFLET);
    sql(&dir, CODE);
    let own: &[(&[u8; 3], &str)] = &[(b"001", "9000"), (b"003", "XX-Fic")];
    import(&store, &written(&titled("Peixes do rio", own)));
    assert_eq!(titles(&store).len(), 2);
    // Each comes back to its own record.
    for title in ["Peixes do rio", "As abelhas nativas"] {
        import(&store, &written(&titled(title, own)));
    }
    let titles: Vec<String> = titles(&store).into_iter().map(|(_, title)| title).collect();
    assert_eq!(titles, ["As abelhas nativas", "Peixes do rio"]);
}

/// A record made here leaves with the day it was made, and says when it has no number
/// (authority-export.md, item 4c; marc-left-out.md, item 13a).
#[test]
fn a_record_made_here_leaves_with_the_day_it_was_made() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let record = NewRecord {
        work_title: "As abelhas nativas".to_owned(),
        instance: NewInstance {
            title: "As abelhas nativas".to_owned(),
            ..NewInstance::default()
        },
        ..NewRecord::default()
    };
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record,
        ))))
        .unwrap()
        .wait()
        .unwrap();
    sql(&dir, "UPDATE audit_log SET at = '2026-03-09T10:00:00Z';");
    let fixed = |store: &ElzevirStore| {
        let record = export(store).remove(0);
        record.fields.into_iter().find_map(|field| match field {
            Field::Control { tag, value } if tag.as_bytes() == b"008" => {
                Some(String::from_utf8(value).unwrap())
            }
            _ => None,
        })
    };
    assert!(fixed(&store).unwrap().starts_with("260309"));
    let unnumbered = || {
        export_marc21(&store, &mut Vec::new(), &ExportOptions::default())
            .unwrap()
            .unnumbered
    };
    assert_eq!(unnumbered(), 1);
    sql(&dir, CODE);
    assert_eq!(unnumbered(), 0);
    // A record whose first line is a change says nothing of the day it was made.
    sql(
        &dir,
        "UPDATE audit_log SET kind = 'catalog.update_instance';",
    );
    assert!(fixed(&store).unwrap().starts_with("      "));
}
