// SPDX-License-Identifier: GPL-3.0-or-later
//! The receipt columns of Koha's order lines (`aqorders`) for the switch
//! (docs/specs/acquisitions/receiving.md, item 21): the day, invoice, parent line, tax on
//! receiving and invoice price of each line, which the order lines switch (orders.md,
//! item 27) leaves to this step. The received count, status, fund and prices are the
//! line's own and come with it.

use std::collections::BTreeMap;

use elzevir_domain::acquisitions::amount::{Amount, DecimalMark, parse_scaled};
use elzevir_domain::acquisitions::rate::{MAX_TAX_RATE, TaxRate};
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::super::dump::{Row, Table};
use super::super::{KohaPlan, date, number, text};

/// Most receipts in one write command.
pub const RECEIPTS_PER_COMMAND: usize = 500;

/// Places of Koha's rates (`decimal(6,4)`, a fraction of one).
const RATE_PLACES: u32 = 4;

/// The receipt columns of a row of `aqorders`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KohaReceiptRow {
    /// `ordernumber`, the line.
    pub line: u64,
    /// `parent_ordernumber` when it names another line.
    pub parent: Option<u64>,
    /// `datereceived`.
    pub received_on: Option<Date>,
    /// `invoiceid`.
    pub invoice: Option<u64>,
    /// `tax_rate_on_receiving`, as Koha wrote it.
    pub tax_rate: Option<String>,
    /// `tax_value_on_receiving`, as Koha wrote it.
    pub tax_value: Option<String>,
    /// `invoice_unitprice`, as Koha wrote it.
    pub invoice_price: Option<String>,
    /// `invoice_currency`, a Koha currency name.
    pub invoice_currency: Option<String>,
}

/// A line's receipt, ready for the writer: Koha's numbers stay at the edge, and the writer
/// finds the line, its parent and the invoice by the keys the switch kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KohaReceipt {
    /// Koha's `ordernumber` of the line.
    pub line: u64,
    /// Koha's `ordernumber` of the line it was split from.
    pub parent: Option<u64>,
    /// The day received, kept only with its invoice.
    pub received_on: Option<Date>,
    /// Koha's `invoiceid`, kept only with its day.
    pub invoice: Option<u64>,
    /// The tax rate on receiving.
    pub tax_rate: Option<TaxRate>,
    /// The tax value on receiving.
    pub tax_value: Option<Amount>,
    /// The invoice price.
    pub invoice_price: Option<Amount>,
    /// The Koha name of the invoice price's currency.
    pub invoice_currency: Option<String>,
}

/// What reading the receipts fitted, for the report (item 21).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReceiptsRead {
    /// Lines received with a day and no invoice, or an invoice and no day, kept without
    /// either, by Koha number.
    pub without_invoice: Vec<u64>,
    /// Tax rates, tax values and invoice prices negative, out of range or unreadable,
    /// which come as none.
    pub values_dropped: usize,
}

/// Reads the receipt columns of `aqorders` into `receipts`, for the lines that have any.
pub(super) fn read(tables: &BTreeMap<Table, Vec<Row>>, receipts: &mut Vec<KohaReceiptRow>) {
    let rows = tables
        .get(&Table::OrderLines)
        .map_or(&[][..], Vec::as_slice);
    *receipts = rows
        .iter()
        .filter_map(|row| {
            let line = number(text(row, "ordernumber").as_deref())?;
            let receipt = KohaReceiptRow {
                line,
                // Koha names a line its own parent until it is split.
                parent: number(text(row, "parent_ordernumber").as_deref())
                    .filter(|parent| *parent != line),
                received_on: date(text(row, "datereceived").as_deref()),
                invoice: number(text(row, "invoiceid").as_deref()),
                tax_rate: text(row, "tax_rate_on_receiving"),
                tax_value: text(row, "tax_value_on_receiving"),
                invoice_price: text(row, "invoice_unitprice"),
                invoice_currency: text(row, "invoice_currency"),
            };
            let empty = KohaReceiptRow {
                line,
                ..KohaReceiptRow::default()
            };
            (receipt != empty).then_some(receipt)
        })
        .collect();
    receipts.sort_by_key(|row| row.line);
}

/// A non-negative decimal with `places` places up to `max`, counting one that is not in
/// `dropped`.
fn scaled(text: Option<&str>, places: u32, max: i64, dropped: &mut usize) -> Option<i64> {
    let text = text?;
    let value = parse_scaled(text, places, DecimalMark::Point, max).ok();
    *dropped += usize::from(value.is_none());
    value
}

impl KohaPlan {
    /// The receipts of the lines, fitted (item 21).
    #[must_use]
    pub fn receipts_batch(&self) -> (Vec<KohaReceipt>, ReceiptsRead) {
        let mut read = ReceiptsRead::default();
        let mut receipts = Vec::new();
        for row in &self.invoices.receipts {
            let dropped = &mut read.values_dropped;
            let amount = |text: Option<&str>, dropped: &mut usize| {
                scaled(text, 6, i64::MAX, dropped)
                    .and_then(|millionths| Amount::from_millionths(millionths).ok())
            };
            let tax_rate = scaled(row.tax_rate.as_deref(), RATE_PLACES, MAX_TAX_RATE, dropped)
                .and_then(|rate| TaxRate::from_ten_thousandths(rate).ok());
            let tax_value = amount(row.tax_value.as_deref(), dropped);
            let invoice_price = amount(row.invoice_price.as_deref(), dropped);
            // The Elzevir keeps a receipt's day and invoice together.
            let (received_on, invoice) = match (row.received_on, row.invoice) {
                (Some(day), Some(invoice)) => (Some(day), Some(invoice)),
                (None, None) => (None, None),
                _ => {
                    read.without_invoice.push(row.line);
                    (None, None)
                }
            };
            receipts.push(KohaReceipt {
                line: row.line,
                parent: row.parent,
                received_on,
                invoice,
                tax_rate,
                tax_value,
                invoice_price,
                invoice_currency: row.invoice_currency.clone(),
            });
        }
        (receipts, read)
    }
}
