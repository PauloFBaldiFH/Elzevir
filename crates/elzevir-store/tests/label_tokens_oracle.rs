// SPDX-License-Identifier: GPL-3.0-or-later
//! The text each part of a label prints against the text Koha prints for the token the
//! switch turns into it (docs/specs/catalog/labels.md, items 51, 60 and 70): the same
//! fictional records, exported by Koha with their Items, are imported here, their codes
//! named as Koha names them, and every Item's parts read the way a print reads them. The
//! recording comes from `tools/koha-parity/label_tokens.pl`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeMap;

use elzevir_app::catalog::CatalogCommand;
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, import_marcxml};
use elzevir_app::koha_migration::koha_token_part;
use elzevir_app::label_reading::{LabelReader, label_values};
use elzevir_domain::catalog::ItemId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const RECORDING: &str = include_str!("data/koha-label-tokens-oracle.tsv");

/// A recorded cell: `\t`, `\n` and `\\` written out.
fn cell(text: &str) -> String {
    text.replace("\\t", "\t")
        .replace("\\n", "\n")
        .replace("\\\\", "\\")
}

/// What the recording holds.
#[derive(Default)]
struct Recording {
    records: String,
    names: Vec<(CodeTable, String, String)>,
    /// Each Item's own type code, by barcode.
    types: BTreeMap<String, String>,
    /// Barcode, token, the lines Koha prints, the CSV cell.
    tokens: Vec<(String, String, Vec<String>, String)>,
}

fn recording() -> Recording {
    let mut read = Recording {
        records: String::from(r#"<collection xmlns="http://www.loc.gov/MARC21/slim">"#),
        ..Recording::default()
    };
    for line in RECORDING.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields.as_slice() {
            ["pref", "item-level_itypes", _] => {}
            ["marcxml", record] => read.records.push_str(record.trim()),
            ["item", barcode, itype] => {
                read.types.insert(cell(barcode), cell(itype));
            }
            ["name", table, code, name] => {
                let table = match *table {
                    "branch" => CodeTable::Branch,
                    "itemtype" => CodeTable::ItemType,
                    "LOC" => CodeTable::Location,
                    "CCODE" => CodeTable::Collection,
                    other => panic!("unexpected table {other}"),
                };
                read.names.push((table, cell(code), cell(name)));
            }
            ["token", barcode, token, lines, csv] => read.tokens.push((
                cell(barcode),
                cell(token),
                lines
                    .split('|')
                    .filter(|line| !line.is_empty())
                    .map(cell)
                    .collect(),
                cell(csv),
            )),
            _ => panic!("unexpected line {line}"),
        }
    }
    read.records.push_str("</collection>");
    read
}

fn name_codes(store: &ElzevirStore, names: &[(CodeTable, String, String)]) {
    store
        .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(
            names
                .iter()
                .map(|(table, code, name)| NamedCode {
                    table: *table,
                    name: name.clone(),
                    code: code.clone(),
                })
                .collect(),
        )))
        .unwrap()
        .wait()
        .unwrap();
}

/// Koha's records imported, every code named as Koha names it; the Items by barcode.
fn imported(dir: &tempfile::TempDir, read: &Recording) -> (ElzevirStore, BTreeMap<String, ItemId>) {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // Branches and types before the import; places and collections exist only after it.
    let (before, after): (Vec<_>, Vec<_>) = read
        .names
        .iter()
        .cloned()
        .partition(|(table, ..)| matches!(table, CodeTable::Branch | CodeTable::ItemType));
    name_codes(&store, &before);
    let report =
        import_marcxml(read.records.as_bytes(), &store, &ImportOptions::default()).unwrap();
    assert!(
        report.failures.is_empty() && report.item_failures.is_empty(),
        "{report:?}"
    );
    name_codes(&store, &after);
    let items = store
        .readers()
        .read(|c| {
            c.prepare("SELECT barcode, id FROM items")?
                .query_map([], |row| Ok((row.get(0)?, ItemId(row.get(1)?))))?
                .collect::<rusqlite::Result<BTreeMap<_, _>>>()
        })
        .unwrap();
    (store, items)
}

/// Koha's text without the punctuation a cataloguer ends a subfield with (` :`, ` ;`, ` /`,
/// ` =`, `,`, `.`), which Elzevir's records do not keep (section 8).
fn without_ending_punctuation(text: &str) -> &str {
    let text = text.trim_end();
    let text = text
        .strip_suffix([':', ';', '/', '=', ',', '.'])
        .unwrap_or(text);
    text.trim_end()
}

