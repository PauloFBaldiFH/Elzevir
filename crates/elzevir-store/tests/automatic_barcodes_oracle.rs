// SPDX-License-Identifier: GPL-3.0-or-later
//! The automatic barcode formats against Koha's, recorded on the oracle by
//! `tools/koha-parity/automatic_barcodes.pl` (docs/specs/catalog/automatic-barcodes.md,
//! item 22, part d6): the next automatic barcode of each format over sets of fictional
//! barcodes, the next barcode after a typed one, and "Add multiple copies". Elzevir gives
//! the same barcodes, except the deviations listed in the specification's section 4, which
//! each test names with Elzevir's answer.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::catalog_settings::CatalogSettingsStore;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::item_codes;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_copies::{CopiesFormat, CopiesRefusal, FreeBarcodesError, free_barcodes};
use elzevir_domain::barcode::{AutoBarcode, BarcodeRunRefusal};
use elzevir_domain::barcode_format::{BarcodePrefix, is_ean13, next_in_format};
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use jiff::civil::{Date, date};

const RECORDING: &str = include_str!("data/koha-automatic-barcodes-oracle.tsv");
const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

/// The plugin's date arguments in the recorder.
const DAY: Date = date(2026, 12, 12);
/// The recorder's fictional home branch code, Elzevir's prefix for its branch.
const BRANCH: &str = "FICB";

/// Every recorded line of `kind`, its fields after the kind.
fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    RECORDING
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| fields.collect())
        })
        .collect()
}

/// The oracle's date, which the formats' first barcode reads.
fn today() -> Date {
    let line = lines("today");
    let [fields] = line.as_slice() else {
        panic!("today lines {line:?}");
    };
    let [day] = fields.as_slice() else {
        panic!("today line {fields:?}");
    };
    day.parse().unwrap()
}

fn format(koha: &str) -> AutoBarcode {
    match koha {
        "incremental" => AutoBarcode::Incremental,
        "annual" => AutoBarcode::Annual,
        "hbyymmincr" => AutoBarcode::BranchYearMonth,
        "EAN13" => AutoBarcode::Ean13,
        other => panic!("format {other}"),
    }
}

fn prefix() -> BarcodePrefix {
    BarcodePrefix::parse(BRANCH).unwrap()
}

/// The EAN-13 check digit, as Koha's barcode plugin computes it (`calculateChecksum`).
fn checksum(ean12: &str) -> u32 {
    let sum: u32 = ean12
        .chars()
        .enumerate()
        .map(|(index, digit)| digit.to_digit(10).unwrap() * if index % 2 == 0 { 1 } else { 3 })
        .sum();
    (10 - sum % 10) % 10
}

/// What the cataloguing screen shows for the plugin's value in `format`: the branch format
/// puts the home branch code before it, and EAN-13 recomputes the check digit of the first
/// twelve digits (Koha: `cataloguing/value_builder/barcode.pl`, its script's `set_barcode`
/// and `incrementEAN13` with no offset).
fn on_screen(format: &str, value: &str) -> String {
    match format {
        "hbyymmincr" => format!("{BRANCH}{value}"),
        "EAN13" => {
            let first: String = value.chars().take(12).collect();
            let ean12 = format!("{:0>12}", first.parse::<u64>().unwrap());
            format!("{ean12}{}", checksum(&ean12))
        }
        _ => value.to_owned(),
    }
}

/// A catalog whose Items have no barcode, and a connection to set them.
fn library(dir: &tempfile::TempDir) -> (ElzevirStore, rusqlite::Connection) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let named = codes
        .branches
        .into_iter()
        .map(|code| (CodeTable::Branch, code))
        .chain(
            codes
                .item_types
                .into_iter()
                .map(|code| (CodeTable::ItemType, code)),
        );
    for (table, code) in named {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                NamedCode {
                    table,
                    name: code.clone(),
                    code,
                },
            ])))
            .unwrap()
            .wait()
            .unwrap();
    }
    import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    (store, db)
}

/// Gives the catalog's first Items `barcodes`, and the others none.
fn set_barcodes(db: &rusqlite::Connection, barcodes: &[&str]) {
    db.execute("UPDATE items SET barcode = NULL", []).unwrap();
    for (offset, barcode) in (0_i64..).zip(barcodes) {
        db.execute(
            "UPDATE items SET barcode = ?1
             WHERE id = (SELECT id FROM items ORDER BY id LIMIT 1 OFFSET ?2)",
            rusqlite::params![barcode, offset],
        )
        .unwrap();
    }
}

fn split(barcodes: &str) -> Vec<&str> {
    barcodes
        .split(' ')
        .filter(|code| !code.is_empty())
        .collect()
}

