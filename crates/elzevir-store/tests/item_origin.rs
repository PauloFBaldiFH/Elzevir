// SPDX-License-Identifier: GPL-3.0-or-later
//! Where an Item came from, the day of its replacement price and its address: brought by
//! the import, kept or replaced by an import that replaces Items, read from the source
//! records by the migration, and named after the vendor by the switch
//! (docs/specs/catalog/items.md, items 49 to 55).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::matching::{ItemAction, Matching};
use elzevir_app::vendors::{VendorCommand, VendorOutput};
use elzevir_domain::catalog::MatchRule;
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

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

/// One `952`: its barcode, call number and other subfields.
type ItemField<'a> = (&'a str, &'a str, &'a [(u8, &'a str)]);

/// A fictional record whose `952`s carry the given barcode, call number and other subfields.
fn record(items: &[ItemField<'_>]) -> Vec<u8> {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9600301".to_vec(),
        },
        data(*b"245", &[(b'a', "Livro fictício das origens")]),
        data(*b"999", &[(b'c', "9600301")]),
    ];
    for (barcode, call_number, others) in items {
        let mut subfields = vec![
            (b'a', "FICB"),
            (b'b', "FICB"),
            (b'o', *call_number),
            (b'p', *barcode),
            (b'y', "FICL"),
        ];
        subfields.extend_from_slice(others);
        fields.push(data(*b"952", &subfields));
    }
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

/// A store with the fictional branch and item type of [`record`].
fn ready(path: &Path) -> ElzevirStore {
    let store = open(path);
    for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.to_owned(),
                    code: code.to_owned(),
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    store
}

fn import(store: &ElzevirStore, file: &[u8], matching: Option<Matching>) {
    let mut options = ImportOptions {
        origin: Some("test-koha".into()),
        matching,
        ..ImportOptions::default()
    };
    if matching.is_some() {
        options.reviewed = store
            .readers()
            .preview_import(file, options.clone())
            .unwrap()
            .scopes
            .into_iter()
            .map(|(_, scope)| scope)
            .collect();
    }
    let report = import_marc21(file, store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert!(
        report.item_failures.is_empty(),
        "{:?}",
        report.item_failures
    );
}

/// Who each Item came from, the day of its replacement price and its address.
type Origin = (Option<String>, Option<String>, Option<String>);

fn origins(store: &ElzevirStore) -> Vec<Origin> {
    store
        .readers()
        .read(|c| {
            c.prepare(
                "SELECT i.came_from, i.replacement_price_on,
                     (SELECT s.iri FROM statements s
                      JOIN ontology_names p ON p.id = s.property
                      WHERE s.subject_kind = 4 AND s.subject_id = i.id AND s.parent IS NULL
                        AND p.name = 'electronicLocator')
                 FROM items i ORDER BY i.id",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<_, _>>()
        })
        .unwrap()
}

fn origin(from: &str, day: &str, address: &str) -> Origin {
    let text = |text: &str| (!text.is_empty()).then(|| text.to_owned());
    (text(from), text(day), text(address))
}

const KEPT: &[(u8, &str)] = &[
    (b'e', "7"),
    (b'w', "2020-03-04"),
    (b'u', "https://example.org/copia"),
];

#[test]
fn an_import_that_replaces_items_keeps_what_it_does_not_bring() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[("FICT-O1", "869 F1", KEPT), ("FICT-O2", "869 F2", KEPT)]),
        None,
    );
    let whole = origin("7", "2020-03-04", "https://example.org/copia");
    assert_eq!(origins(&store), [whole.clone(), whole.clone()]);
    let matching = Matching {
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    import(
        &store,
        &record(&[
            ("FICT-O1", "869 F1", &[]),
            (
                "FICT-O2",
                "869 F2",
                &[(b'e', "Troca"), (b'u', "https://example.org/nova")],
            ),
        ]),
        Some(matching),
    );
    assert_eq!(
        origins(&store),
        [
            whole,
            origin("Troca", "2020-03-04", "https://example.org/nova")
        ]
    );
}

#[test]
fn the_migration_reads_the_origin_of_items_stored_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    let mut numbered = KEPT.to_vec();
    numbered.push((b'i', "T-9"));
    import(
        &store,
        &record(&[
            ("FICT-O1", "869 F1", KEPT),
            ("FICT-O2", "869 F2", &numbered),
            ("FICT-O3", "869 F3", &[(b'e', "Permuta")]),
            ("FICT-O4", "869 F4", KEPT),
            ("FICT-O5", "869 F4", KEPT),
        ]),
        None,
    );
    drop(store);
    // The second Item has another barcode now, and the third another call number. The last
    // two lost their barcodes, and nothing tells them apart.
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DELETE FROM statements WHERE subject_kind = 4;
             UPDATE items SET barcode = 'FICT-Z' WHERE barcode = 'FICT-O2';
             UPDATE items SET call_number = 'R 1' WHERE barcode = 'FICT-O3';
             UPDATE items SET barcode = NULL WHERE call_number = '869 F4';
             INSERT INTO vendors (id, name, active, notes) VALUES (3, 'Livraria Fictícia', 1, '');
             INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (15, '7', 3);
             ALTER TABLE items DROP COLUMN came_from;
             ALTER TABLE items DROP COLUMN replacement_price_on;
             ALTER TABLE deleted_items DROP COLUMN came_from;
             ALTER TABLE deleted_items DROP COLUMN replacement_price_on;
             ALTER TABLE technical_settings DROP COLUMN call_number_from;
             PRAGMA user_version = 547;",
        )
        .unwrap();
    let store = open(dir.path());
    // A number of a vendor is its name (item 51).
    let named = origin(
        "Livraria Fictícia",
        "2020-03-04",
        "https://example.org/copia",
    );
    let nothing = origin("", "", "");
    assert_eq!(
        origins(&store),
        [
            named.clone(),
            named,
            origin("Permuta", "", ""),
            nothing.clone(),
            nothing
        ]
    );
}

