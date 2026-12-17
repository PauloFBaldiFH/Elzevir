// SPDX-License-Identifier: GPL-3.0-or-later
//! The prices of a receipt (docs/specs/acquisitions/receiving.md, item 13).
//!
//! The receiving form offers a unit price ([`offered_price`]), staff confirm or change
//! it, possibly as an invoice price in another currency ([`invoice_price`]), and
//! [`receiving_prices`] computes what the received line stores: its unit price with and
//! without tax and the tax value on receiving (Koha:
//! `Koha::Acquisition::Order::populate_with_prices_for_receiving`). A receipt in part
//! splits the line, and both lines have their tax values computed again for their
//! quantities ([`ordering_tax_value`], [`receiving_tax_value`]; Koha:
//! `C4::Acquisition::ModReceiveOrder`). Every value is computed exactly and rounded once,
//! to the millionth or, where Koha's page shows a price, to the cent.

use super::amount::Amount;
use super::currency::{ExchangeRate, RATE_SCALE};
use super::order_price::{Ratio, TAX_SCALE, Taxed};
use super::rate::TaxRate;
use super::totals::PriceRounding;

/// The unit price the receiving form offers, to the cent: the line's actual unit price,
/// or its estimated cost when the line has none, with tax when the vendor's invoice
/// prices include tax and without otherwise.
///
/// Koha: `orderreceive.tt` (`format_price` of `unit_price_tax_included` or
/// `ecost_tax_included`, or their tax-excluded twins).
#[must_use]
pub fn offered_price(unit: Taxed, estimated: Taxed, invoice_includes_tax: bool) -> Amount {
    let (unit, estimated) = if invoice_includes_tax {
        (unit.included, estimated.included)
    } else {
        (unit.excluded, estimated.excluded)
    };
    let offered = if unit == Amount::ZERO {
        estimated
    } else {
        unit
    };
    Amount::clamped(Ratio::whole(offered).to_cents())
}

/// The unit price in the library's currency for `invoice_price`, a price in a currency
/// worth `rate`: the product rounded to the cent, halves away from zero.
///
/// Koha computes it in the browser with floating point (`toFixed(2)`), which can miss a
/// half cent; here it is exact.
///
/// Koha: `orderreceive.tt` `_update_unitprice`.
#[must_use]
pub fn invoice_price(invoice_price: Amount, rate: ExchangeRate) -> Amount {
    let converted = Ratio::new(
        i128::from(invoice_price.millionths()) * i128::from(rate.scaled()),
        i128::from(RATE_SCALE),
    );
    Amount::clamped(converted.to_cents())
}

/// What a receipt's prices are computed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Receiving {
    /// The unit price as typed, in the library's currency (Koha: `unitprice`).
    pub typed: Amount,
    /// The line's estimated cost of one copy (Koha: `ecost_tax_included`,
    /// `ecost_tax_excluded`).
    pub estimated: Taxed,
    /// The tax rate on receiving (Koha: `tax_rate_on_receiving`).
    pub tax_rate: TaxRate,
    /// The copies received.
    pub quantity: u16,
    /// Whether the vendor's invoice prices include tax (Koha: `invoiceincgst`).
    pub invoice_includes_tax: bool,
    /// How prices are rounded before the tax value is computed (Koha:
    /// `OrderPriceRounding`).
    pub rounding: PriceRounding,
}

/// What a received line stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReceivingPrices {
    /// The unit price as kept: the typed one, or the exact estimated cost when the typed
    /// one rounds to the same cent (Koha: `unitprice`).
    pub price: Amount,
    /// The unit price with and without tax (Koha: `unitprice_tax_included`,
    /// `unitprice_tax_excluded`).
    pub unit: Taxed,
    /// The tax on the copies received (Koha: `tax_value_on_receiving`).
    pub tax_value: Amount,
}