/// Why a part's text differs from Koha's token text, each a deviation of section 8.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Deviation {
    /// Koha prints the punctuation the cataloguer ended the subfield with.
    EndingPunctuation,
    /// Koha reads only the tag the token names (`260a` and not 264, `100a` and not 110,
    /// `952o` from the record, where Koha keeps no Item field) and `publicationyear` from
    /// a column Koha's MARC21 frameworks do not fill; Elzevir prints the part wherever the
    /// record holds it.
    OtherTokenOfThePart,
    /// `location` and `ccode` print the name, not the code.
    NameForCode,
    /// The Item's own type, where Koha prints the record's.
    ItemsOwnType,
}

/// How `ours` stands against Koha's text for `token` on the Item `barcode`.
fn compared(
    read: &Recording,
    koha: &BTreeMap<(String, String), String>,
    (barcode, token): (&str, &str),
    ours: &str,
) -> Result<Option<Deviation>, String> {
    let text = koha.get(&(barcode.to_owned(), token.to_owned())).unwrap();
    if ours == text {
        return Ok(None);
    }
    if !text.is_empty() && ours == without_ending_punctuation(text) {
        return Ok(Some(Deviation::EndingPunctuation));
    }
    let name_of = |table: CodeTable, code: &str| {
        read.names
            .iter()
            .find(|(each, named, _)| *each == table && named == code)
            .map(|(_, _, name)| name.clone())
    };
    match token {
        "location" if name_of(CodeTable::Location, text).as_deref() == Some(ours) => {
            return Ok(Some(Deviation::NameForCode));
        }
        "ccode" if name_of(CodeTable::Collection, text).as_deref() == Some(ours) => {
            return Ok(Some(Deviation::NameForCode));
        }
        "itemtype" | "itype"
            if name_of(CodeTable::ItemType, read.types.get(barcode).unwrap()).as_deref()
                == Some(ours) =>
        {
            return Ok(Some(Deviation::ItemsOwnType));
        }
        _ => {}
    }
    let part = koha_token_part(token);
    let other = koha.iter().any(|((each, other), text)| {
        each == barcode
            && other != token
            && koha_token_part(other) == part
            && !text.is_empty()
            && (ours == text || ours == without_ending_punctuation(text))
    });
    if text.is_empty() && other {
        return Ok(Some(Deviation::OtherTokenOfThePart));
    }
    Err(format!("{barcode} {token}: ours {ours:?}, Koha {text:?}"))
}

#[test]
fn every_part_prints_the_text_koha_prints_for_its_token() {
    let read = recording();
    let dir = tempfile::tempdir().unwrap();
    let (store, items) = imported(&dir, &read);
    assert_eq!(items.len(), 4);
    let koha: BTreeMap<(String, String), String> = read
        .tokens
        .iter()
        .map(|(barcode, token, lines, _)| ((barcode.clone(), token.clone()), lines.join(" ")))
        .collect();
    // Every token of the switch's table, on every Item.
    assert_eq!(koha.len(), 48 * 4);
    let mut differences = Vec::new();
    let mut deviations: BTreeMap<Deviation, usize> = BTreeMap::new();
    let mut same = 0;
    for (barcode, item) in &items {
        let sources = store.label_sources(&[*item]).unwrap();
        let values = label_values(sources.first().unwrap());
        for (each, token, _, _) in &read.tokens {
            if each != barcode {
                continue;
            }
            let ours = values
                .value(&koha_token_part(token).unwrap())
                .unwrap_or_default();
            match compared(&read, &koha, (barcode, token), &ours) {
                Ok(None) => same += 1,
                Ok(Some(deviation)) => *deviations.entry(deviation).or_default() += 1,
                Err(difference) => differences.push(difference),
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
    // Pinned, so that a new recording that moves a text from one kind to another shows.
    assert_eq!(same, 130, "{deviations:?}");
    assert_eq!(
        deviations,
        BTreeMap::from([
            (Deviation::EndingPunctuation, 38),
            (Deviation::OtherTokenOfThePart, 18),
            (Deviation::NameForCode, 2),
            (Deviation::ItemsOwnType, 4),
        ])
    );
}

#[test]
fn the_csv_cell_is_the_printed_text_before_its_slash_is_dropped() {
    // Koha's CSV keeps a final `/` that the PDF drops (labels.md, item 64); Elzevir's CSV
    // holds what the label prints.
    let read = recording();
    let mut kept = 0;
    for (barcode, token, lines, csv) in &read.tokens {
        let printed = lines.join(" ");
        if printed != *csv {
            assert_eq!(csv.trim_end_matches('/'), printed, "{barcode} {token}");
            kept += 1;
        }
    }
    assert_eq!(kept, 4);
}
