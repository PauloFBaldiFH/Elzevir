// SPDX-License-Identifier: GPL-3.0-or-later
//! An order line: how many copies, the price as typed, the notes and where it stands
//! (docs/specs/acquisitions/orders.md, items 10 and 16). The basket, the record and the
//! fund it names are kept outside the domain.

use jiff::civil::Date;
use serde::{Deserialize, Serialize};

use super::amount::Amount;
use super::currency::ExchangeRate;
use super::order_price::{FormPrices, Ordering, OrderingPrices, form_prices, ordering_prices};
use super::rate::{Discount, TaxRate};
use super::totals::PriceRounding;

/// Most copies on one line (item 10).
pub const MAX_QUANTITY: u16 = 1_000;

/// Most characters of each of a line's notes.
pub const MAX_LINE_NOTE: usize = 2_000;

/// Where a line stands (item 10; Koha: `aqorders.orderstatus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineStatus {
    /// In an open basket.
    New,
    /// In a closed basket, waiting to be received.
    Ordered,
    /// Some copies received.
    PartlyReceived,
    /// Every copy received.
    Complete,
    /// Cancelled.
    Cancelled,
}

impl LineStatus {
    /// Every status, in the order a line goes through them.
    pub const ALL: [Self; 5] = [
        Self::New,
        Self::Ordered,
        Self::PartlyReceived,
        Self::Complete,
        Self::Cancelled,
    ];

    /// The number that stands for it in a report. It never changes.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            Self::New => 1,
            Self::Ordered => 2,
            Self::PartlyReceived => 3,
            Self::Complete => 4,
            Self::Cancelled => 5,
        }
    }

    /// The name stored in the database, which is also Koha's.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::New => "new",
            Self::Ordered => "ordered",
            Self::PartlyReceived => "partial",
            Self::Complete => "complete",
            Self::Cancelled => "cancelled",
        }
    }

    /// The status of a stored or Koha name.
    #[must_use]
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|status| status.as_str() == name)
    }
}

/// A line's terms as staff typed them; [`LineDraft::checked`] makes them a [`LineTerms`].
/// The retail price and the estimated cost come from the list price (item 16), and the
/// replacement and unit prices start from them when left empty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineDraft {
    /// How many copies.
    pub quantity: u16,
    /// The vendor's price of one copy, in the line's currency (Koha: `listprice`).
    pub list_price: Amount,
    /// The discount.
    pub discount: Discount,
    /// The tax rate (Koha: `tax_rate_on_ordering`).
    pub tax_rate: TaxRate,
    /// The replacement price, or `None` for the retail price (Koha: `replacementprice`).
    pub replacement: Option<Amount>,
    /// The actual unit price, or `None` for the estimated cost (Koha: `unitprice`).
    pub unit: Option<Amount>,
    /// Whether the price is not yet certain (Koha: `uncertainprice`).
    pub uncertain: bool,
    /// The note for staff (Koha: `order_internalnote`).
    pub note: String,
    /// The note for the vendor (Koha: `order_vendornote`).
    pub vendor_note: String,
    /// When the copies are expected (Koha: `estimated_delivery_date`).
    pub delivery_on: Option<Date>,
}

/// A checked line's terms (item 10).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LineTerms {
    /// How many copies: 1 to 1,000, and 1 on a standing basket.
    pub quantity: u16,
    /// The list price.
    pub list_price: Amount,
    /// The discount.
    pub discount: Discount,
    /// The tax rate.
    pub tax_rate: TaxRate,
    /// The replacement price as typed.
    pub replacement: Option<Amount>,
    /// The unit price as typed.
    pub unit: Option<Amount>,
    /// Whether the price is uncertain.
    pub uncertain: bool,
    /// The note for staff, trimmed.
    pub note: String,
    /// The note for the vendor, trimmed.
    pub vendor_note: String,
    /// When the copies are expected.
    pub delivery_on: Option<Date>,
}

/// Why a line was refused (item 10).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
pub enum LineRefusal {
    /// No copies, or more than 1,000.
    #[error("a line orders 1 to 1,000 copies")]
    QuantityOutOfRange,
    /// The note for staff is longer than 2,000 characters.
    #[error("the line's note takes at most 2,000 characters")]
    NoteTooLong,
    /// The note for the vendor is longer than 2,000 characters.
    #[error("the note for the vendor takes at most 2,000 characters")]
    VendorNoteTooLong,
}

impl LineRefusal {
    /// The Fluent key that explains it.
    #[must_use]
    pub const fn message_key(self) -> &'static str {
        match self {
            Self::QuantityOutOfRange => "order-line-error-quantity",
            Self::NoteTooLong => "order-line-error-note-too-long",
            Self::VendorNoteTooLong => "order-line-error-vendor-note-too-long",
        }
    }
}