/// The stored prices of a receipt.
///
/// A typed price that rounds to the same cent as the estimated cost, on the side the
/// invoice prices are on, is replaced by the exact estimated cost, so receiving at the
/// offered price keeps the line's millionths (Koha's "trick for unitprice"). The price
/// is taken as typed on that side and the other side is computed from the tax rate. The
/// tax value is the copies received times the unit price without tax, rounded as the
/// library says, times the tax rate.
///
/// Koha: `Koha::Acquisition::Order::populate_with_prices_for_receiving`,
/// `C4::Acquisition::get_rounded_price`.
#[must_use]
pub fn receiving_prices(receipt: &Receiving) -> ReceivingPrices {
    let tax = i128::from(receipt.tax_rate.ten_thousandths());
    let with_tax = TAX_SCALE + tax;
    let estimated = if receipt.invoice_includes_tax {
        receipt.estimated.included
    } else {
        receipt.estimated.excluded
    };
    let price = if same_cent(receipt.typed, estimated) {
        estimated
    } else {
        receipt.typed
    };
    let kept = Ratio::whole(price);
    let (included, excluded) = if receipt.invoice_includes_tax {
        (kept, kept.times(TAX_SCALE, with_tax))
    } else {
        (kept.times(with_tax, TAX_SCALE), kept)
    };
    ReceivingPrices {
        price,
        unit: Taxed {
            included: Amount::clamped(included.to_millionths()),
            excluded: Amount::clamped(excluded.to_millionths()),
        },
        tax_value: tax_value(
            excluded,
            receipt.tax_rate,
            receipt.quantity,
            receipt.rounding,
        ),
    }
}

/// The tax value on ordering of a line of `quantity` copies whose estimated cost without
/// tax is `estimated_excluded`, as a receipt computes it again for both lines of a split.
///
/// Koha: `C4::Acquisition::ModReceiveOrder` (`tax_value_on_ordering`).
#[must_use]
pub fn ordering_tax_value(
    estimated_excluded: Amount,
    tax_rate: TaxRate,
    quantity: u16,
    rounding: PriceRounding,
) -> Amount {
    tax_value(
        Ratio::whole(estimated_excluded),
        tax_rate,
        quantity,
        rounding,
    )
}

/// The tax value on receiving of a line of `quantity` copies whose stored unit price
/// without tax is `unit_excluded`, as a receipt in part computes it again for the line
/// that keeps the copies still awaited.
///
/// Koha: `C4::Acquisition::ModReceiveOrder` (`tax_value_on_receiving`).
#[must_use]
pub fn receiving_tax_value(
    unit_excluded: Amount,
    tax_rate: TaxRate,
    quantity: u16,
    rounding: PriceRounding,
) -> Amount {
    tax_value(Ratio::whole(unit_excluded), tax_rate, quantity, rounding)
}

/// `quantity` times `price` rounded as `rounding` says, times `tax_rate`.
fn tax_value(price: Ratio, tax_rate: TaxRate, quantity: u16, rounding: PriceRounding) -> Amount {
    let rounded = match rounding {
        PriceRounding::Exact => price,
        PriceRounding::NearestCent => Ratio::new(price.to_cents(), 1),
    };
    let factor = i128::from(quantity) * i128::from(tax_rate.ten_thousandths());
    Amount::clamped(rounded.times(factor, TAX_SCALE).to_millionths())
}

/// Whether `typed` and `estimated` round to the same cent (Koha:
/// `Koha::Number::Price->round`).
fn same_cent(typed: Amount, estimated: Amount) -> bool {
    Ratio::whole(typed).to_cents() == Ratio::whole(estimated).to_cents()
}

