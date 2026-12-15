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
    // Koha's digit (Algorithm::CheckDigits siret on the oracle), which is Luhn's.
    let cases = [
        ("12345", '5'),
        ("55555", '7'),
        ("0000123", '0'),
        ("4444", '6'),
        ("999", '3'),
        ("1234567", '4'),
        ("7777777", '9'),
        ("00123456", '6'),
        // The module's own example, a SIRET number.
        ("7328293200007", '4'),
    ];
    for (data, check) in cases {
        assert_eq!(koha_mod10_check(data), check, "{data}");
        let symbol = Symbology::Code39Mod10.encode(data).unwrap();
        assert_eq!(symbol.text, format!("{data}{check}"));
    }
    // Spaces are kept in the data and skipped in the sum.
    assert_eq!(
        Symbology::Code39Mod10.encode("44 44").unwrap().text,
        "44 446"
    );
    assert_eq!(
        Symbology::Code39Mod10.encode("LV01"),
        Err(SymbolRefusal::Mod10Character { character: 'L' })
    );
}

/// The symbol as `GD::Barcode` writes its pattern: one character a module, `1` a bar.
fn gd_pattern(symbol: &Symbol) -> String {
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
fn industrial_2_of_5_draws_gd_barcodes_pattern() {
    // Patterns written by Koha's `GD::Barcode::Industrial2of5->new($data)->barcode`.
    for (data, pattern) in [
        ("0", "111011101010101110111010111010111"),
        ("7", "111011101010101011101110111010111"),
        (
            "0123456789",
            "1110111010101011101110101110101010111010111010101110111011101010101010111010111011\
             10101110101010111011101010101010111011101110101011101010111010111010111010111",
        ),
    ] {
        let symbol = Symbology::Industrial2Of5.encode(data).unwrap();
        assert_eq!(gd_pattern(&symbol), pattern, "{data}");
        assert_eq!(symbol.text, data);
    }
}

#[test]
fn coop_2_of_5_draws_gd_barcodes_pattern() {
    // Patterns written by Koha's `GD::Barcode::COOP2of5->new($data)->barcode`.
    for (data, pattern) in [
        ("0", "1110111011100010101000111"),
        ("7", "1110111011101011101000111"),
        (
            "0123456789",
            "1110111011100010101010001110101110111010111000101000101110100010001010001110101110\
             101110111010001011101110101000111",
        ),
    ] {
        let symbol = Symbology::Coop2Of5.encode(data).unwrap();
        assert_eq!(gd_pattern(&symbol), pattern, "{data}");
        assert_eq!(symbol.text, data);
    }
}

#[test]
fn the_2_of_5_carry_digits_only() {
    for symbology in [Symbology::Industrial2Of5, Symbology::Coop2Of5] {
        assert_eq!(
            symbology.encode("12a4"),
            Err(SymbolRefusal::TwoOfFiveCharacter { character: 'a' })
        );
        assert_eq!(
            symbology.encode("1 2"),
            Err(SymbolRefusal::TwoOfFiveCharacter { character: ' ' })
        );
        assert_eq!(symbology.encode(""), Err(SymbolRefusal::Empty));
    }
}

#[test]
fn codes_read_back() {
    for symbology in Symbology::ALL {
        assert_eq!(Symbology::from_code(symbology.code()), Some(symbology));
    }
    assert_eq!(Symbology::from_code("COOP2OF5"), Some(Symbology::Coop2Of5));
    assert_eq!(Symbology::from_code("IATA2OF5"), None);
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
    fn the_2_of_5_widths_follow_the_digit_count(data in "[0-9]{1,30}") {
        let digits = u32::try_from(data.len()).unwrap();
        // Each digit is two wide and three narrow elements, 9 modules: in Industrial each
        // bar also has its narrow space (14), in COOP the digit has its gap (10). Start and
        // stop each have two wide elements.
        let industrial = Symbology::Industrial2Of5.encode(&data).unwrap();
        let coop = Symbology::Coop2Of5.encode(&data).unwrap();
        prop_assert_eq!(industrial.modules() - 2 * QUIET_ZONE, 14 * digits + 19);
        prop_assert_eq!(coop.modules() - 2 * QUIET_ZONE, 10 * digits + 15);
        for symbol in [&industrial, &coop] {
            prop_assert_eq!(symbol.widths.len() % 2, 1);
            prop_assert!(symbol.widths.iter().all(|width| [1, 3].contains(width)));
        }
        let wide = |symbol: &Symbol| symbol.widths.iter().map(|width| usize::from(*width == 3)).sum::<usize>();
        prop_assert_eq!(wide(&industrial), 2 * data.len() + 4);
        prop_assert_eq!(wide(&coop), 2 * data.len() + 4);
    }

    #[test]
    fn ean_13_accepts_its_own_check_digit(body in "[0-9]{12}") {
        let symbol = Symbology::Ean13.encode(&body).unwrap();
        prop_assert_eq!(Symbology::Ean13.encode(&symbol.text).unwrap(), symbol);
    }
}
