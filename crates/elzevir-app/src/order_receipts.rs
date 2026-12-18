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
use elzevir_domain::acquisitions::basket_totals::{BasketTotals, LineSum, basket_totals};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::order_price::Taxed;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::totals::PriceRounding;
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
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

/// A line received on an invoice, as the invoice's page lists it (invoices item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceLine {
    /// The line.
    pub line: LineId,
    /// The line it was split from, when a receipt split one (item 12).
    pub parent: Option<LineId>,
    /// Its basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The record bought; `None` once the record was deleted.
    pub instance: Option<InstanceId>,
    /// The record's title, or the deleted record's.
    pub title: String,
    /// The fund that paid.
    pub fund: FundId,
    /// The fund's code.
    pub fund_code: String,
    /// The line's copies: the copies received, or 1 on a standing line (item 15).
    pub quantity: i64,
    /// The copies received.
    pub received: i64,
    /// The day received.
    pub received_on: Date,
    /// The estimated cost of one copy, with and without tax.
    pub estimated: Taxed,
    /// The unit price on receiving, with and without tax.
    pub unit: Taxed,
    /// The tax rate on receiving.
    pub tax_rate: TaxRate,
    /// The tax on receiving, for the whole line.
    pub tax_value: Amount,
    /// The price as the invoice shows it, with its currency, when it was typed in
    /// another currency (item 13).
    pub invoice_price: Option<(Amount, CurrencyCode)>,
}

impl InvoiceLine {
    /// What the invoice's totals read from the line: its unit price on receiving, its
    /// tax rate and tax on receiving.
    ///
    /// Koha: `acqui/invoice.pl` sums `get_rounded_price(unitprice) * quantity`, with no
    /// fallback to the estimated cost, so the estimated cost given is the unit price
    /// itself (a free copy costs nothing).
    #[must_use]
    pub fn sum(&self) -> LineSum {
        LineSum {
            quantity: u16::try_from(self.quantity.max(0)).unwrap_or(u16::MAX),
            status: LineStatus::Complete,
            unit: self.unit,
            estimated: self.unit,
            tax_rate: self.tax_rate,
            tax_value: self.tax_value,
        }
    }
}

/// The totals of an invoice's received lines, for the whole invoice and for each tax
/// rate on receiving, as Koha's invoice page sums them (invoices item 9).
///
/// Koha: `acqui/invoice.pl`, `%foot` and `total_tax_*`.
#[must_use]
pub fn invoice_line_totals(lines: &[InvoiceLine], rounding: PriceRounding) -> BasketTotals {
    let sums: Vec<LineSum> = lines.iter().map(InvoiceLine::sum).collect();
    basket_totals(&sums, rounding)
}

/// A line of the vendor's that waits to be received, as the receiving page lists it
/// (items 11 and 19; Koha: `parcel.pl`, "Pending orders").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwaitingLine {
    /// The line.
    pub line: LineId,
    /// Its version, which the receipt form sends back.
    pub row_version: i64,
    /// Its basket.
    pub basket: BasketId,
    /// The basket's name.
    pub basket_name: String,
    /// The record bought.
    pub instance: Option<InstanceId>,
    /// The record's title.
    pub title: String,
    /// The record's first ISBN, for the filter.
    pub isbn: Option<String>,
    /// The fund's code.
    pub fund_code: String,
    /// The copies ordered.
    pub quantity: i64,
    /// The copies received so far.
    pub received: i64,
    /// The estimated cost of one copy, with and without tax.
    pub estimated: Taxed,
    /// Whether its basket is standing (item 15).
    pub standing: bool,
}

/// What an invoice holds, as the vendor's list of shipments shows it (item 19).
///
/// Koha: `C4::Acquisition::GetInvoices`, `receivedbiblios` and `receiveditems`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReceiptCount {
    /// How many records were received, each counted once.
    pub records: usize,
    /// How many copies were received.
    pub copies: i64,
}

#[cfg(test)]
mod tests {
    use elzevir_domain::acquisitions::amount::DecimalMark;
    use elzevir_domain::acquisitions::totals::Balance;

    use super::*;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, DecimalMark::Point).unwrap()
    }

    fn line(quantity: i64, unit: &str, estimated: &str, rate: i64, tax: &str) -> InvoiceLine {
        InvoiceLine {
            line: LineId(1),
            parent: None,
            basket: BasketId(1),
            basket_name: "Cesta".to_owned(),
            instance: None,
            title: String::new(),
            fund: FundId(1),
            fund_code: "LIV".to_owned(),
            quantity,
            received: quantity,
            received_on: jiff::civil::date(2027, 1, 5),
            estimated: Taxed {
                included: amount(estimated),
                excluded: amount(estimated),
            },
            unit: Taxed {
                included: amount(unit),
                excluded: amount(unit),
            },
            tax_rate: TaxRate::from_ten_thousandths(rate).unwrap(),
            tax_value: amount(tax),
            invoice_price: None,
        }
    }

    #[test]
    fn a_free_copy_costs_nothing_and_each_rate_on_receiving_has_its_row() {
        let lines = [
            line(2, "10.005", "9", 1_200, "2.4012"),
            line(1, "0", "50", 1_200, "0"),
            line(3, "5", "5", 0, "0"),
        ];
        let totals = invoice_line_totals(&lines, PriceRounding::NearestCent);
        assert_eq!(totals.all.quantity, 6);
        // 10.01 * 2 + 0 + 5 * 3: the free copy does not fall back to its estimate.
        assert_eq!(totals.all.tax_included, Balance::from(amount("35.02")));
        assert_eq!(totals.all.tax_value, Balance::from(amount("2.4012")));
        let rates: Vec<_> = totals
            .by_rate
            .iter()
            .map(|(rate, sums)| (rate.ten_thousandths(), sums.quantity, sums.tax_value))
            .collect();
        assert_eq!(
            rates,
            [
                (0, 3, Balance::default()),
                (1_200, 3, Balance::from(amount("2.40")))
            ]
        );
    }

    #[test]
    fn a_standing_line_counts_its_one_copy() {
        let mut standing = line(1, "20", "20", 0, "0");
        standing.received = 4;
        assert_eq!(standing.sum().quantity, 1);
    }
}
