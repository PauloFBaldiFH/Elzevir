// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving order lines into an invoice (docs/specs/acquisitions/receiving.md, items 11
//! to 15).
//!
//! The rules are pure: which lines wait and whether a receipt splits one in
//! [`elzevir_domain::acquisitions::receipt`], the prices in
//! [`elzevir_domain::acquisitions::receiving_price`]. The writer reads the line, its
//! basket, its vendor, the invoice and the fund in the command's transaction, and
//! receives the line in full or splits it (Koha: `ModReceiveOrder`).

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::totals::PriceRounding;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::invoices::InvoiceId;
use crate::order_lines::LineId;

/// Most characters of a line's internal note (orders.md, item 10).
pub const MAX_RECEIPT_NOTE: usize = elzevir_domain::acquisitions::order_line::MAX_LINE_NOTE;

/// The unit price staff confirm on receiving (item 13).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReceiptPrice {
    /// A price in the library's active currency, as typed.
    Local(Amount),
    /// A price as the invoice shows it in another currency of the registry; the writer
    /// converts it at the currency's rate, to the cent (Koha: `orderreceive.tt`,
    /// `_update_unitprice`).
    Foreign {
        /// The price on the invoice.
        amount: Amount,
        /// Its currency.
        currency: CurrencyCode,
    },
}

/// A receipt as staff filled it in (item 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineReceipt {
    /// The line received.
    pub line: LineId,
    /// The line's version the person read.
    pub line_version: i64,
    /// The invoice it is received into.
    pub invoice: InvoiceId,
    /// The invoice's version the person read: a receipt into an invoice closed since
    /// is refused as stale (section 2, case 8).
    pub invoice_version: i64,
    /// The copies received.
    pub copies: u16,
    /// The day received.
    pub received_on: Date,
    /// The fund that pays for the copies received; the line's own when it is the same.
    pub fund: FundId,
    /// The unit price.
    pub price: ReceiptPrice,
    /// The tax rate on receiving (Koha: `tax_rate_on_receiving`).
    pub tax_rate: TaxRate,
    /// The replacement price (Koha: `replacementprice`).
    pub replacement: Amount,
    /// The line's internal note, at most [`MAX_RECEIPT_NOTE`] characters (Koha:
    /// `order_internalnote`).
    pub note: String,
    /// The library's rounding (Koha: `OrderPriceRounding`).
    pub rounding: PriceRounding,
}

/// What a receipt did (item 12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Received {
    /// The line received, at this version.
    pub line: (LineId, i64),
    /// The line split from it that holds the copies received, when the receipt split
    /// the line.
    pub split: Option<LineId>,
}
