// SPDX-License-Identifier: GPL-3.0-or-later
//! The next automatic barcode read from the catalog (docs/specs/catalog/automatic-barcodes.md,
//! items 3 to 9): each format's candidate barcodes are read here, and the domain's rules in
//! `elzevir_domain::barcode_format` pick the next one.

use elzevir_domain::barcode::{AutoBarcode, MAX_BARCODE_TRIES};
use elzevir_domain::barcode_format::{
    AutomaticRefusal, BarcodePrefix, next_automatic_barcode, next_in_format, year_month,
};
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params, params_from_iter};

/// The barcode `format` gives a new Item on `today` whose home branch has `prefix`: the
/// next one by the format's rule, then, when an Item has that one in any case, the next
/// free one after it, at most [`MAX_BARCODE_TRIES`] tries (item 9). `Ok(None)` for
/// [`AutoBarcode::Off`].
pub(crate) fn next_free(
    connection: &Connection,
    format: AutoBarcode,
    today: Date,
    prefix: Option<&BarcodePrefix>,
) -> rusqlite::Result<Result<Option<String>, AutomaticRefusal>> {
    let candidates = candidates(connection, format, today)?;
    let first = match next_automatic_barcode(
        format,
        today,
        prefix,
        candidates.iter().map(String::as_str),
    ) {
        Ok(Some(first)) => first,
        other => return Ok(other),
    };
    let mut barcode = first;
    for _ in 0..MAX_BARCODE_TRIES {
        if !taken(connection, &barcode)? {
            return Ok(Ok(Some(barcode)));
        }
        match next_in_format(format, &barcode, prefix) {
            Some(next) => barcode = next,
            None => break,
        }
    }
    Ok(Err(AutomaticRefusal::AllTaken))
}

/// The barcodes `format`'s rule may count on `today`: a superset the domain narrows.
fn candidates(
    connection: &Connection,
    format: AutoBarcode,
    today: Date,
) -> rusqlite::Result<Vec<String>> {
    let (sql, pattern) = match format {
        AutoBarcode::Off => return Ok(Vec::new()),
        AutoBarcode::Incremental => (
            "SELECT barcode FROM items
             WHERE barcode <> '' AND barcode NOT GLOB '*[^0-9]*'
             ORDER BY length(ltrim(barcode, '0')) DESC, ltrim(barcode, '0') DESC
             LIMIT 1",
            None,
        ),
        AutoBarcode::Annual => (
            "SELECT barcode FROM items WHERE barcode LIKE ?1",
            Some(format!("{:04}-%", today.year())),
        ),
        // At least one character, then the year and month anywhere after it.
        AutoBarcode::BranchYearMonth => (
            "SELECT barcode FROM items WHERE barcode LIKE ?1",
            Some(format!("_%{}%", year_month(today))),
        ),
        AutoBarcode::Ean13 => (
            "SELECT barcode FROM items
             WHERE length(barcode) = 13 AND barcode NOT GLOB '*[^0-9]*'",
            None,
        ),
    };
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(params_from_iter(pattern.iter()), |row| row.get(0))?;
    rows.collect()
}

/// Whether an Item has `barcode`, in any case (item-batches.md, item 36).
fn taken(connection: &Connection, barcode: &str) -> rusqlite::Result<bool> {
    Ok(connection
        .query_row(
            "SELECT 1 FROM items WHERE barcode = ?1 COLLATE NOCASE LIMIT 1",
            params![barcode],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}
