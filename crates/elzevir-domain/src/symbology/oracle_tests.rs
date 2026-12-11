// SPDX-License-Identifier: GPL-3.0-or-later
//! The symbologies held to Koha's own output (docs/specs/catalog/labels.md, item 53): the
//! recording of `tools/koha-parity/label_symbols.pl`, run on the oracle.

use super::*;

const ORACLE: &str = include_str!("../../tests/data/koha-label-symbols-oracle.tsv");

/// The recorded lines of `kind`, split at tabs. The recorder escapes backslashes, tabs and
/// newlines, and no fictional value has one.
fn oracle_lines(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE
        .lines()
        .map(|line| {
            assert!(!line.contains('\\'), "escaped cell in {line:?}");
            line.split('\t').collect::<Vec<_>>()
        })
        .filter(move |fields| fields.first() == Some(&kind))
}

/// The modules of `symbol` as GD draws them: 1 for a bar module, 0 for a space module.
fn modules(symbol: &Symbol) -> String {
    symbol
        .widths
        .iter()
        .enumerate()
        .map(|(index, width)| {
            let module = if index % 2 == 0 { "1" } else { "0" };
            module.repeat(usize::from(*width))
        })
        .collect()
}

#[test]
fn check_characters_are_koha_s() {
    let mut cases = 0;
    for fields in oracle_lines("check") {
        let [_, algorithm, data, completed] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        let symbology = match algorithm {
            "code_39" => Symbology::Code39Mod43,
            "siret" => Symbology::Code39Mod10,
            other => panic!("unknown algorithm {other}"),
        };
        let ours = symbology.encode(data).map(|symbol| symbol.text);
        match (data, completed) {
            // An Item without a barcode prints no symbol (item 40).
            ("", _) => assert_eq!(ours, Err(SymbolRefusal::Empty)),
            // Koha prints an empty symbol where Elzevir refuses (item 41).
            (_, "") => assert!(
                matches!(ours, Err(SymbolRefusal::Mod10Character { .. })),
                "{data:?}: {ours:?}"
            ),
            _ => assert_eq!(ours.as_deref(), Ok(completed), "{algorithm} {data:?}"),
        }
        cases += 1;
    }
    assert_eq!(cases, 2_070);
}

#[test]
fn code_39_bars_are_koha_s() {
    let mut cases = 0;
    for fields in oracle_lines("code39") {
        let [_, data, pattern] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        let symbol = Symbology::Code39.encode(data).unwrap();
        // GD ends with the space after the stop character, which the quiet zone covers.
        assert_eq!(modules(&symbol), pattern.trim_end_matches('0'), "{data:?}");
        cases += 1;
    }
    assert_eq!(cases, 53);
}

#[test]
fn ean_13_bars_are_koha_s() {
    let mut cases = 0;
    for fields in oracle_lines("ean13") {
        let [_, data, pattern] = fields[..] else {
            panic!("bad line {fields:?}");
        };
        let symbol = Symbology::Ean13.encode(data).unwrap();
        assert_eq!(symbol.text, data);
        // GD marks the guard bars, drawn longer, with G.
        assert_eq!(modules(&symbol), pattern.replace('G', "1"), "{data}");
        cases += 1;
    }
    assert_eq!(cases, 5);
}
