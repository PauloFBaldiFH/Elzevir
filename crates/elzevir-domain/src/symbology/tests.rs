// SPDX-License-Identifier: GPL-3.0-or-later
//! Tests of the barcode symbologies (docs/specs/catalog/labels.md, items 40 to 44).

use proptest::prelude::*;

use super::*;

/// The widths of `symbol` as a string of digits, as `python-barcode` 0.15.1 gives them.
fn digits(symbol: &Symbol) -> String {
    symbol.widths.iter().map(u8::to_string).collect()
}

#[test]
fn code_128_matches_python_barcode() {
    // Widths from python-barcode 0.15.1 (`barcode.get("code128", data).build()`), whose
    // set choice is the shortest for these values too.
    let cases = [
        (
            "PJJ123C",
            "2112143131211121331121331232212232112211321313213113212331112",
        ),
        ("000123", "2112322122222221223121311421122331112"),
        ("123456", "2112321122321311233311211321312331112"),
        (
            "LV0901",
            "2112141321313111231131412212132221221341112331112",
        ),
        ("ab~", "2112141211241214211311411412212331112"),
        (
            "1234567",
            "2112321122321311233311211141313121311321312331112",
        ),
        (
            "Elzevir 2026",
            "2112141321132211142141211122144112121421121212412122221131412212313212212131312331112",
        ),
        (
            "X1234567890Y",
            "2112143311211131411122321311233311212411122141211141313121133221122331112",
        ),
    ];
    for (data, widths) in cases {
        let symbol = Symbology::Code128.encode(data).unwrap();
        assert_eq!(digits(&symbol), widths, "{data}");
        assert_eq!(symbol.text, data);
    }
}

#[test]
fn code_128_refuses_what_is_not_printable_ascii() {
    assert_eq!(
        Symbology::Code128.encode("LIVRO-Ç1"),
        Err(SymbolRefusal::Code128Character { character: 'Ç' })
    );
    assert_eq!(
        Symbology::Code128.encode("A\tB"),
        Err(SymbolRefusal::Code128Character { character: '\t' })
    );
}

#[test]
fn ean_13_computes_or_checks_the_check_digit() {
    // Widths from python-barcode 0.15.1 (`barcode.get("ean13", data).build()`).
    let cases = [
        (
            "978014300723",
            "9780143007234",
            "11113123121112322212311141111111321132111312212214111132111",
        ),
        (
            "4006381333931",
            "4006381333931",
            "11132111123111414113121122211111141114111411311214112221111",
        ),
        (
            "590123412345",
            "5901234123457",
            "11131121123122221221411231111111222121221411113212311312111",
        ),
    ];
    for (data, text, widths) in cases {
        let symbol = Symbology::Ean13.encode(data).unwrap();
        assert_eq!(symbol.text, text);
        assert_eq!(digits(&symbol), widths, "{data}");
        assert_eq!(symbol.modules(), 95 + 2 * QUIET_ZONE);
    }
    assert_eq!(
        Symbology::Ean13.encode("9780143007235"),
        Err(SymbolRefusal::Ean13CheckDigit {
            expected: 4,
            found: 5
        })
    );
    assert_eq!(
        Symbology::Ean13.encode("97801430072"),
        Err(SymbolRefusal::Ean13Length { length: 11 })
    );
    assert_eq!(
        Symbology::Ean13.encode("97801430072X"),
        Err(SymbolRefusal::Ean13Character { character: 'X' })
    );
}

#[test]
fn code_39_carries_what_koha_carries_and_shows_it() {
    let symbol = Symbology::Code39.encode("LV-09 01").unwrap();
    assert_eq!(symbol.text, "LV-09 01");
    assert_eq!(Some(symbol.widths), code39("LV-09 01"));
    assert_eq!(
        Symbology::Code39.encode("lv0901"),
        Err(SymbolRefusal::Code39Character { character: 'l' })
    );
    assert_eq!(
        Symbology::Code39.encode("A*B"),
        Err(SymbolRefusal::Code39Character { character: '*' })
    );
    assert_eq!(Symbology::Code39.encode(""), Err(SymbolRefusal::Empty));
}

