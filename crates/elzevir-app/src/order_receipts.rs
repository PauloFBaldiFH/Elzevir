// SPDX-License-Identifier: GPL-3.0-or-later
//! Receiving order lines into an invoice, and undoing a receipt
//! (docs/specs/acquisitions/receiving.md, items 11 to 18 and 20).
//!
//! The rules are pure: which lines wait and whether a receipt splits one in
//! [`elzevir_domain::acquisitions::receipt`], the prices in
//! [`elzevir_domain::acquisitions::receiving_price`]. The writer reads the line, its
//! basket, its vendor, the invoice and the fund in the command's transaction, and
//! receives the line in full or splits it (Koha: `ModReceiveOrder`).

use std::collections::BTreeSet;

use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::basket_totals::{BasketTotals, LineSum, basket_totals};
use elzevir_domain::acquisitions::currency::CurrencyCode;
use elzevir_domain::acquisitions::distribution::BranchCopies;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::order_price::Taxed;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::ItemStatusChange;
use elzevir_domain::acquisitions::totals::{Balance, PriceRounding};
use elzevir_domain::catalog::{
    BranchId, CollectionId, InstanceId, ItemId, PolicyId, SublocationId, isbn13,
};
use elzevir_domain::suggestion::SuggestionStatus;
use jiff::Zoned;
use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use crate::baskets::BasketId;
use crate::holds::HoldId;
use crate::invoice_adjustments::StoredAdjustment;
use crate::invoices::{InvoiceChangeRefusal, InvoiceId};
use crate::order_line_items::OrderItems;
use crate::order_lines::LineId;
use crate::purchase_suggestions::SuggestionId;
use crate::suggestion_worklist::WorklistPatron;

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
    /// Today in the library, against which the day is checked (receiving.md, item 12); none in
    /// a command written before days were checked, which checks nothing.
    #[serde(default)]
    pub today: Option<Date>,
    /// Whether staff said a day before the line was entered is right.
    #[serde(default)]
    pub early: bool,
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
    /// The line's Items still on order that came, as ticked on the form (item 16); none
    /// when the line has no Items.
    #[serde(default)]
    pub items: Vec<ItemId>,
    /// What receiving does to the not-for-loan number of the Items ticked: the library's
    /// `[acquisitions] received_item_status` (item 16).
    #[serde(default = "available")]
    pub item_status: ItemStatusChange,
    /// The Items made now, when the basket makes them on receiving (item 17): one per
    /// copy received, each with these fields. [`OrderItems::Unchecked`], the default,
    /// makes none and checks nothing.
    #[serde(default)]
    pub made: OrderItems,
    /// Which branches the copies received are of (item 17a), when the line has no Items
    /// that say so; `None` takes the first branches of the line's distribution, or the
    /// branch of the Items made.
    #[serde(default)]
    pub branches: Option<Vec<BranchCopies>>,
    /// What the receipt does to the suggestion the line was ordered for (item 18);
    /// `None`, in a command written before receipts made suggestions available, leaves it.
    #[serde(default)]
    pub suggestion: Option<SuggestionReceived>,
}

impl LineReceipt {
    /// Whether `sent_before` is this same confirmation sent again: everything the person
    /// read and typed is equal, the versions included. The instant the server stamps on
    /// the suggestion's notice differs between two sendings of one form and is not
    /// compared (docs/specs/acquisitions/receiving.md, "A confirmation sent twice").
    #[must_use]
    pub fn repeats(&self, sent_before: &Self) -> bool {
        let mut before = sent_before.clone();
        before.today = self.today;
        if let (Some(before), Some(now)) = (before.suggestion.as_mut(), self.suggestion.as_ref()) {
            before.at.clone_from(&now.at);
        }
        before == *self
    }
}

/// The suggestion a receipt makes available (item 18; Koha: `ModReceiveOrder`,
/// `ModSuggestion` with `STATUS => 'AVAILABLE'`, and `finishreceive.pl`, `reason`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestionReceived {
    /// The staff reason the reader's notice carries, at most
    /// [`crate::purchase_suggestions::MAX_REASON_CHARS`] characters; `None` keeps the
    /// suggestion's own.
    pub reason: Option<String>,
    /// Now in the library time zone: the day the status change records, and the moment
    /// the reader's notice is queued (suggestions.md, item 24).
    pub at: Zoned,
}

