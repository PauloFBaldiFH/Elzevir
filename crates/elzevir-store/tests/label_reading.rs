// SPDX-License-Identifier: GPL-3.0-or-later
//! What labels print, read from an imported record (docs/specs/catalog/labels.md, items 34
//! and 60). Fictional records only.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::HashMap;
use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::label_reading::{LabelReader, label_values};
use elzevir_domain::catalog::{InstanceId, ItemId};
use elzevir_domain::label_design::Part;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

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

fn marc(fields: Vec<Field>) -> Vec<u8> {
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

/// Names the fictional codes: branch and Item type rows exist from here on.
fn name_codes(store: &ElzevirStore) {
    let codes = [
        (CodeTable::Branch, "FICB", "Biblioteca Fictícia"),
        (CodeTable::ItemType, "FICL", "Livro"),
        (CodeTable::Location, "FICI", "Infantil"),
        (CodeTable::Collection, "FICC", "Literatura"),
    ];
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(
            codes
                .iter()
                .map(|(table, code, name)| NamedCode {
                    table: *table,
                    code: (*code).to_owned(),
                    name: (*name).to_owned(),
                })
                .collect(),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

/// A fictional record with every field a label reads, and a bare one.
fn library(dir: &Path) -> (ElzevirStore, HashMap<String, ItemId>) {
    let store = ElzevirStore::open(
        &dir.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    name_codes(&store);
    let full = marc(vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9670001".to_vec(),
        },
        data(*b"020", *b"  ", &[(b'a', "9788535910663")]),
        data(*b"020", *b"  ", &[(b'a', "8535910662")]),
        data(*b"022", *b"  ", &[(b'a', "1234-5679")]),
        data(
            *b"100",
            *b"1 ",
            &[(b'a', "Assis, Machado de,"), (b'd', "1839-1908")],
        ),
        data(
            *b"245",
            *b"10",
            &[(b'a', "Dom Casmurro :"), (b'b', "romance /")],
        ),
        data(
            *b"260",
            *b"  ",
            &[
                (b'a', "Rio de Janeiro :"),
                (b'b', "Garnier,"),
                (b'c', "1899."),
            ],
        ),
        data(
            *b"300",
            *b"  ",
            &[(b'a', "297 p. :"), (b'b', "il. ;"), (b'c', "21 cm")],
        ),
        data(*b"490", *b"0 ", &[(b'a', "Grandes vultos ;"), (b'v', "3")]),
        data(
            *b"650",
            *b" 4",
            &[(b'a', "Ficção brasileira"), (b'x', "Século XIX")],
        ),
        data(*b"999", *b"  ", &[(b'c', "9670001")]),
        data(
            *b"952",
            *b"  ",
            &[
                (b'a', "FICB"),
                (b'b', "FICB"),
                (b'c', "FICI"),
                (b'8', "FICC"),
                (b'i', "T-0042"),
                (b'o', "869.3 A848d"),
                (b'p', "FICT-R1"),
                (b't', "ex.2"),
                (b'y', "FICL"),
            ],
        ),
    ]);
    let bare = marc(vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9670002".to_vec(),
        },
        data(*b"245", *b"00", &[(b'a', "Sem mais nada")]),
        data(*b"999", *b"  ", &[(b'c', "9670002")]),
        data(
            *b"952",
            *b"  ",
            &[(b'a', "FICB"), (b'p', "FICT-R2"), (b'y', "FICL")],
        ),
    ]);
    for file in [full, bare] {
        let report = import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
        assert!(report.failures.is_empty() && report.item_failures.is_empty());
    }
    // Shelving locations and collections are rows per branch that the import creates, so
    // their names are given again once the rows exist (item 23b).
    name_codes(&store);
    let items = Connection::open(dir.join("elzevir.db"))
        .unwrap()
        .prepare("SELECT barcode, id FROM items")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, ItemId(row.get(1)?))))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (store, items)
}

