// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's invoices and adjustments written by the switch
//! (docs/specs/acquisitions/receiving.md, item 21). Koha's `aqinvoices.invoiceid` and
//! `aqinvoice_adjustments.adjustment_id` stay in `koha_keys`, kinds 29 and 30, never in
//! the rows.
//!
//! The plan already fitted each invoice and adjustment to items 1 and 6; the writer adds
//! what only storage knows: the vendor and funds the earlier steps of the switch brought.

use std::collections::BTreeMap;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::invoices::{InvoiceId, InvoiceOutput, InvoiceSwitched};
use elzevir_app::koha_migration::{KohaInvoice, KohaInvoiceAdjustment};
use elzevir_app::koha_verify::{FoundAdjustment, FoundInvoice};
use elzevir_domain::acquisitions::adjustment::Adjustment;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::invoice::{Invoice, number_key};
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_vendors::VENDOR_KEY;
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError};

/// `koha_keys.kind` of a fund, as the budgets switch wrote it.
const FUND_KEY: i64 = 14;

/// `koha_keys.kind` of an invoice, by `aqinvoices.invoiceid`.
pub(crate) const INVOICE_KEY: i64 = 29;

/// `koha_keys.kind` of an invoice's adjustment, by `aqinvoice_adjustments.adjustment_id`.
pub(crate) const ADJUSTMENT_KEY: i64 = 30;

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// What a Koha key names: a row of one table.
#[derive(Clone, Copy)]
enum Brought {
    Vendor,
    Fund,
    Invoice,
    Adjustment,
}

impl Brought {
    /// The key's kind and the query that finds its row, if it is still there.
    const fn query(self) -> (i64, &'static str) {
        match self {
            Self::Vendor => (
                VENDOR_KEY,
                "SELECT t.id FROM koha_keys k JOIN vendors t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2",
            ),
            Self::Fund => (
                FUND_KEY,
                "SELECT t.id FROM koha_keys k JOIN funds t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2",
            ),
            Self::Invoice => (
                INVOICE_KEY,
                "SELECT t.id FROM koha_keys k JOIN invoices t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2",
            ),
            Self::Adjustment => (
                ADJUSTMENT_KEY,
                "SELECT t.id FROM koha_keys k JOIN invoice_adjustments t ON t.id = k.local_id
                 WHERE k.kind = ?1 AND k.koha_key = ?2",
            ),
        }
    }
}

/// The row an earlier step of the switch brought as Koha's `koha_id`, if it is still
/// there.
fn brought(connection: &Connection, what: Brought, koha_id: u64) -> Written<Option<i64>> {
    let (kind, sql) = what.query();
    connection
        .query_row(sql, params![kind, koha_id.to_string()], |row| row.get(0))
        .optional()
        .map_err(storage)
}

/// Keeps Koha's `koha_id` of `kind` for row `local_id`.
fn keep_key(connection: &Connection, kind: i64, koha_id: u64, local_id: i64) -> Written<()> {
    connection
        .execute(
            "INSERT OR REPLACE INTO koha_keys (kind, koha_key, local_id) VALUES (?1, ?2, ?3)",
            params![kind, koha_id.to_string(), local_id],
        )
        .map(drop)
        .map_err(storage)
}

/// Writes Koha's invoice `koha` with its adjustments (item 21): an invoice an earlier
/// switch brought only gains the adjustments not brought yet; an invoice whose vendor
/// did not come is left out.
pub(crate) fn migrate(connection: &Connection, koha: &KohaInvoice) -> Written<InvoiceOutput> {
    let mut switched = InvoiceSwitched::default();
    let invoice = if let Some(id) = brought(connection, Brought::Invoice, koha.koha_id)? {
        switched.again = true;
        id
    } else {
        let Some(vendor) = brought(connection, Brought::Vendor, koha.vendor)? else {
            switched.vendor_missing = true;
            return Ok(InvoiceOutput::Switched(switched));
        };
        let fund = match koha.shipping_fund {
            Some(koha_fund) => {
                let found = brought(connection, Brought::Fund, koha_fund)?;
                switched.shipping_fund_missing = found.is_none();
                found
            }
            None => None,
        };
        let header = &koha.invoice;
        connection
            .execute(
                concat!(
                    "INSERT INTO invoices (id, vendor_id, number, number_key, shipped_on,
                     billed_on, shipping, shipping_fund_id, closed_on)
                 VALUES (",
                    next_id!(invoices),
                    ", ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)"
                ),
                params![
                    vendor,
                    header.number,
                    number_key(&header.number),
                    header.shipped_on.map(|day| day.to_string()),
                    header.billed_on.map(|day| day.to_string()),
                    header.shipping.map(Amount::millionths),
                    fund,
                    koha.closed_on.map(|day| day.to_string()),
                ],
            )
            .map_err(storage)?;
        let id = connection.last_insert_rowid();
        keep_key(connection, INVOICE_KEY, koha.koha_id, id)?;
        id
    };
    for adjustment in &koha.adjustments {
        add_adjustment(connection, invoice, adjustment, &mut switched)?;
    }
    Ok(InvoiceOutput::Switched(switched))
}

