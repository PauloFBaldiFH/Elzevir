// SPDX-License-Identifier: GPL-3.0-or-later
//! Industrial 2 of 5 and COOP 2 of 5 (docs/specs/catalog/labels.md, item 73): digits only,
//! each five elements of which two are wide, a wide element three modules and a narrow one
//! one module.

use super::{Symbol, SymbolRefusal};

/// A wide element, in modules.
const WIDE: u8 = 3;
/// A narrow element, in modules.
const NARROW: u8 = 1;

/// Industrial 2 of 5's start, `1` a wide bar.
const INDUSTRIAL_START: &[u8] = b"110";
/// Industrial 2 of 5's stop.
const INDUSTRIAL_STOP: &[u8] = b"101";
/// Industrial 2 of 5's five bars of each digit.
const INDUSTRIAL: [&[u8; 5]; 10] = [
    b"00110", b"10001", b"01001", b"11000", b"00101", b"10100", b"01100", b"00011", b"10010",
    b"01010",
];

/// COOP 2 of 5's start, bar, space and bar, `1` a wide element.
const COOP_START: &[u8] = b"101";
/// COOP 2 of 5's stop.
const COOP_STOP: &[u8] = b"011";
/// COOP 2 of 5's five elements of each digit, bar first and alternating.
const COOP: [&[u8; 5]; 10] = [
    b"11000", b"00011", b"00101", b"00110", b"01001", b"01010", b"01100", b"10001", b"10010",
    b"10100",
];

/// The width of an element written `1` (wide) or `0` (narrow).
fn width(element: u8) -> u8 {
    if element == b'1' { WIDE } else { NARROW }
}

/// `data` as the digits 0 to 9, refused at the first character that is not a digit.
fn digits(data: &str) -> Result<Vec<usize>, SymbolRefusal> {
    data.chars()
        .map(|character| {
            character
                .to_digit(10)
                .and_then(|digit| usize::try_from(digit).ok())
                .ok_or(SymbolRefusal::TwoOfFiveCharacter { character })
        })
        .collect()
}

/// `data` in Industrial 2 of 5: only the bars carry the data, each followed by one narrow
/// space but the last.
///
/// Koha: `GD::Barcode::Industrial2of5::barcode`.
pub(super) fn industrial(data: &str) -> Result<Symbol, SymbolRefusal> {
    let digits = digits(data)?;
    let bars = INDUSTRIAL_START
        .iter()
        .chain(
            digits
                .iter()
                .filter_map(|digit| INDUSTRIAL.get(*digit))
                .flat_map(|pattern| pattern.iter()),
        )
        .chain(INDUSTRIAL_STOP);
    let mut widths: Vec<u8> = bars.flat_map(|bar| [width(*bar), NARROW]).collect();
    widths.pop();
    Ok(Symbol {
        widths,
        text: data.to_owned(),
    })
}

/// `data` in COOP 2 of 5: bars and spaces alternate within a character, with one narrow
/// space before each digit and before the stop.
///
/// Koha: `GD::Barcode::COOP2of5::barcode`.
pub(super) fn coop(data: &str) -> Result<Symbol, SymbolRefusal> {
    let digits = digits(data)?;
    let mut widths: Vec<u8> = COOP_START.iter().map(|element| width(*element)).collect();
    for pattern in digits.iter().filter_map(|digit| COOP.get(*digit)) {
        widths.push(NARROW);
        widths.extend(pattern.iter().map(|element| width(*element)));
    }
    widths.push(NARROW);
    widths.extend(COOP_STOP.iter().map(|element| width(*element)));
    Ok(Symbol {
        widths,
        text: data.to_owned(),
    })
}