#[test]
fn code_39_modulo_43_appends_the_sum_of_values() {
    // C 12 + O 24 + D 13 + E 14 + 3 + 9 = 75, and 75 modulo 43 is 32, which is W.
    assert_eq!(
        Symbology::Code39Mod43.encode("CODE39").unwrap().text,
        "CODE39W"
    );
    // 0 + 0 + 0 + 1 + 2 + 3 = 6.
    assert_eq!(
        Symbology::Code39Mod43.encode("000123").unwrap().text,
        "0001236"
    );
    // A sum of 42 gives %, the last value.
    assert_eq!(Symbology::Code39Mod43.encode("%").unwrap().text, "%%");
    assert_eq!(
        Symbology::Code39Mod43.encode("a1"),
        Err(SymbolRefusal::Code39Character { character: 'a' })
    );
}

#[test]
fn code_39_modulo_10_keeps_koha_s_digit() {
    // Koha's digit (Algorithm::CheckDigits siret, run with Perl), then Luhn's where it
    // differs, which Koha does not give.
    let cases = [
        ("12345", '5'),
        ("55555", '7'),
        ("0000123", '0'),
        ("4444", '5'),     // Luhn: 6
        ("999", '2'),      // Luhn: 3
        ("1234567", '3'),  // Luhn: 4
        ("7777777", '8'),  // Luhn: 9
        ("00123456", '5'), // Luhn: 6
    ];
    for (data, check) in cases {
        assert_eq!(koha_mod10_check(data), check, "{data}");
        let symbol = Symbology::Code39Mod10.encode(data).unwrap();
        assert_eq!(symbol.text, format!("{data}{check}"));
    }
    // Spaces are kept in the data and skipped in the sum.
    assert_eq!(
        Symbology::Code39Mod10.encode("44 44").unwrap().text,
        "44 445"
    );
    assert_eq!(
        Symbology::Code39Mod10.encode("LV01"),
        Err(SymbolRefusal::Mod10Character { character: 'L' })
    );
}

#[test]
fn codes_read_back() {
    for symbology in Symbology::ALL {
        assert_eq!(Symbology::from_code(symbology.code()), Some(symbology));
    }
    assert_eq!(Symbology::from_code("COOP2OF5"), None);
}

/// Luhn's sum with whole division, to show Koha's digit differs from it.
fn luhn(data: &str) -> char {
    let sum: u32 = data
        .chars()
        .filter_map(|c| c.to_digit(10))
        .collect::<Vec<_>>()
        .iter()
        .rev()
        .enumerate()
        .map(|(index, digit)| {
            if index % 2 == 0 {
                (2 * digit) / 10 + (2 * digit) % 10
            } else {
                *digit
            }
        })
        .sum();
    char::from_digit((10 - sum % 10) % 10, 10).unwrap()
}

#[test]
fn koha_s_modulo_10_is_not_luhn_for_most_numbers() {
    let differ = (1..100_000u32)
        .filter(|number| {
            let data = number.to_string();
            koha_mod10_check(&data) != luhn(&data)
        })
        .count();
    // The same count as running Koha's sub over 1 to 99,999 in Perl.
    assert_eq!(differ, 71_656);
}

proptest! {
    #[test]
    fn code_128_bars_alternate_and_close_with_the_stop(data in "[ -~]{1,40}") {
        let symbol = Symbology::Code128.encode(&data).unwrap();
        // Every symbol is 11 modules, the stop 13, and the count of bars and spaces is odd
        // so the symbol starts and ends with a bar.
        let modules: u32 = symbol.widths.iter().map(|width| u32::from(*width)).sum();
        prop_assert_eq!((modules - 13) % 11, 0);
        prop_assert_eq!(symbol.widths.len() % 2, 1);
        prop_assert!(symbol.widths.iter().all(|width| (1..=4).contains(width)));
    }

    #[test]
    fn code_128_is_never_longer_than_set_b_alone(data in "[0-9A-Z]{1,30}") {
        let symbol = Symbology::Code128.encode(&data).unwrap();
        let modules: u32 = symbol.widths.iter().map(|width| u32::from(*width)).sum();
        let in_b_alone = 11 * (u32::try_from(data.len()).unwrap() + 2) + 13;
        prop_assert!(modules <= in_b_alone);
    }

    #[test]
    fn ean_13_accepts_its_own_check_digit(body in "[0-9]{12}") {
        let symbol = Symbology::Ean13.encode(&body).unwrap();
        prop_assert_eq!(Symbology::Ean13.encode(&symbol.text).unwrap(), symbol);
    }
}