/// The suggestion a line was ordered for, as the receipt form shows it (item 18).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineSuggestion {
    /// The suggestion.
    pub id: SuggestionId,
    /// What the reader asked for.
    pub title: String,
    /// Its status now.
    pub status: SuggestionStatus,
    /// The reader who made it, while the record has one.
    pub reader: Option<WorklistPatron>,
}

/// The default of `[acquisitions] received_item_status`.
const fn available() -> ItemStatusChange {
    ItemStatusChange::Available
}

/// One of a line's Items still on order, as the receipt form lists it (item 16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedItem {
    /// The Item.
    pub id: ItemId,
    /// Its barcode, if it has one.
    pub barcode: Option<String>,
    /// Its home library's name.
    pub library: String,
}

/// The Items a receipt of `copies` moves, out of `on_order`, the line's Items still on
/// order: those `ticked`, each once, which must be as many as the copies received, or
/// all of them when the line has fewer Items than that (item 16; Koha's `orderreceive.tt`
/// counts the boxes ticked as the copies received).
///
/// # Errors
/// [`InvoiceChangeRefusal::ItemNotOnLine`] for an Item that is not in `on_order`, and
/// [`InvoiceChangeRefusal::ItemsTicked`] when the count differs.
pub fn ticked_items(
    on_order: &[ItemId],
    ticked: &[ItemId],
    copies: u16,
) -> Result<BTreeSet<ItemId>, InvoiceChangeRefusal> {
    let mut chosen = BTreeSet::new();
    for item in ticked {
        if !on_order.contains(item) {
            return Err(InvoiceChangeRefusal::ItemNotOnLine(*item));
        }
        chosen.insert(*item);
    }
    let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let wanted = count(on_order.len()).min(u32::from(copies));
    if count(chosen.len()) == wanted {
        Ok(chosen)
    } else {
        Err(InvoiceChangeRefusal::ItemsTicked {
            ticked: count(chosen.len()),
            wanted,
        })
    }
}

/// What a receipt did (item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Received {
    /// The line received, at this version.
    pub line: (LineId, i64),
    /// The line split from it that holds the copies received, when the receipt split
    /// the line.
    pub split: Option<LineId>,
    /// The holds placed for the readers who suggested the purchase, by the library's
    /// choice (suggestions.md, item 24a).
    pub holds: Vec<HoldId>,
}

/// Undoing the receipt of a received line (item 20; Koha: `CancelReceipt`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReceiptUndo {
    /// The received line.
    pub line: LineId,
    /// The line's version the person read.
    pub line_version: i64,
    /// When the library makes Items, for a basket that does not say (Koha:
    /// `AcqCreateItem`): the Items of a line whose basket makes them on receiving are
    /// deleted.
    pub library: ItemsMade,
    /// What happens to the not-for-loan number of the line's other Items (`[acquisitions]
    /// undone_receipt_item_status`).
    pub item_status: ItemStatusChange,
    /// How the library rounds prices, for the tax values computed again.
    pub rounding: PriceRounding,
}

/// What undoing a receipt did (item 20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Undone {
    /// The line that awaits the copies now: the line itself, or the one it was split
    /// from, which it was merged back into.
    pub awaiting: LineId,
    /// Whether the received line was deleted, merged back into its parent.
    pub merged: bool,
}

/// A line received on an invoice, as the invoice's page lists it (invoices item 9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvoiceLine {
    /// The line.
    pub line: LineId,
    /// Its version, sent back to undo its receipt (item 20).
    pub row_version: i64,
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

/// What an invoice charges besides its lines: its shipping cost and its adjustments, which
/// may be credits (Koha: `acqui/invoice.tt`, "Total + adjustments + shipment cost").
#[must_use]
pub fn invoice_extra(shipping: Option<Amount>, adjustments: &[StoredAdjustment]) -> Balance {
    let shipping = Balance::from(shipping.unwrap_or(Amount::ZERO));
    adjustments.iter().fold(shipping, |sum, one| {
        sum + Balance::from_millionths(i128::from(one.adjustment.adjustment.amount))
    })
}

/// A line of the vendor's that waits to be received, as the receiving page lists it
/// (items 11 and 19; Koha: `parcel.pl`, "Pending orders").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AwaitingLine {
    /// When its basket makes Items, none for the library's moment (item 17).
    pub items_made: Option<ItemsMade>,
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
    /// The record's ISBNs as they are kept, in the record's order.
    pub isbns: Vec<String>,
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

