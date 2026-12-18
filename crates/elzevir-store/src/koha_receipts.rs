// SPDX-License-Identifier: GPL-3.0-or-later
//! The receipts of Koha's order lines written by the switch
//! (docs/specs/acquisitions/receiving.md, item 21): each line's parent, day, invoice, tax on
//! receiving and invoice price, kept in `order_line_receipts` beside the received count,
//! status and prices that the order lines switch already wrote on the line.

use std::collections::BTreeMap;

use elzevir_app::commands::WriteRefusal;
use elzevir_app::invoices::{InvoiceOutput, ReceiptsSwitched};
use elzevir_app::koha_migration::KohaReceipt;
use elzevir_app::koha_verify::FoundReceipt;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::rate::TaxRate;
use rusqlite::{Connection, OptionalExtension, params};

use crate::koha_invoices::INVOICE_KEY;
use crate::koha_order_lines::LINE_KEY;
use crate::{CommandFailed, StoreError};

type Written<T> = Result<T, CommandFailed<WriteRefusal>>;

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The order line the switch brought as Koha's `ordernumber`, if it is still there.
fn line(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT l.id FROM koha_keys k JOIN order_lines l ON l.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![LINE_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The invoice the switch brought as Koha's `invoiceid`, if it is still there.
fn invoice(connection: &Connection, koha_id: u64) -> Written<Option<i64>> {
    connection
        .query_row(
            "SELECT i.id FROM koha_keys k JOIN invoices i ON i.id = k.local_id
             WHERE k.kind = ?1 AND k.koha_key = ?2",
            params![INVOICE_KEY, koha_id.to_string()],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// The currency a Koha name became in the currency switch.
fn currency(connection: &Connection, koha_name: &str) -> Written<Option<String>> {
    connection
        .query_row(
            "SELECT code FROM koha_currencies WHERE koha_name = ?1",
            [koha_name],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)
}

/// Writes each receipt whose line came and has none yet (item 21).
pub(crate) fn migrate(connection: &Connection, receipts: &[KohaReceipt]) -> Written<InvoiceOutput> {
    let mut switched = ReceiptsSwitched::default();
    for receipt in receipts {
        let Some(id) = line(connection, receipt.line)? else {
            switched.line_missing += 1;
            continue;
        };
        let written: bool = connection
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM order_line_receipts WHERE line_id = ?1)",
                [id],
                |row| row.get(0),
            )
            .map_err(storage)?;
        if written {
            switched.again += 1;
            continue;
        }
        let parent = match receipt.parent {
            Some(koha_parent) => {
                let found = line(connection, koha_parent)?;
                switched.parent_missing += usize::from(found.is_none());
                found
            }
            None => None,
        };
        let invoice = match receipt.invoice {
            Some(koha_invoice) => {
                let found = invoice(connection, koha_invoice)?;
                switched.invoice_missing += usize::from(found.is_none());
                found
            }
            None => None,
        };
        let currency = match receipt.invoice_currency.as_deref() {
            Some(koha_name) => {
                let found = currency(connection, koha_name)?;
                switched.currency_missing += usize::from(found.is_none());
                found
            }
            None => None,
        };
        // The day comes only with its invoice, as every receipt keeps them.
        let received_on = invoice.and(receipt.received_on);
        connection
            .execute(
                "INSERT INTO order_line_receipts (line_id, parent_id, received_on, invoice_id,
                     tax_rate, tax_value, invoice_price, invoice_currency)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    parent,
                    received_on.map(|day| day.to_string()),
                    invoice,
                    receipt.tax_rate.map(TaxRate::ten_thousandths),
                    receipt.tax_value.map(Amount::millionths),
                    receipt.invoice_price.map(Amount::millionths),
                    currency,
                ],
            )
            .map_err(storage)?;
        switched.added += 1;
    }
    Ok(InvoiceOutput::ReceiptsSwitched(switched))
}

/// Each order line the switch brought, by Koha's `ordernumber`, with its receipt columns
/// when it has a receipt, for `verify-koha` (item 21).
pub(crate) fn koha_receipts(
    connection: &Connection,
) -> Result<BTreeMap<String, Option<FoundReceipt>>, StoreError> {
    let mut statement = connection.prepare(
        "SELECT k.koha_key, r.line_id IS NOT NULL,
             (SELECT p.koha_key FROM koha_keys p WHERE p.kind = ?1 AND p.local_id = r.parent_id),
             r.received_on,
             (SELECT i.koha_key FROM koha_keys i WHERE i.kind = ?2 AND i.local_id = r.invoice_id),
             r.tax_rate, r.tax_value, r.invoice_price, r.invoice_currency
         FROM koha_keys k JOIN order_lines l ON l.id = k.local_id
         LEFT JOIN order_line_receipts r ON r.line_id = l.id
         WHERE k.kind = ?1",
    )?;
    let rows = statement
        .query_map(params![LINE_KEY, INVOICE_KEY], |row| {
            let koha_key: String = row.get(0)?;
            if !row.get::<_, bool>(1)? {
                return Ok((koha_key, None));
            }
            let amount = |index: usize| -> rusqlite::Result<Option<Amount>> {
                row.get::<_, Option<i64>>(index)?
                    .map(|millionths| {
                        Amount::from_millionths(millionths)
                            .map_err(|error| conversion(index, &error))
                    })
                    .transpose()
            };
            let received_on = row
                .get::<_, Option<String>>(3)?
                .map(|text| {
                    text.parse()
                        .map_err(|error: jiff::Error| conversion(3, &error))
                })
                .transpose()?;
            let tax_rate = row
                .get::<_, Option<i64>>(5)?
                .map(|rate| {
                    TaxRate::from_ten_thousandths(rate).map_err(|error| conversion(5, &error))
                })
                .transpose()?;
            Ok((
                koha_key,
                Some(FoundReceipt {
                    parent: row.get(2)?,
                    received_on,
                    invoice: row.get(4)?,
                    tax_rate,
                    tax_value: amount(6)?,
                    invoice_price: amount(7)?,
                    invoice_currency: row.get(8)?,
                }),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

/// A column that does not read back as what was written.
fn conversion(index: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        index,
        rusqlite::types::Type::Text,
        error.to_string().into(),
    )
}
