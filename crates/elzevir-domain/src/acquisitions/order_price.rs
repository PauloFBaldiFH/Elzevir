// SPDX-License-Identifier: GPL-3.0-or-later
//! The prices of an order line (docs/specs/acquisitions/orders.md, item 16; ADR 0012).
//!
//! Two steps, as in Koha. [`form_prices`] is what the order form offers from the list
//! price: the retail price in the library's currency, the replacement price and the
//! estimated cost (Koha: `acq.js`, `updateCosts`). [`ordering_prices`] is what is stored
//! when the line is saved: the prices with and without tax and the tax value (Koha:
//! `Koha::Acquisition::Order::populate_with_prices_for_ordering`). Every value is
//! computed exactly and rounded once, to the millionth or, where Koha's form shows a
//! price, to the cent.

use super::amount::Amount;
use super::currency::{ExchangeRate, RATE_SCALE};
use super::rate::{Discount, TaxRate};
use super::totals::PriceRounding;

/// Millionths in a cent.
pub(super) const CENT: i128 = 10_000;
/// The scale of a tax rate.
pub(super) const TAX_SCALE: i128 = 10_000;
/// The scale of a discount: ten-thousandths of a percentage point.
const DISCOUNT_SCALE: i128 = 1_000_000;

/// What the order form offers from a list price.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FormPrices {
    /// The recommended retail price: the list price times the rate, to the cent
    /// (Koha: `rrp`).
    pub retail: Amount,
    /// The replacement price, the same figure (Koha: `replacementprice`).
    pub replacement: Amount,
    /// The estimated cost: the retail price less the discount, cut to the cent (Koha:
    /// `ecost`). The actual unit price starts from it.
    pub estimated: Amount,
}

/// The form's prices for `list_price` in a currency worth `rate`, at `discount`.
///
/// Koha computes these in the browser with floating point, so its form can miss a
/// cent: 0.70 at 10% gives 0.62 there and 0.63 here (orders.md, item 16).
///
/// Koha: `acq.js` `updateCosts`.
#[must_use]
pub fn form_prices(list_price: Amount, rate: ExchangeRate, discount: Discount) -> FormPrices {
    let converted = Ratio::new(
        i128::from(list_price.millionths()) * i128::from(rate.scaled()),
        i128::from(RATE_SCALE),
    );
    let retail = Amount::clamped(converted.to_cents());
    let estimated = if discount.ten_thousandths() == 0 {
        retail
    } else {
        Amount::clamped(
            converted
                .times(kept(discount), DISCOUNT_SCALE)
                .cut_to_cents(),
        )
    };
    FormPrices {
        retail,
        replacement: retail,
        estimated,
    }
}

/// The unit price of a line made from a MARC file: the file's price less the discount,
/// kept to the millionth, where the line form cuts its estimated cost to the cent.
///
/// Koha: `Koha::MarcOrder::create_items_and_generate_order_hash`, which stores
/// `price * (1 - discount / 100)` as both `ecost` and `unitprice` without the form.
#[must_use]
pub fn file_unit_price(price: Amount, discount: Discount) -> Amount {
    Amount::clamped(
        Ratio::whole(price)
            .times(kept(discount), DISCOUNT_SCALE)
            .to_millionths(),
    )
}

/// What a line's stored prices are computed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Ordering {
    /// The retail price in the library's currency (Koha: `rrp`).
    pub retail: Amount,
    /// The actual unit price; Koha's form fills it with the estimated cost when left
    /// empty (Koha: `unitprice`, `addorder.pl`).
    pub unit: Amount,
    /// The discount.
    pub discount: Discount,
    /// The tax rate (Koha: `tax_rate_on_ordering`).
    pub tax_rate: TaxRate,
    /// The number of copies.
    pub quantity: u16,
    /// Whether the vendor's list prices include tax (Koha: `listincgst`).
    pub list_includes_tax: bool,
    /// How prices are rounded before the tax value is computed (Koha:
    /// `OrderPriceRounding`, through `get_rounded_price`).
    pub rounding: PriceRounding,
}

/// A price with and without tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taxed {
    /// With tax.
    pub included: Amount,
    /// Without tax.
    pub excluded: Amount,
}