#[test]
fn the_barcode_after_a_typed_one_is_koha_s() {
    let today = today();
    let recorded = lines("next");
    assert_eq!(recorded.len(), 64);
    for line in recorded {
        let [koha_format, barcode, koha] = line[..] else {
            panic!("next line {line:?}");
        };
        // Koha's object for several copies has no branch: the prefix comes from additem.
        let ours = next_in_format(format(koha_format), barcode, today, None);
        let koha = (!koha.is_empty()).then_some(koha);
        // Deviation: in EAN-13 Koha counts on from a barcode that is not a valid EAN-13,
        // or past the last one, into barcodes that are not EAN-13 either (`99` gives
        // `1007`, `9780000000000` gives fourteen digits); Elzevir refuses to.
        if koha_format == "EAN13" && koha.is_some_and(|next| !is_ean13(next)) {
            assert_eq!(ours, None, "EAN13 after {barcode}");
            continue;
        }
        assert_eq!(ours.as_deref(), koha, "{koha_format} after {barcode}");
    }
}

/// Elzevir's answer where it deviates from what Koha's screen shows: set, Koha format.
const AUTOMATIC_DEVIATIONS: &[(&str, &str, &str)] = &[
    // Elzevir counts only barcodes made of digits; Koha reads a barcode's leading number
    // (`50A` counts 50, `2026-0007` counts 2026).
    ("letters after", "incremental", "42"),
    ("years", "incremental", "1"),
    ("last year", "incremental", "1"),
    ("year at 9999", "incremental", "1"),
    ("year with letters", "incremental", "1"),
    // ... and only annual counters made of digits (`2026-12A` counts 12 in Koha).
    ("year with letters", "annual", "2026-0008"),
];

#[test]
fn the_automatic_barcode_is_what_koha_s_screen_shows() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db) = library(&dir);
    let prefix = prefix();
    let recorded = lines("auto");
    assert_eq!(recorded.len(), 60);
    for line in recorded {
        let [set, koha_format, barcodes, koha] = line[..] else {
            panic!("auto line {line:?}");
        };
        set_barcodes(&db, &split(barcodes));
        let ours = store.next_barcodes(DAY, Some(&prefix)).unwrap();
        let ours = ours
            .iter()
            .find(|next| next.format == format(koha_format))
            .unwrap()
            .next
            .clone()
            .unwrap()
            .unwrap();
        let expected = AUTOMATIC_DEVIATIONS
            .iter()
            .find(|(name, kind, _)| *name == set && *kind == koha_format)
            .map_or_else(
                || on_screen(koha_format, koha),
                |(.., ours)| (*ours).to_owned(),
            );
        assert_eq!(ours, expected, "{set} in {koha_format} (Koha {koha})");
    }
}

#[test]
fn several_copies_get_koha_s_barcodes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, db) = library(&dir);
    let today = today();
    let scenarios = lines("copies");
    assert_eq!(scenarios.len(), 7);
    for scenario in scenarios {
        let [name, koha_format, start, count, taken] = scenario[..] else {
            panic!("copies line {scenario:?}");
        };
        set_barcodes(&db, &split(taken));
        let rule = CopiesFormat {
            format: format(koha_format),
            today,
            prefix: Some(prefix()),
        };
        let ours = free_barcodes(&store, start, count.parse().unwrap(), &rule);
        let error = lines("error").into_iter().find(|line| line[0] == name);
        let koha: Vec<&str> = lines("copy")
            .into_iter()
            .filter(|line| line[0] == name)
            .map(|line| line[1])
            .collect();
        match name {
            // Deviation: when the typed barcode is taken, Koha's next copy is still the
            // first one, so it gets no home branch code (`26120002`); Elzevir puts the
            // prefix before every copy it counts on.
            "branch start taken" => {
                assert_eq!(koha, ["26120002", "FICB26120003"]);
                assert_eq!(ours.unwrap().barcodes, ["FICB26120002", "FICB26120003"]);
            }
            // Deviation: Koha counts on from a barcode that is not a valid EAN-13 into a
            // fourteen-digit one; Elzevir refuses it as it refuses a barcode without a
            // number.
            "ean invalid" => {
                assert_eq!(koha, ["9780000000000", "97800000000019"]);
                assert_eq!(
                    ours,
                    Err(FreeBarcodesError::Refused(CopiesRefusal::Run(
                        BarcodeRunRefusal::NoNumber
                    )))
                );
            }
            _ if error.is_some() => {
                assert_eq!(error.unwrap()[1], "no_next_barcode", "{name}");
                assert_eq!(
                    ours,
                    Err(FreeBarcodesError::Refused(CopiesRefusal::Run(
                        BarcodeRunRefusal::NoNumber
                    ))),
                    "{name}"
                );
            }
            _ => assert_eq!(ours.unwrap().barcodes, koha, "{name}"),
        }
    }
}
