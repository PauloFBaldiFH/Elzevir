// SPDX-License-Identifier: GPL-3.0-or-later
//! What the invoice of a vendor asks of Acquisitions (docs/specs/acquisitions/edifact.md,
//! items 69 to 77): the document and each of its lines as they were read.
//!
//! Koha: `Koha::EDI::process_invoice`, `_get_invoiced_price`.

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::order_line::MAX_QUANTITY;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_edifact::{Line, read};
use jiff::civil::Date;

use super::line_of;
use super::quote::{Asks, CopyAsked, LineTrouble, copies_asked};
use crate::baskets::BasketId;
use crate::invoices::InvoiceId;
use crate::order_lines::LineId;

/// The kind of document of an invoice; a credit note is another (`381`).
const INVOICE: &str = "380";
/// What a document does that cancels another.
const CANCELS: &str = "1";

/// An invoice, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceRead {
    /// Whether it asks for money and stands: no credit note, and no cancellation (item 76).
    pub counts: bool,
    /// Its number.
    pub number: String,
    /// Its day.
    pub day: Option<Date>,
    /// The day of the tax.
    pub tax_day: Option<Date>,
    /// What the delivery costs.
    pub delivery: Option<Amount>,
    /// The currency of its amounts; empty when it does not say.
    pub currency: String,
    /// Its lines.
    pub lines: Vec<InvoiceLineRead>,
}

/// A line of an invoice, as it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceLineRead {
    /// The order line it names.
    pub order_line: Option<LineId>,
    /// How many copies.
    pub quantity: u16,
    /// What is said of each, or how many are described.
    pub copies: Result<Vec<CopyAsked>, usize>,
    /// The price of a copy.
    pub price: Option<CopyPrice>,
    /// The tax rate.
    pub tax_rate: Option<TaxRate>,
}

/// The price of a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CopyPrice {
    /// With tax.
    pub with_tax: Amount,
    /// Without it.
    pub without: Amount,
}

impl InvoiceRead {
    /// The invoice at this place of `bytes`; `None` when the file has none there.
    #[must_use]
    pub fn of(bytes: &[u8], (interchange_at, message_at): (usize, usize)) -> Option<Self> {
        let interchange = read(bytes).ok()?.into_iter().nth(interchange_at)?;
        let message = interchange.messages.into_iter().nth(message_at)?;
        let day = message.date("137");
        Some(Self {
            counts: message.code == INVOICE && message.function != CANCELS,
            number: message.number.trim().to_owned(),
            day,
            tax_day: message.date("131").or(day),
            delivery: (message.delivery()).and_then(|one| Amount::from_millionths(one.0).ok()),
            currency: message.currency.clone(),
            lines: message.lines.iter().map(InvoiceLineRead::of).collect(),
        })
    }
}

impl InvoiceLineRead {
    fn of(line: &Line) -> Self {
        // Koha: the quantity invoiced, or else the last one.
        let quantity = (line.quantity("47"))
            .or_else(|| line.quantities.last().map(|(_, quantity)| *quantity))
            .unwrap_or_default();
        let quantity = u16::try_from(quantity).unwrap_or(u16::MAX);
        let tax_rate = line.tax_rate.and_then(|rate| {
            // In percent and in millionths of it; the registry keeps ten thousandths of one.
            TaxRate::from_ten_thousandths(rate.0 / 10_000).ok()
        });
        Self {
            order_line: line.reference("LI").and_then(line_of),
            quantity,
            copies: copies_asked(line, quantity.min(MAX_QUANTITY)),
            price: price(line, quantity, tax_rate),
            tax_rate,
        }
    }
}

/// The price of one of `copies` copies (item 72).
fn price(line: &Line, copies: u16, rate: Option<TaxRate>) -> Option<CopyPrice> {
    let of = |code| line.amount(code).map(|amount| amount.0);
    let tax = (line.amounts.iter())
        .filter(|(code, _)| code == "124")
        .try_fold(0_i64, |sum, (_, amount)| sum.checked_add(amount.0))?;
    let (with_tax, without) = match (of("128"), of("203")) {
        (Some(total), Some(net)) => (total, net),
        (None, Some(net)) => (net.checked_add(tax)?, net),
        (Some(total), None) => (total, total.checked_sub(tax)?),
        (None, None) => {
            let one = line.price("AAA").or_else(|| line.price("AAB"))?.0;
            let rate = rate.map_or(0, TaxRate::ten_thousandths);
            let tax = divided(i128::from(one) * i128::from(rate), 10_000)?;
            return priced(one.checked_add(tax)?, one);
        }
    };
    let one = |amount: i64| divided(i128::from(amount), i128::from(copies));
    priced(one(with_tax)?, one(without)?)
}

