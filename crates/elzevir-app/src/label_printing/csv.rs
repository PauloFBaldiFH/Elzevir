// SPDX-License-Identifier: GPL-3.0-or-later
//! The CSV of a label print (docs/specs/catalog/labels.md, item 64), for libraries that
//! print through other software: a header row, then one row per Item in print order, one
//! column per element, and the barcode as encoded when the design prints one.

use elzevir_domain::label_design::{Arrangement, Design, LabelValues, Part, element_text};

/// What starts a cell a spreadsheet would read as a formula.
const FORMULA_STARTS: [char; 4] = ['=', '+', '-', '@'];

/// Whether `design` prints a barcode, so the CSV ends with its column.
#[must_use]
pub fn prints_barcode(design: &Design) -> bool {
    design.arrangement != Arrangement::TextOnly
}

/// One Item's row: each element's text on one line, then, when the design prints a
/// barcode, the barcode as encoded with its check character (empty when it cannot be
/// encoded; the print report says why).
#[must_use]
pub fn csv_row(design: &Design, values: &LabelValues) -> Vec<String> {
    let mut row: Vec<String> = design
        .elements
        .iter()
        .map(|element| element_text(element, |part| values.value(part)))
        .collect();
    if prints_barcode(design) {
        let data = values.value(&Part::Barcode).unwrap_or_default();
        let encoded = design
            .symbology
            .encode(data.trim())
            .map(|symbol| symbol.text)
            .unwrap_or_default();
        row.push(encoded);
    }
    row
}

/// One cell: a text a spreadsheet would read as a formula is written after a single
/// quote; a cell with a comma, a quote or a line break is quoted, its quotes doubled.
fn cell(text: &str) -> String {
    let text = if text.starts_with(FORMULA_STARTS) {
        format!("'{text}")
    } else {
        text.to_owned()
    };
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// The CSV of `header` and `rows`: UTF-8 with a byte order mark, so spreadsheets read
/// accented letters, and lines ending in CR LF (RFC 4180).
#[must_use]
pub fn csv(header: &[String], rows: &[Vec<String>]) -> String {
    let mut out = String::from('\u{feff}');
    for row in std::iter::once(header).chain(rows.iter().map(Vec::as_slice)) {
        let cells: Vec<String> = row.iter().map(|text| cell(text)).collect();
        out.push_str(&cells.join(","));
        out.push_str("\r\n");
    }
    out
}