#[test]
fn each_part_reads_the_catalog_as_it_shows_it() {
    let dir = tempfile::tempdir().unwrap();
    let (store, items) = library(dir.path());
    let sources = store.label_sources(&[items["FICT-R1"]]).unwrap();
    let values = label_values(&sources[0]);
    let read = |part: Part| values.value(&part);
    let expected = [
        (Part::Branch, Some("Biblioteca Fictícia")),
        (Part::Title, Some("Dom Casmurro")),
        (Part::Subtitle, Some("romance")),
        (Part::MainContributor, Some("Assis, Machado de,")),
        (Part::ContributorDates, Some("1839-1908")),
        (Part::CallNumber, Some("869.3 A848d")),
        (Part::SeriesTitle, Some("Grandes vultos")),
        (Part::SeriesNumbering, Some("3")),
        (Part::PlaceOfPublication, Some("Rio de Janeiro")),
        (Part::Publisher, Some("Garnier")),
        (Part::DateOfPublication, Some("1899")),
        (Part::Extent, Some("297 p.")),
        (Part::OtherPhysicalDetails, Some("il.")),
        (Part::Dimensions, Some("21 cm")),
        (Part::Isbn, Some("9788535910663")),
        (Part::Issn, Some("1234-5679")),
        (Part::Subject, Some("Ficção brasileira")),
        (Part::ItemType, Some("Livro")),
        (Part::Location, Some("Infantil")),
        (Part::Collection, Some("Literatura")),
        (Part::CopyNumber, Some("ex.2")),
        (Part::AccessionNumber, Some("T-0042")),
        (Part::Barcode, Some("FICT-R1")),
    ];
    let found: Vec<(Part, Option<String>)> = expected
        .iter()
        .map(|(part, _)| (part.clone(), read(part.clone())))
        .collect();
    let wanted: Vec<(Part, Option<String>)> = expected
        .iter()
        .map(|(part, text)| (part.clone(), text.map(str::to_owned)))
        .collect();
    assert_eq!(found, wanted);
}

#[test]
fn an_item_not_saved_yet_has_the_parts_of_its_instance_and_work_only() {
    let dir = tempfile::tempdir().unwrap();
    let (store, items) = library(dir.path());
    let saved = label_values(&store.label_sources(&[items["FICT-R1"]]).unwrap()[0]);
    let instance: i64 = Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT instance_id FROM items WHERE id = ?1",
            [items["FICT-R1"].0],
            |row| row.get(0),
        )
        .unwrap();
    let new = store.instance_label(InstanceId(instance)).unwrap().unwrap();
    let of_the_item = [
        Part::Branch,
        Part::CallNumber,
        Part::ItemType,
        Part::Location,
        Part::Collection,
        Part::CopyNumber,
        Part::AccessionNumber,
        Part::Barcode,
    ];
    let shared: Vec<_> = saved
        .0
        .into_iter()
        .filter(|(part, _)| !of_the_item.contains(part))
        .collect();
    assert_eq!(new.0, shared);
    assert_eq!(store.instance_label(InstanceId(987_654)).unwrap(), None);
}

#[test]
fn items_come_in_order_once_per_mention_and_a_bare_record_gives_few_parts() {
    let dir = tempfile::tempdir().unwrap();
    let (store, items) = library(dir.path());
    let asked = [
        items["FICT-R2"],
        ItemId(987_654),
        items["FICT-R1"],
        items["FICT-R2"],
    ];
    let sources = store.label_sources(&asked).unwrap();
    let order: Vec<ItemId> = sources.iter().map(|source| source.item).collect();
    assert_eq!(
        order,
        [items["FICT-R2"], items["FICT-R1"], items["FICT-R2"]]
    );
    let bare = label_values(&sources[0]);
    let parts: Vec<Part> = bare.0.iter().map(|(part, _)| part.clone()).collect();
    assert_eq!(
        parts,
        [Part::Branch, Part::Title, Part::ItemType, Part::Barcode]
    );
}