fn priced(with_tax: i64, without: i64) -> Option<CopyPrice> {
    Some(CopyPrice {
        with_tax: Amount::from_millionths(with_tax).ok()?,
        without: Amount::from_millionths(without).ok()?,
    })
}

/// `amount` in `parts`, to the nearest millionth; none for a negative one or no parts.
fn divided(amount: i128, parts: i128) -> Option<i64> {
    if amount < 0 || parts <= 0 {
        return None;
    }
    i64::try_from((amount + parts / 2) / parts).ok()
}

/// What applying does with a line of an invoice, as its page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoicedLine {
    /// The order line it names, when it is of the vendor.
    pub order: Option<InvoicedOrder>,
    /// Why it cannot be applied.
    pub trouble: Option<LineTrouble>,
    /// The codes that are not known, as the vendor wrote them.
    pub unknown: Vec<String>,
    /// The barcodes that another Item has.
    pub taken_barcodes: Vec<String>,
}

/// An order line that an invoice names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoicedOrder {
    /// The line.
    pub line: LineId,
    /// Its title.
    pub title: String,
    /// Its basket.
    pub basket: BasketId,
    /// How many copies wait.
    pub waiting: u16,
}

/// What applying an invoice does (item 69).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceSeen {
    /// Whether it is an invoice that stands (item 76).
    pub counts: bool,
    /// Its day.
    pub day: Option<Date>,
    /// What is asked once, for the Items made now that have none.
    pub asks: Asks,
    /// An invoice of the vendor with the same number.
    pub namesake: Option<InvoiceId>,
    /// A currency that the registry does not offer.
    pub bad_currency: Option<String>,
    /// Its lines, in the order of the message.
    pub lines: Vec<InvoicedLine>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoice(head: &str, lines: &str) -> InvoiceRead {
        let count = (head.to_owned() + lines).matches('\'').count() + 4;
        let text = format!(
            "UNB+UNOC:3+1:14+2:14+270110:1200+1'UNH+1+INVOIC:D:96A:UN:EAN008'{head}{lines}\
             UNS+S'UNT+{count}+1'UNZ+1+1'"
        );
        InvoiceRead::of(text.as_bytes(), (0, 0)).unwrap()
    }

    fn prices(line: &str) -> Option<(i64, i64)> {
        let read = invoice("BGM+380+1+9'", line);
        let price = read.lines[0].price?;
        Some((price.with_tax.millionths(), price.without.millionths()))
    }

    #[test]
    fn a_price_is_of_one_copy_with_and_without_tax() {
        let of = |line: &str| prices(&format!("LIN+1'QTY+47:3'{line}"));
        assert_eq!(of("MOA+128:33'MOA+203:30'"), Some((11_000_000, 10_000_000)));
        // Koha: `_get_invoiced_price` adds the tax up when there is no total.
        assert_eq!(
            of("MOA+203:30'MOA+124:1.5'MOA+124:1.5'"),
            Some((11_000_000, 10_000_000))
        );
        assert_eq!(of("MOA+203:10'"), Some((3_333_333, 3_333_333)));
        assert_eq!(of("MOA+128:20'"), Some((6_666_667, 6_666_667)));
        assert_eq!(
            of("PRI+AAA:10'TAX+7+VAT+++:::20+S'"),
            Some((12_000_000, 10_000_000))
        );
        assert_eq!(of(""), None);
        assert_eq!(of("MOA+203:-3'"), None, "a credit is no price");
        assert_eq!(prices("LIN+1'MOA+203:10'"), None, "of no copies");
    }

    #[test]
    fn only_an_invoice_that_stands_counts() {
        let counts = |head: &str| invoice(head, "").counts;
        assert!(counts("BGM+380+1+9'"));
        assert!(counts("BGM+380+1+43'"));
        assert!(!counts("BGM+381+1+9'"), "a credit note");
        assert!(!counts("BGM+380+1+1'"), "a cancellation");
    }

    #[test]
    fn the_document_says_its_days_and_the_delivery() {
        let read = invoice(
            "BGM+380+NF 1+9'DTM+137:20270109:102'CUX+2:BRL:4'ALC+C++++DL::28'MOA+8:12.50'",
            "LIN+1'QTY+47:1'RFF+LI:12'TAX+7+VAT+++:::+Z'",
        );
        assert_eq!(read.day, Some(jiff::civil::date(2027, 1, 9)));
        assert_eq!(read.tax_day, read.day, "its own when it says no other");
        assert_eq!(read.delivery.map(Amount::millionths), Some(12_500_000));
        assert_eq!(read.lines[0].order_line, Some(LineId(12)));
        assert_eq!(read.lines[0].tax_rate, Some(TaxRate::ZERO));
    }
}