/// A line's stored prices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OrderingPrices {
    /// The retail price (Koha: `rrp_tax_included`, `rrp_tax_excluded`).
    pub retail: Taxed,
    /// The estimated cost of one copy (Koha: `ecost_tax_included`, `ecost_tax_excluded`).
    pub estimated: Taxed,
    /// The actual unit price (Koha: `unitprice_tax_included`, `unitprice_tax_excluded`).
    pub unit: Taxed,
    /// The tax on the whole line (Koha: `tax_value_on_ordering`).
    pub tax_value: Amount,
}

/// The stored prices of a line.
///
/// The retail and unit prices are taken as typed on the side the vendor's list prices
/// are on (with tax or without), and the other side is computed from the tax rate. The
/// estimated cost is the retail price less the discount. The tax value uses the unit
/// price, or the estimated cost when the unit price is zero, rounded as the library
/// says. Koha reads a discount of 1 or less as a fraction (1 is 100%); here it is
/// always a percentage (orders.md, item 16).
///
/// Koha: `Koha::Acquisition::Order::populate_with_prices_for_ordering`,
/// `C4::Acquisition::get_rounded_price`.
#[must_use]
pub fn ordering_prices(line: &Ordering) -> OrderingPrices {
    let tax = i128::from(line.tax_rate.ten_thousandths());
    let with_tax = TAX_SCALE + tax;
    let quantity = i128::from(line.quantity);
    let retail = Ratio::whole(line.retail);
    let unit = Ratio::whole(line.unit);
    let estimated = retail.times(kept(line.discount), DISCOUNT_SCALE);
    // The price the tax is taken from: the unit price, or the estimated cost when the
    // unit price is zero (Koha: `$cost_tax_included`, `$cost_tax_excluded`).
    let cost = if line.unit == Amount::ZERO {
        estimated
    } else {
        unit
    };
    let rounded = |price: Ratio| match line.rounding {
        PriceRounding::Exact => price,
        PriceRounding::NearestCent => Ratio::new(price.to_cents(), 1),
    };
    if line.list_includes_tax {
        let without = |price: Ratio| price.times(TAX_SCALE, with_tax);
        let tax_value = match line.rounding {
            // The cost less the cost without tax, in one exact step.
            PriceRounding::Exact => cost.times(tax * quantity, with_tax),
            PriceRounding::NearestCent => Ratio::new(
                (rounded(cost).to_millionths() - rounded(without(cost)).to_millionths()) * quantity,
                1,
            ),
        };
        OrderingPrices {
            retail: taxed(retail, without(retail)),
            estimated: taxed(estimated, without(estimated)),
            unit: taxed(unit, without(unit)),
            tax_value: Amount::clamped(tax_value.to_millionths()),
        }
    } else {
        let with = |price: Ratio| price.times(with_tax, TAX_SCALE);
        let tax_value = rounded(cost).times(quantity * tax, TAX_SCALE);
        OrderingPrices {
            retail: taxed(with(retail), retail),
            estimated: taxed(with(estimated), estimated),
            unit: taxed(with(unit), unit),
            tax_value: Amount::clamped(tax_value.to_millionths()),
        }
    }
}

/// The share of a price left after `discount`, over [`DISCOUNT_SCALE`].
fn kept(discount: Discount) -> i128 {
    DISCOUNT_SCALE - i128::from(discount.ten_thousandths())
}

fn taxed(included: Ratio, excluded: Ratio) -> Taxed {
    Taxed {
        included: Amount::clamped(included.to_millionths()),
        excluded: Amount::clamped(excluded.to_millionths()),
    }
}

/// An exact amount of millionths, `numerator / denominator`, zero or more. The inputs
/// stay small enough for `i128`: an amount below 10¹⁸ times a rate below 10¹⁰ and a
/// discount and tax scale of 10⁶ and 10⁴.
#[derive(Debug, Clone, Copy)]
pub(super) struct Ratio {
    numerator: i128,
    denominator: i128,
}

impl Ratio {
    pub(super) const fn new(numerator: i128, denominator: i128) -> Self {
        Self {
            numerator,
            denominator,
        }
    }

    pub(super) fn whole(amount: Amount) -> Self {
        Self::new(i128::from(amount.millionths()), 1)
    }