/// Which of `lines` wait for the book in hand (item 24): the lines whose record has the
/// ISBN read (`isbn`, as 13 digits), whichever of its forms the record keeps, and the
/// lines of the record that owns the code, `owner`. Several lines may wait for one book.
#[must_use]
pub fn lines_for_book(
    lines: &[AwaitingLine],
    isbn: Option<&str>,
    owner: Option<InstanceId>,
) -> Vec<LineId> {
    lines
        .iter()
        .filter(|line| {
            (owner.is_some() && line.instance == owner)
                || isbn.is_some_and(|read| {
                    line.isbns
                        .iter()
                        .any(|kept| isbn13(kept).as_deref() == Some(read))
                })
        })
        .map(|line| line.line)
        .collect()
}

/// An Item of the lines an invoice received, with the fields that the next receipt on
/// that invoice offers for the Items it makes (item 26).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivedItem {
    /// The Item.
    pub item: ItemId,
    /// Its home library.
    pub branch: BranchId,
    /// Its shelving location.
    pub location: Option<SublocationId>,
    /// Its collection.
    pub collection: Option<CollectionId>,
    /// Its circulation policy.
    pub policy: PolicyId,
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
            row_version: 1,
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

    #[test]
    fn the_items_ticked_are_as_many_as_the_copies_or_all_the_line_has() {
        let on_order = [ItemId(4), ItemId(5), ItemId(6)];
        let two = ticked_items(&on_order, &[ItemId(6), ItemId(4), ItemId(6)], 2).unwrap();
        assert_eq!(two.into_iter().collect::<Vec<_>>(), [ItemId(4), ItemId(6)]);
        assert_eq!(
            ticked_items(&on_order, &[ItemId(4)], 2),
            Err(InvoiceChangeRefusal::ItemsTicked {
                ticked: 1,
                wanted: 2
            })
        );
        // Five copies came for a line with three Items: all three move.
        assert_eq!(ticked_items(&on_order, &on_order, 5).unwrap().len(), 3);
        assert_eq!(
            ticked_items(&on_order, &[ItemId(9)], 1),
            Err(InvoiceChangeRefusal::ItemNotOnLine(ItemId(9)))
        );
        // A line without Items ticks none.
        assert!(ticked_items(&[], &[], 3).unwrap().is_empty());
    }

    /// A line of record `instance`, with these ISBNs, that waits for copies.
    fn awaiting(line: i64, instance: i64, isbns: &[&str]) -> AwaitingLine {
        AwaitingLine {
            items_made: None,
            line: LineId(line),
            row_version: 1,
            basket: BasketId(1),
            basket_name: "Cesta".to_owned(),
            instance: Some(InstanceId(instance)),
            title: "T".to_owned(),
            isbns: isbns.iter().map(|isbn| (*isbn).to_owned()).collect(),
            fund_code: "F".to_owned(),
            quantity: 1,
            received: 0,
            estimated: Taxed {
                included: amount("1"),
                excluded: amount("1"),
            },
            standing: false,
        }
    }

    #[test]
    fn a_book_finds_the_lines_that_wait_for_it() {
        let lines = [
            awaiting(1, 10, &["85-359-0277-5", "978-0-00-000000-2"]),
            awaiting(2, 11, &["9788535902778"]),
            awaiting(3, 12, &["8535902770", "not an ISBN"]),
        ];
        let found = |isbn, owner: Option<i64>| {
            lines_for_book(&lines, isbn, owner.map(InstanceId))
                .iter()
                .map(|line| line.0)
                .collect::<Vec<_>>()
        };
        // Any ISBN of the record, in ten or thirteen digits.
        assert_eq!(found(Some("9788535902778"), None), [1, 2]);
        assert_eq!(found(Some("9780000000002"), None), [1]);
        // The barcode of an Item names its record, whatever its ISBNs.
        assert_eq!(found(None, Some(12)), [3]);
        // The record that owns the ISBN and another that repeats it.
        assert_eq!(found(Some("9788535902778"), Some(12)), [1, 2, 3]);
        assert!(found(Some("9780000000019"), Some(99)).is_empty());
        assert!(found(None, None).is_empty());
    }
}