#[test]
fn the_switch_gives_the_vendors_name_to_the_items_that_had_its_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    import(
        &store,
        &record(&[
            ("FICT-O1", "869 F1", KEPT),
            ("FICT-O2", "869 F2", &[(b'e', "70")]),
            ("FICT-O3", "869 F3", &[(b'e', "Doação")]),
        ]),
        None,
    );
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "INSERT INTO vendors (id, name, active, notes) VALUES (3, 'Livraria Fictícia', 1, '');
             INSERT INTO koha_keys (kind, koha_key, local_id) VALUES (15, '7', 3);",
        )
        .unwrap();
    let name = || {
        store
            .submit(WriteCommand::Vendors(VendorCommand::NameItemSources))
            .unwrap()
            .wait()
            .unwrap()
    };
    assert_eq!(
        name(),
        WriteOutput::Vendors(VendorOutput::ItemSourcesNamed(1))
    );
    let from: Vec<_> = (origins(&store).into_iter())
        .map(|origin| origin.0)
        .collect();
    assert_eq!(
        from,
        ["Livraria Fictícia", "70", "Doação"].map(|from| Some(from.to_owned()))
    );
    assert_eq!(
        name(),
        WriteOutput::Vendors(VendorOutput::ItemSourcesNamed(0))
    );
}

/// What the library reads of `(price, replacement price, its day)` for each Item.
fn prices(store: &ElzevirStore) -> Vec<(Option<i64>, Option<i64>, Option<String>)> {
    store
        .readers()
        .read(|c| {
            c.prepare("SELECT price_cents, replacement_price_cents, replacement_price_on FROM items ORDER BY id")?
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
                .collect::<rusqlite::Result<_>>()
        })
        .unwrap()
}

#[test]
fn the_library_chooses_kohas_way_with_prices_and_days() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(dir.path());
    let today = jiff::civil::date(2027, 1, 2);
    let file =
        |barcode: &str| record(&[(barcode, "869 F1", &[(b'g', "R$ 45,90"), (b'v', "50.00")])]);
    let bring = |barcode: &str| {
        let options = ImportOptions {
            koha_prices: store.koha_prices(today).unwrap(),
            ..ImportOptions::default()
        };
        import_marc21(file(barcode).as_slice(), &store, &options).unwrap()
    };
    // From the factory: read as people write it, and no day invented.
    assert_eq!(bring("F-1").left.prices(), 0);

    let choice = ChoiceKey::KohaItemPrices;
    let row_version = store.rows().unwrap().version(choice);
    store
        .submit(WriteCommand::CirculationSettings(
            CirculationSettingsCommand::Save {
                choice: Choice(choice),
                value: ChoiceValue::Boolean(true),
                row_version,
                reason: None,
            },
        ))
        .unwrap()
        .wait()
        .unwrap();
    let previewed = store
        .readers()
        .preview_import(file("F-2").as_slice(), ImportOptions::default())
        .unwrap();
    assert_eq!(previewed.left.prices(), 1, "the review says so before");
    assert_eq!(bring("F-2").left.prices(), 1);
    assert_eq!(
        prices(&store),
        [
            (Some(4_590), Some(5_000), None),
            (None, Some(5_000), Some("2027-01-02".to_owned())),
        ]
    );
    store.shutdown().unwrap();
}
