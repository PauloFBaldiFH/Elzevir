// SPDX-License-Identifier: GPL-3.0-or-later
//! The barcodes of several new copies against Koha's, recorded on the oracle by
//! `tools/koha-parity/item_batch_copies.pl` (docs/specs/catalog/item-batches.md, items 35
//! to 37, part c): `C4::Barcodes::next_value` for a set of barcodes, Perl's `++` on copy
//! numbers, and the "Add multiple copies" loop of `additem.pl` over fictional Items with
//! barcodes already taken. Elzevir counts the same barcodes and copy numbers and gives
//! the same copies' barcodes.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_copies::{CopiesFormat, CopiesRefusal, FreeBarcodesError, free_barcodes};
use elzevir_domain::barcode::{AutoBarcode, BarcodeRunRefusal, next_barcode};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const RECORDING: &str = include_str!("data/koha-item-batch-copies-oracle.tsv");

/// One run of "Add multiple copies".
#[derive(Default)]
struct Copies {
    name: String,
    start: String,
    count: usize,
    taken: Vec<String>,
    /// Each copy Koha stored: barcode and copy number.
    stored: Vec<(String, String)>,
    /// Koha's error, when it stored none.
    error: Option<String>,
}

/// Every recorded line's fields, without the kind.
fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    RECORDING
        .lines()
        .filter_map(|line| {
            let (first, rest) = line.split_once('\t')?;
            (first == kind).then(|| rest.split('\t').collect())
        })
        .collect()
}

fn runs() -> Vec<Copies> {
    let mut runs: Vec<Copies> = Vec::new();
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let field = |at: usize| fields.get(at).copied().unwrap_or_default().to_owned();
        match fields.first().copied() {
            Some("copies") => runs.push(Copies {
                name: field(1),
                start: field(2),
                count: field(3).parse().unwrap(),
                taken: field(4).split_whitespace().map(str::to_owned).collect(),
                ..Copies::default()
            }),
            Some("copy") => {
                let run = runs.last_mut().unwrap();
                assert_eq!(run.name, field(1));
                run.stored.push((field(2), field(3)));
            }
            Some("error") => {
                let run = runs.last_mut().unwrap();
                assert_eq!(run.name, field(1));
                run.error = Some(field(2));
            }
            _ => {}
        }
    }
    runs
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

/// A store with one fictional record holding every barcode the recorder took before its
/// runs, in the case it stored them.
fn library(dir: &tempfile::TempDir, taken: &[String]) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    for (table, code) in [(CodeTable::Branch, "FICA"), (CodeTable::ItemType, "FICL")] {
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
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: b"9670001".to_vec(),
        },
        data(*b"245", &[(b'a', "Registro ficticio (copias)")]),
        data(*b"999", &[(b'c', "9670001")]),
    ];
    for barcode in taken {
        fields.push(data(
            *b"952",
            &[
                (b'a', "FICA"),
                (b'b', "FICA"),
                (b'p', barcode),
                (b'y', "FICL"),
            ],
        ));
    }
    let mut marc = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut marc)
    .unwrap();
    let report = import_marc21(marc.as_slice(), &store, &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty() && report.item_failures.is_empty());
    store
}

/// A copy number of digits counted on as the grid's "+N rows" counts it
/// (`nextInventory` in `elzevir-catalog.js`): the number plus one, keeping its width.
fn counted_on(copy: &str) -> String {
    let number: u128 = copy.parse().unwrap();
    format!("{:0width$}", number + 1, width = copy.len())
}

#[test]
fn the_next_barcode_and_copy_number_are_koha_s() {
    assert_eq!(lines("pref"), [["autoBarcode", "incremental"]]);
    let next = lines("next");
    assert_eq!(next.len(), 30, "both formats, fifteen barcodes");
    for line in next {
        let [format, barcode, koha] = line[..] else {
            panic!("next line: {line:?}");
        };
        let ours = next_barcode(barcode).unwrap_or_default();
        assert_eq!(ours, koha, "{format}: after {barcode}");
    }
    for line in lines("copynumber") {
        let [copy, koha] = line[..] else {
            panic!("copynumber line: {line:?}");
        };
        assert_eq!(counted_on(copy), koha, "after {copy}");
    }
}

/// The format the oracle's copy used (its recorded `autoBarcode` is `incremental`).
fn incremental() -> CopiesFormat {
    CopiesFormat {
        format: AutoBarcode::Incremental,
        today: jiff::civil::date(2026, 12, 12),
        prefix: None,
    }
}

#[test]
fn several_copies_get_koha_s_barcodes() {
    let runs = runs();
    assert_eq!(runs.len(), 6);
    let taken: Vec<String> = runs.iter().flat_map(|run| run.taken.clone()).collect();
    let dir = tempfile::tempdir().unwrap();
    let store = library(&dir, &taken);
    for run in &runs {
        let name = &run.name;
        let ours = free_barcodes(&store, &run.start, run.count, &incremental());
        if let Some(error) = &run.error {
            assert_eq!(error, "no_next_barcode", "{name}");
            assert_eq!(
                ours,
                Err(FreeBarcodesError::Refused(CopiesRefusal::Run(
                    BarcodeRunRefusal::NoNumber
                ))),
                "{name}"
            );
            continue;
        }
        let ours = ours.unwrap();
        let koha: Vec<&str> = run
            .stored
            .iter()
            .map(|(barcode, _)| barcode.as_str())
            .collect();
        assert_eq!(ours.barcodes, koha, "{name}");
        // What Elzevir says it passed over is what Koha passed over: the taken barcodes
        // from the start to Koha's last copy.
        let mut tried = vec![run.start.clone()];
        while tried.last().map(String::as_str) != koha.last().copied() {
            let next = next_barcode(tried.last().unwrap()).unwrap();
            tried.push(next);
        }
        let passed_over = tried
            .iter()
            .filter(|barcode| {
                run.taken
                    .iter()
                    .any(|taken| taken.eq_ignore_ascii_case(barcode))
            })
            .count();
        assert_eq!(tried.len(), koha.len() + passed_over, "{name}");
        assert_eq!(ours.skipped, passed_over, "{name}");
        // The copy numbers count on as the grid counts them.
        let copies: Vec<&str> = run.stored.iter().map(|(_, copy)| copy.as_str()).collect();
        if let Some(first) = copies.first().filter(|copy| !copy.is_empty()) {
            let mut expected = vec![(*first).to_owned()];
            while expected.len() < copies.len() {
                let next = counted_on(expected.last().unwrap());
                expected.push(next);
            }
            assert_eq!(copies, expected, "{name}");
        }
    }
}
