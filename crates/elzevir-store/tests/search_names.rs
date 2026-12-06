// SPDX-License-Identifier: GPL-3.0-or-later
//! Names and series reach their own search fields from an imported record
//! (docs/specs/catalog/advanced-search.md, item 21).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogReader;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::search::document_of;
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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

/// One fictional record with every kind of name, as author and as subject, and a series
/// both transcribed (`490`) and controlled (`830`).
fn source() -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: b"200101s2008    bl            000 1 por d".to_vec(),
            },
            data(
                *b"100",
                *b"1 ",
                &[(b'a', "Lima, Teodora,"), (b'd', "1950-")],
            ),
            data(
                *b"245",
                *b"10",
                &[(b'a', "Luzes da costa /"), (b'c', "Teodora Lima.")],
            ),
            data(*b"490", *b"1 ", &[(b'a', "Coleção Farol ;"), (b'v', "2")]),
            data(*b"600", *b"30", &[(b'a', "Prado (Família)")]),
            data(
                *b"600",
                *b"10",
                &[(b'a', "Souza, Inês,"), (b'd', "1901-1980")],
            ),
            data(*b"610", *b"20", &[(b'a', "Sociedade dos Faroleiros")]),
            data(*b"650", *b" 0", &[(b'a', "Faróis")]),
            data(*b"710", *b"2 ", &[(b'a', "Editora Maresia")]),
            data(
                *b"711",
                *b"2 ",
                &[(b'a', "Encontro de Marinheiros"), (b'c', "Ilhéus")],
            ),
            data(
                *b"830",
                *b" 0",
                &[(b'a', "Coleção Farol (Editora Maresia)")],
            ),
        ],
    };
    let mut out = Vec::new();
    record.write_iso2709(&mut out).unwrap();
    out
}

#[test]
fn an_imported_record_fills_the_name_and_series_fields() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let report = import_marc21(source().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1);
    let instance = store.instance(InstanceId(1)).unwrap().unwrap();
    let document = document_of(&instance, &store.items(instance.id).unwrap());
    let starts = |values: &[String]| -> Vec<String> {
        values
            .iter()
            .map(|value| value.split(',').next().unwrap_or_default().to_owned())
            .collect()
    };
    assert_eq!(
        starts(&document.persons),
        ["Lima", "Prado (Família)", "Souza"]
    );
    assert_eq!(
        document.organizations,
        ["Editora Maresia", "Sociedade dos Faroleiros"]
    );
    assert_eq!(document.meetings, ["Encontro de Marinheiros Ilhéus"]);
    // The transcribed statement first, then the series relation from `830`.
    assert_eq!(
        document.series,
        ["Coleção Farol ; 2", "Coleção Farol (Editora Maresia)"]
    );
}
