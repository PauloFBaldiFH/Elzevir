// SPDX-License-Identifier: GPL-3.0-or-later
//! What an imported record gives the advanced search's fields and groups
//! (docs/specs/catalog/advanced-search.md, items 21 to 29).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::search::{CODED_AUDIENCE, document_of};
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
    book(b"200101s2008    bl            000 1 por d")
}

fn book(fixed: &[u8]) -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: fixed.to_vec(),
            },
            data(*b"041", *b"1 ", &[(b'a', "por"), (b'h', "eng")]),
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

/// A fictional book with two Items: one damaged and withdrawn, acquired on a date; the
/// other lost, its acquisition written as free text.
fn with_items() -> Vec<u8> {
    let record = Record {
        leader: *b"00000nam a2200000 a 4500",
        fields: vec![
            Field::Control {
                tag: Tag::new(*b"008"),
                value: b"200101s2008    bl            000 1 por d".to_vec(),
            },
            data(*b"245", *b"10", &[(b'a', "Luzes da costa")]),
            data(
                *b"952",
                *b"  ",
                &[
                    (b'a', "FICB"),
                    (b'b', "FICB"),
                    (b'd', "2025-03-24"),
                    (b'p', "FIC-0001"),
                    (b'y', "FICL"),
                    (b'4', "1"),
                    (b'0', "1"),
                ],
            ),
            data(
                *b"952",
                *b"  ",
                &[
                    (b'a', "FICB"),
                    (b'b', "FICB"),
                    (b'd', "comprado em 1999"),
                    (b'p', "FIC-0002"),
                    (b'y', "FICL"),
                    (b'1', "2"),
                ],
            ),
        ],
    };
    let mut out = Vec::new();
    record.write_iso2709(&mut out).unwrap();
    out
}

/// The search document of the one record in `marc`, imported into a new store.
fn imported(marc: &[u8]) -> elzevir_app::search::SearchDocument {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // The fictional codes of the Items, named before the import as a switch does.
    let named = [
        (CodeTable::Branch, "FICB", "Biblioteca Fictícia"),
        (CodeTable::ItemType, "FICL", "Livro"),
    ]
    .iter()
    .map(|(table, code, name)| NamedCode {
        table: *table,
        code: (*code).to_owned(),
        name: (*name).to_owned(),
    })
    .collect();
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(named)))
        .unwrap()
        .wait()
        .unwrap();
    let report = import_marc21(marc, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 1, "{report:?}");
    let instance = store.instance(InstanceId(1)).unwrap().unwrap();
    document_of(&instance, &store.items(instance.id).unwrap())
}

#[test]
fn an_imported_record_fills_the_name_and_series_fields() {
    let document = imported(&source());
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
    // The translation's original language is its own facet (item 29).
    assert_eq!(document.original_languages, ["eng"]);
    assert_eq!(document.languages, ["por"]);
    // The transcribed statement first, then the series relation from `830`.
    assert_eq!(
        document.series,
        ["Coleção Farol ; 2", "Coleção Farol (Editora Maresia)"]
    );
}

#[test]
fn an_imported_book_gives_its_coded_audience_genres_and_supplements() {
    // `008/22` juvenile, `24` bibliography, `31` index, `33` fiction, `34` biography.
    let fixed = b"200101s2008    bl     j  b    01 1b por d";
    assert_eq!(fixed.get(22..35), Some(&b"j  b    01 1b"[..]));
    let document = imported(&book(fixed));
    assert_eq!(document.audiences, [format!("{CODED_AUDIENCE}juv")]);
    assert_eq!(document.supplements, ["bibliography", "index"]);
    assert!(document.genres.iter().any(|genre| genre == "Fiction"));
    assert!(document.genres.iter().any(|genre| genre == "Biographies"));
}

#[test]
fn imported_items_give_their_statuses_and_acquisition_days() {
    // docs/specs/catalog/advanced-search.md, items 45 and 47.
    let document = imported(&with_items());
    assert_eq!(document.item_statuses, ["lost", "withdrawn", "damaged"]);
    // The free-text date takes part in no range.
    assert_eq!(document.acquired, [20_250_324]);
}