#[cfg(test)]
#[path = "receiving_price_oracle.rs"]
mod oracle;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisitions::amount::DecimalMark;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, DecimalMark::Point).unwrap()
    }

    fn taxed(included: &str, excluded: &str) -> Taxed {
        Taxed {
            included: amount(included),
            excluded: amount(excluded),
        }
    }

    fn rate(ten_thousandths: i64) -> TaxRate {
        TaxRate::from_ten_thousandths(ten_thousandths).unwrap()
    }

    fn receipt(typed: &str, quantity: u16, invoice_includes_tax: bool) -> Receiving {
        Receiving {
            typed: amount(typed),
            estimated: taxed("33.59664", "29.997"),
            tax_rate: rate(1_200),
            quantity,
            invoice_includes_tax,
            rounding: PriceRounding::Exact,
        }
    }

    #[test]
    fn the_form_offers_the_unit_price_or_else_the_estimated_cost_to_the_cent() {
        let estimated = taxed("33.59664", "29.997");
        assert_eq!(
            offered_price(taxed("0", "0"), estimated, true),
            amount("33.60")
        );
        assert_eq!(
            offered_price(taxed("0", "0"), estimated, false),
            amount("30.00")
        );
        let unit = taxed("33.5888", "29.99");
        assert_eq!(offered_price(unit, estimated, true), amount("33.59"));
        assert_eq!(offered_price(unit, estimated, false), amount("29.99"));
    }

    #[test]
    fn a_price_in_another_currency_is_converted_to_the_cent() {
        let rate = ExchangeRate::from_scaled(512_345).unwrap();
        assert_eq!(invoice_price(amount("20"), rate), amount("102.47"));
        assert_eq!(invoice_price(amount("0.1"), rate), amount("0.51"));
        assert_eq!(
            invoice_price(amount("7.5"), ExchangeRate::ONE),
            amount("7.50")
        );
    }

    #[test]
    fn the_offered_price_keeps_the_estimated_cost_s_millionths() {
        let prices = receiving_prices(&receipt("30.00", 3, false));
        assert_eq!(prices.price, amount("29.997"));
        assert_eq!(prices.unit.excluded, amount("29.997"));
        assert_eq!(prices.unit.included, amount("33.59664"));
        // 3 × 29.997 × 0.12.
        assert_eq!(prices.tax_value, amount("10.79892"));
        let prices = receiving_prices(&receipt("33.60", 1, true));
        assert_eq!(prices.price, amount("33.59664"));
        assert_eq!(prices.unit.excluded, amount("29.997"));
    }

    #[test]
    fn another_price_is_kept_as_typed() {
        let prices = receiving_prices(&receipt("30.01", 2, false));
        assert_eq!(prices.price, amount("30.01"));
        assert_eq!(prices.unit.included, amount("33.6112"));
        assert_eq!(prices.tax_value, amount("7.2024"));
        let prices = receiving_prices(&receipt("40", 2, true));
        assert_eq!(prices.unit.included, amount("40"));
        // 40 / 1.12.
        assert_eq!(prices.unit.excluded, amount("35.714286"));
        // 2 × 40 / 1.12 × 0.12, exactly.
        assert_eq!(prices.tax_value, amount("8.571429"));
    }

    #[test]
    fn rounding_to_the_cent_rounds_the_price_before_the_tax() {
        let prices = receiving_prices(&Receiving {
            rounding: PriceRounding::NearestCent,
            ..receipt("40", 2, true)
        });
        // 2 × 35.71 × 0.12.
        assert_eq!(prices.tax_value, amount("8.5704"));
        assert_eq!(prices.unit.excluded, amount("35.714286"));
    }

    #[test]
    fn a_split_computes_both_tax_values_again_for_its_quantity() {
        let excluded = amount("29.997");
        assert_eq!(
            ordering_tax_value(excluded, rate(1_200), 3, PriceRounding::Exact),
            amount("10.79892")
        );
        assert_eq!(
            ordering_tax_value(excluded, rate(1_200), 3, PriceRounding::NearestCent),
            amount("10.80")
        );
        assert_eq!(
            receiving_tax_value(amount("35.714286"), rate(0), 2, PriceRounding::Exact),
            Amount::ZERO
        );
    }
}