/// Adds Koha's adjustment `koha` to invoice `invoice`, unless an earlier switch brought it.
fn add_adjustment(
    connection: &Connection,
    invoice: i64,
    koha: &KohaInvoiceAdjustment,
    switched: &mut InvoiceSwitched,
) -> Written<()> {
    if brought(connection, Brought::Adjustment, koha.koha_id)?.is_some() {
        return Ok(());
    }
    let fund = match koha.fund {
        Some(koha_fund) => {
            let found = brought(connection, Brought::Fund, koha_fund)?;
            switched.adjustment_funds_missing += usize::from(found.is_none());
            found
        }
        None => None,
    };
    let adjustment = &koha.adjustment;
    connection
        .execute(
            "INSERT INTO invoice_adjustments
                 (invoice_id, amount, reason, note, fund_id, encumber_while_open)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                invoice,
                adjustment.amount,
                adjustment.reason,
                adjustment.note,
                fund,
                adjustment.encumber_while_open,
            ],
        )
        .map_err(storage)?;
    keep_key(
        connection,
        ADJUSTMENT_KEY,
        koha.koha_id,
        connection.last_insert_rowid(),
    )?;
    switched.adjustments_added += 1;
    Ok(())
}

/// Adds each of Koha's reason names not on the list yet (items 7 and 21): how many.
pub(crate) fn migrate_reasons(connection: &Connection, names: &[String]) -> Written<InvoiceOutput> {
    let mut added = 0;
    for name in names {
        let Some(name) = elzevir_domain::acquisitions::adjustment::reason_name(name) else {
            continue;
        };
        added += connection
            .execute(
                "INSERT OR IGNORE INTO adjustment_reasons (name, name_key) VALUES (?1, ?2)",
                params![name, number_key(&name)],
            )
            .map_err(storage)?;
    }
    Ok(InvoiceOutput::ReasonsSwitched(added))
}

/// A day kept as text, read back.
fn day(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<jiff::civil::Date>> {
    row.get::<_, Option<String>>(index)?
        .map(|text| {
            text.parse().map_err(|error: jiff::Error| {
                rusqlite::Error::FromSqlConversionFailure(
                    index,
                    rusqlite::types::Type::Text,
                    error.into(),
                )
            })
        })
        .transpose()
}

/// An amount kept in millionths, read back.
fn amount(row: &rusqlite::Row<'_>, index: usize) -> rusqlite::Result<Option<Amount>> {
    row.get::<_, Option<i64>>(index)?
        .map(|millionths| {
            Amount::from_millionths(millionths).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    index,
                    rusqlite::types::Type::Integer,
                    error.to_string().into(),
                )
            })
        })
        .transpose()
}

impl crate::ElzevirStore {
    /// The invoices the switch brought, by Koha's `invoiceid`, for their files
    /// (purchase-documents.md, item 12).
    ///
    /// # Errors
    /// The database could not be read.
    pub fn koha_invoice_numbers(&self) -> Result<BTreeMap<String, InvoiceId>, StoreError> {
        self.readers()
            .read(|connection| {
                connection
                    .prepare(
                        "SELECT k.koha_key, i.id
                         FROM koha_keys k JOIN invoices i ON i.id = k.local_id
                         WHERE k.kind = ?1",
                    )?
                    .query_map([INVOICE_KEY], |row| {
                        Ok((row.get(0)?, InvoiceId(row.get(1)?)))
                    })?
                    .collect::<rusqlite::Result<_>>()
            })
            .map_err(StoreError::from)
    }
}

/// The invoices the switch brought, by Koha's `invoiceid`, for `verify-koha` (item 21).
pub(crate) fn koha_invoices(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundInvoice>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, i.number, i.shipped_on, i.billed_on, i.shipping, i.closed_on,
             (SELECT v.koha_key FROM koha_keys v WHERE v.kind = ?2 AND v.local_id = i.vendor_id),
             (SELECT f.koha_key FROM koha_keys f
                  WHERE f.kind = ?3 AND f.local_id = i.shipping_fund_id)
         FROM koha_keys k JOIN invoices i ON i.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![INVOICE_KEY, VENDOR_KEY, FUND_KEY], |row| {
            Ok((
                row.get::<_, String>(0)?,
                FoundInvoice {
                    vendor: row.get(6)?,
                    invoice: Invoice {
                        number: row.get(1)?,
                        shipped_on: day(row, 2)?,
                        billed_on: day(row, 3)?,
                        shipping: amount(row, 4)?,
                    },
                    closed_on: day(row, 5)?,
                    shipping_fund: row.get(7)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// The adjustments the switch brought, by Koha's `adjustment_id`, for `verify-koha`.
pub(crate) fn koha_adjustments(
    connection: &Connection,
) -> Result<BTreeMap<String, FoundAdjustment>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, a.amount, a.reason, a.note, a.encumber_while_open,
             (SELECT i.koha_key FROM koha_keys i WHERE i.kind = ?2 AND i.local_id = a.invoice_id),
             (SELECT f.koha_key FROM koha_keys f WHERE f.kind = ?3 AND f.local_id = a.fund_id)
         FROM koha_keys k JOIN invoice_adjustments a ON a.id = k.local_id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![ADJUSTMENT_KEY, INVOICE_KEY, FUND_KEY], |row| {
            Ok((
                row.get::<_, String>(0)?,
                FoundAdjustment {
                    invoice: row.get(5)?,
                    adjustment: Adjustment {
                        amount: row.get(1)?,
                        reason: row.get(2)?,
                        note: row.get(3)?,
                        encumber_while_open: row.get(4)?,
                    },
                    fund: row.get(6)?,
                },
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}
