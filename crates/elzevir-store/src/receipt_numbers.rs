// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of the receipt of a credit, given as the credit is written
//! (docs/specs/circulation/receipts.md, section 2).

use elzevir_domain::account::CreditType;
use elzevir_domain::catalog::BranchId;
use elzevir_domain::policy::{CirculationFile, CirculationPolicy};
use elzevir_domain::receipt_number::{ReceiptNumbering, ReceiptSeries, branch_prefix};
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension as _, params};

/// Adds the column of the number to the account lines, unless it is already there.
pub(crate) fn add_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('account_lines')
                        WHERE name = 'receipt_number')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch("ALTER TABLE account_lines ADD COLUMN receipt_number TEXT")
}

/// Gives the credit just written as `line` its receipt number, when the library numbers
/// receipts and credits of its type. The writer runs one command at a time, so two credits
/// never read the same count; one that is refused later gives its number back with the rest
/// of the transaction.
///
/// Koha: `Koha::Account::Line::store`, which counts from the greatest number it finds.
pub(crate) fn give(connection: &Connection, line: i64) -> rusqlite::Result<()> {
    // The choices have no value in `elzevir.toml`, so the institution's row is all there is.
    let row = crate::policy::circulation_row(connection)?;
    let policy = CirculationPolicy::resolve(&CirculationFile::default(), &row);
    let way = policy.receipt_numbering().value;
    if way == ReceiptNumbering::Line {
        return Ok(());
    }
    let (kind, branch, at): (Option<String>, Option<i64>, String) = connection.query_row(
        "SELECT credit_type, branch_id, created_at FROM account_lines WHERE id = ?1",
        [line],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    )?;
    let numbered = kind
        .as_deref()
        .and_then(CreditType::from_code)
        .is_some_and(|kind| policy.numbered_credits().value.contains(kind));
    if !numbered {
        return Ok(());
    }
    let day = at
        .parse::<Zoned>()
        .map_err(|error| rusqlite::Error::FromSqlConversionFailure(2, Type::Text, error.into()))?
        .date();
    let prefix = match branch {
        Some(id) => Some(prefix_of(connection, BranchId(id))?),
        None => None,
    };
    let Some(series) = way.series(prefix.as_deref(), day) else {
        return Ok(());
    };
    let count = last_of(connection, &series, line)?.saturating_add(1);
    keep(connection, &series, count)?;
    connection.execute(
        "UPDATE account_lines SET receipt_number = ?2 WHERE id = ?1",
        params![line, series.number(count)],
    )?;
    Ok(())
}

fn prefix_of(connection: &Connection, branch: BranchId) -> rusqlite::Result<String> {
    let own = crate::registries::barcode_prefix(connection, branch)?;
    Ok(branch_prefix(
        own.as_ref()
            .map(elzevir_domain::barcode_format::BarcodePrefix::as_str),
        branch,
    ))
}

/// How far `series` went. The one of the whole library, when it starts, goes on from the
/// numbers the receipts had until then, which were those of their lines, so that no number
/// is on two receipts.
fn last_of(connection: &Connection, series: &ReceiptSeries, line: i64) -> rusqlite::Result<u32> {
    let last = connection
        .query_row(
            "SELECT last FROM receipt_series WHERE series = ?1",
            [series.prefix()],
            |row| row.get(0),
        )
        .optional()?;
    match last {
        Some(last) => Ok(last),
        None if series.is_continuous() => connection.query_row(
            "SELECT coalesce(max(id), 0) FROM account_lines
             WHERE credit_type IS NOT NULL AND id < ?1",
            [line],
            |row| row.get(0),
        ),
        None => Ok(0),
    }
}

/// Keeps that `series` went as far as `count`, if it had not gone further.
fn keep(connection: &Connection, series: &ReceiptSeries, count: u32) -> rusqlite::Result<()> {
    connection.execute(
        "INSERT INTO receipt_series (series, last) VALUES (?1, ?2)
         ON CONFLICT (series) DO UPDATE SET last = max(last, excluded.last)",
        params![series.prefix(), count],
    )?;
    Ok(())
}

/// Keeps the `number` Koha gave the credit `line`, made on `day`, and lets its series go on
/// from it. A number of no series Elzevir writes is kept as it is.
pub(crate) fn from_koha(
    connection: &Connection,
    line: i64,
    number: &str,
    day: Date,
) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE account_lines SET receipt_number = ?2 WHERE id = ?1",
        params![line, number],
    )?;
    let prefixes = crate::registries::barcode_prefixes(connection)?;
    let series = prefixes
        .iter()
        .filter_map(|(_, own)| ReceiptNumbering::BranchMonthly.series(Some(own.as_str()), day))
        .chain(ReceiptNumbering::Yearly.series(None, day))
        .chain(ReceiptNumbering::Continuous.series(None, day))
        .find_map(|series| Some((series.count_of(number)?, series)));
    match series {
        Some((count, series)) => keep(connection, &series, count),
        None => Ok(()),
    }
}