    /// The ratio times `by / over`.
    pub(super) const fn times(self, by: i128, over: i128) -> Self {
        Self::new(
            self.numerator.saturating_mul(by),
            self.denominator.saturating_mul(over),
        )
    }

    /// Rounded to the millionth, halves away from zero, as `MariaDB` stores a number in
    /// `decimal(28,6)`.
    pub(super) const fn to_millionths(self) -> i128 {
        rounded(self.numerator, self.denominator)
    }

    /// Rounded to the cent, halves away from zero, in millionths.
    pub(super) const fn to_cents(self) -> i128 {
        rounded(self.numerator, self.denominator.saturating_mul(CENT)) * CENT
    }

    /// Cut down to the cent, in millionths (`Math.floor`).
    const fn cut_to_cents(self) -> i128 {
        self.numerator / self.denominator.saturating_mul(CENT) * CENT
    }
}

/// `numerator / denominator` for a positive denominator and a numerator of zero or more,
/// rounded halves up.
const fn rounded(numerator: i128, denominator: i128) -> i128 {
    (numerator.saturating_mul(2) + denominator) / denominator.saturating_mul(2)
}

#[cfg(test)]
#[path = "order_price_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, super::super::amount::DecimalMark::Point).unwrap()
    }

    fn discount(percent: i64) -> Discount {
        Discount::from_ten_thousandths(percent * 10_000).unwrap()
    }

    #[test]
    fn a_file_s_unit_price_keeps_the_millionths_the_form_cuts() {
        // 33.33 at 10%: the form offers 29.99, a MARC file's line stores 29.997.
        assert_eq!(
            form_prices(amount("33.33"), ExchangeRate::ONE, discount(10)).estimated,
            amount("29.99")
        );
        assert_eq!(
            file_unit_price(amount("33.33"), discount(10)),
            amount("29.997")
        );
        assert_eq!(
            file_unit_price(amount("25.90"), discount(5)),
            amount("24.605")
        );
        assert_eq!(
            file_unit_price(amount("12.00"), Discount::ZERO),
            amount("12.00")
        );
    }

    #[test]
    fn the_form_cuts_the_discounted_price_to_the_cent() {
        let form = form_prices(amount("33.33"), ExchangeRate::ONE, discount(10));
        assert_eq!(form.retail, amount("33.33"));
        assert_eq!(form.estimated, amount("29.99"));
        // Exactly, where Koha's floating point gives 0.62.
        let form = form_prices(amount("0.70"), ExchangeRate::ONE, discount(10));
        assert_eq!(form.estimated, amount("0.63"));
    }

    #[test]
    fn a_foreign_price_is_converted_and_rounded_to_the_cent() {
        let rate = ExchangeRate::from_scaled(512_345).unwrap();
        let form = form_prices(amount("20"), rate, discount(15));
        assert_eq!(form.retail, amount("102.47"));
        assert_eq!(form.replacement, amount("102.47"));
        assert_eq!(form.estimated, amount("87.09"));
    }

    #[test]
    fn prices_without_tax_in_the_list_add_it() {
        let prices = ordering_prices(&Ordering {
            retail: amount("33.33"),
            unit: amount("29.99"),
            discount: discount(10),
            tax_rate: TaxRate::from_ten_thousandths(1_200).unwrap(),
            quantity: 3,
            list_includes_tax: false,
            rounding: PriceRounding::Exact,
        });
        assert_eq!(prices.estimated.excluded, amount("29.997"));
        assert_eq!(prices.estimated.included, amount("33.59664"));
        assert_eq!(prices.unit.included, amount("33.5888"));
        assert_eq!(prices.tax_value, amount("10.7964"));
    }

    #[test]
    fn prices_with_tax_in_the_list_take_it_out() {
        let prices = ordering_prices(&Ordering {
            retail: amount("100"),
            unit: Amount::ZERO,
            discount: discount(0),
            tax_rate: TaxRate::from_ten_thousandths(1_200).unwrap(),
            quantity: 2,
            list_includes_tax: true,
            rounding: PriceRounding::NearestCent,
        });
        assert_eq!(prices.retail.excluded, amount("89.285714"));
        assert_eq!(prices.estimated.included, amount("100"));
        // 100 less 89.29, twice.
        assert_eq!(prices.tax_value, amount("21.42"));
    }
}