impl LineDraft {
    /// The terms, trimmed and checked (item 10). A standing basket orders one copy a
    /// line, whatever was typed (item 2).
    ///
    /// Koha: `Koha::Acquisition::Order::store`, which sets the quantity of a standing
    /// basket's line to 1.
    ///
    /// # Errors
    /// The first [`LineRefusal`] found, in the form's order.
    pub fn checked(self, standing: bool) -> Result<LineTerms, LineRefusal> {
        if !(1..=MAX_QUANTITY).contains(&self.quantity) {
            return Err(LineRefusal::QuantityOutOfRange);
        }
        let note = self.note.trim();
        if note.chars().count() > MAX_LINE_NOTE {
            return Err(LineRefusal::NoteTooLong);
        }
        let vendor_note = self.vendor_note.trim();
        if vendor_note.chars().count() > MAX_LINE_NOTE {
            return Err(LineRefusal::VendorNoteTooLong);
        }
        Ok(LineTerms {
            quantity: if standing { 1 } else { self.quantity },
            list_price: self.list_price,
            discount: self.discount,
            tax_rate: self.tax_rate,
            replacement: self.replacement,
            unit: self.unit,
            uncertain: self.uncertain,
            note: note.to_owned(),
            vendor_note: vendor_note.to_owned(),
            delivery_on: self.delivery_on,
        })
    }
}

/// Everything a line's prices are: the form's figures and the stored ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinePrices {
    /// The retail price, replacement price and estimated cost, with the typed
    /// replacement price in place of the offered one.
    pub form: FormPrices,
    /// The unit price used: as typed, or the estimated cost.
    pub unit: Amount,
    /// The stored prices with and without tax and the tax value.
    pub stored: OrderingPrices,
}

/// How a line's prices are computed besides its terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PriceSetting {
    /// The line currency's rate when the line is saved.
    pub rate: ExchangeRate,
    /// Whether the vendor's list prices include tax.
    pub list_includes_tax: bool,
    /// The library's rounding.
    pub rounding: PriceRounding,
}

impl LineTerms {
    /// The line's prices (item 16): the form's figures from the list price, then the
    /// stored ones from the retail price and the unit price, which starts as the
    /// estimated cost when left empty.
    ///
    /// Koha: `acq.js` `updateCosts`, `addorder.pl`,
    /// `Koha::Acquisition::Order::populate_with_prices_for_ordering`.
    #[must_use]
    pub fn prices(&self, setting: PriceSetting) -> LinePrices {
        let offered = form_prices(self.list_price, setting.rate, self.discount);
        let form = FormPrices {
            replacement: self.replacement.unwrap_or(offered.replacement),
            ..offered
        };
        let unit = self.unit.unwrap_or(form.estimated);
        let stored = ordering_prices(&Ordering {
            retail: form.retail,
            unit,
            discount: self.discount,
            tax_rate: self.tax_rate,
            quantity: self.quantity,
            list_includes_tax: setting.list_includes_tax,
            rounding: setting.rounding,
        });
        LinePrices { form, unit, stored }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisitions::amount::DecimalMark;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, DecimalMark::Point).unwrap()
    }

    fn draft(quantity: u16) -> LineDraft {
        LineDraft {
            quantity,
            list_price: amount("33.33"),
            discount: Discount::from_ten_thousandths(100_000).unwrap(),
            tax_rate: TaxRate::from_ten_thousandths(0).unwrap(),
            replacement: None,
            unit: None,
            uncertain: false,
            note: "  Para a sala infantil ".into(),
            vendor_note: String::new(),
            delivery_on: None,
        }
    }

    #[test]
    fn a_quantity_from_1_to_1000_is_kept_and_notes_trimmed() {
        let terms = draft(3).checked(false).unwrap();
        assert_eq!(terms.quantity, 3);
        assert_eq!(terms.note, "Para a sala infantil");
        assert_eq!(
            draft(0).checked(false),
            Err(LineRefusal::QuantityOutOfRange)
        );
        assert_eq!(
            draft(1_001).checked(false),
            Err(LineRefusal::QuantityOutOfRange)
        );
        let long = LineDraft {
            vendor_note: "x".repeat(2_001),
            ..draft(1)
        };
        assert_eq!(long.checked(false), Err(LineRefusal::VendorNoteTooLong));
    }

    #[test]
    fn a_standing_basket_orders_one_copy() {
        assert_eq!(draft(5).checked(true).unwrap().quantity, 1);
    }

    #[test]
    fn the_unit_price_starts_as_the_estimated_cost() {
        let setting = PriceSetting {
            rate: ExchangeRate::ONE,
            list_includes_tax: false,
            rounding: PriceRounding::Exact,
        };
        let prices = draft(3).checked(false).unwrap().prices(setting);
        assert_eq!(prices.unit, amount("29.99"));
        assert_eq!(prices.stored.estimated.included, amount("29.997"));
        let typed = LineDraft {
            unit: Some(amount("31")),
            replacement: Some(amount("40")),
            ..draft(3)
        };
        let prices = typed.checked(false).unwrap().prices(setting);
        assert_eq!(prices.unit, amount("31"));
        assert_eq!(prices.form.replacement, amount("40"));
        assert_eq!(prices.form.retail, amount("33.33"));
    }
}
