// SPDX-License-Identifier: GPL-3.0-or-later
//! The next automatic barcode read from the catalog (docs/specs/catalog/automatic-barcodes.md,
//! items 3 to 9): each format's candidate barcodes are read here, and the domain's rules in
//! `elzevir_domain::barcode_format` pick the next one.

use std::collections::HashSet;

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
    AutomaticRun::new(format, today).next(connection, prefix)
}

/// The automatic barcodes of one save, given one after another before any is written
/// (item 8): each counts on from those given before it, and none is a barcode the save
/// itself types.
pub(crate) struct AutomaticRun {
    format: AutoBarcode,
    today: Date,
    /// The barcodes this run gave, which the catalog does not have yet.
    given: Vec<String>,
    /// The barcodes this save gives or types, lowercased.
    reserved: HashSet<String>,
}

impl AutomaticRun {
    /// A run of `format` on `today`.
    pub(crate) fn new(format: AutoBarcode, today: Date) -> Self {
        Self {
            format,
            today,
            given: Vec::new(),
            reserved: HashSet::new(),
        }
    }

    /// Keeps `barcode`, typed in the same save, from being given.
    pub(crate) fn reserve(&mut self, barcode: &str) {
        self.reserved.insert(barcode.to_lowercase());
    }

    /// The next barcode for an Item whose home branch has `prefix`, kept as given.
    pub(crate) fn next(
        &mut self,
        connection: &Connection,
        prefix: Option<&BarcodePrefix>,
    ) -> rusqlite::Result<Result<Option<String>, AutomaticRefusal>> {
        let mut candidates = candidates(connection, self.format, self.today)?;
        candidates.extend(self.given.iter().cloned());
        let first = match next_automatic_barcode(
            self.format,
            self.today,
            prefix,
            candidates.iter().map(String::as_str),
        ) {
            Ok(Some(first)) => first,
            other => return Ok(other),
        };
        let mut barcode = first;
        for _ in 0..MAX_BARCODE_TRIES {
            if !self.reserved.contains(&barcode.to_lowercase()) && !taken(connection, &barcode)? {
                self.reserve(&barcode);
                self.given.push(barcode.clone());
                return Ok(Ok(Some(barcode)));
            }
            match next_in_format(self.format, &barcode, self.today, prefix) {
                Some(next) => barcode = next,
                None => break,
            }
        }
        Ok(Err(AutomaticRefusal::AllTaken))
    }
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
