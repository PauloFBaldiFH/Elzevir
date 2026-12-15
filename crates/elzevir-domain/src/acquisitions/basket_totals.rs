// SPDX-License-Identifier: GPL-3.0-or-later
//! The totals of a basket's lines, as Koha's basket page sums them
//! (docs/specs/acquisitions/orders.md, item 24): each line's cost of one copy, rounded as
//! the library says, times its copies, with and without tax, and its tax, for the whole
//! basket and for each tax rate.

use super::amount::Amount;
use super::order_line::LineStatus;
use super::order_price::Taxed;
use super::rate::TaxRate;
use super::totals::{Balance, PriceRounding};

/// What a basket's totals read from one line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineSum {
    /// How many copies.
    pub quantity: u16,
    /// Where it stands; a cancelled line counts nowhere.
    pub status: LineStatus,
    /// The unit price used, with and without tax.
    pub unit: Taxed,
    /// The estimated cost of one copy, with and without tax.
    pub estimated: Taxed,
    /// The tax rate.
    pub tax_rate: TaxRate,
    /// The tax on the whole line.
    pub tax_value: Amount,
}

/// What one line costs: its copies at its unit price, with and without tax.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LineTotal {
    /// With tax.
    pub included: Balance,
    /// Without tax.
    pub excluded: Balance,
}

/// The sums of a group of lines.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sums {
    /// How many copies.
    pub quantity: u32,
    /// The lines' totals without tax.
    pub tax_excluded: Balance,
    /// Their tax.
    pub tax_value: Balance,
    /// Their totals with tax.
    pub tax_included: Balance,
}

/// A basket's totals: the whole basket, and each tax rate in increasing order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BasketTotals {
    /// Every line that is not cancelled.
    pub all: Sums,
    /// The lines of each tax rate.
    pub by_rate: Vec<(TaxRate, Sums)>,
}

/// The cost of one copy used for the total: the unit price, or the estimated cost when
/// the unit price is zero, as Perl's `||` reads it.
fn cost(unit: Amount, estimated: Amount) -> Amount {
    if unit == Amount::ZERO {
        estimated
    } else {
        unit
    }
}

/// What `line` costs: its rounded cost of one copy times its copies.
///
/// Koha: `acqui/basket.pl` `get_order_infos`, `get_rounded_price($cost) * quantity`.
#[must_use]
pub fn line_total(line: &LineSum, rounding: PriceRounding) -> LineTotal {
    let times = |unit: Amount, estimated: Amount| {
        let one = rounding.round(Balance::from(cost(unit, estimated)).millionths());
        Balance::from_millionths(one.saturating_mul(i128::from(line.quantity)))
    };
    LineTotal {
        included: times(line.unit.included, line.estimated.included),
        excluded: times(line.unit.excluded, line.estimated.excluded),
    }
}

/// The totals of `lines`, cancelled ones left out. The tax of each rate's group adds
/// the lines' tax rounded as the library says, and the basket's adds it unrounded, as
/// Koha's page does.
///
/// Koha: `acqui/basket.pl` (`book_foot_loop`, `total_tax_excluded`,
/// `total_tax_included`, `total_tax_value`), whose `GetOrders` leaves cancelled lines out.
#[must_use]
pub fn basket_totals(lines: &[LineSum], rounding: PriceRounding) -> BasketTotals {
    let mut totals = BasketTotals::default();
    for line in lines
        .iter()
        .filter(|line| line.status != LineStatus::Cancelled)
    {
        let total = line_total(line, rounding);
        let tax = Balance::from(line.tax_value);
        add(&mut totals.all, line.quantity, total, tax);
        let rounded = Balance::from_millionths(rounding.round(tax.millionths()));
        let at = match totals
            .by_rate
            .binary_search_by_key(&line.tax_rate, |(rate, _)| *rate)
        {
            Ok(at) => at,
            Err(at) => {
                totals.by_rate.insert(at, (line.tax_rate, Sums::default()));
                at
            }
        };
        if let Some((_, sums)) = totals.by_rate.get_mut(at) {
            add(sums, line.quantity, total, rounded);
        }
    }
    totals
}

fn add(sums: &mut Sums, quantity: u16, total: LineTotal, tax: Balance) {
    sums.quantity = sums.quantity.saturating_add(u32::from(quantity));
    sums.tax_excluded = sums.tax_excluded + total.excluded;
    sums.tax_included = sums.tax_included + total.included;
    sums.tax_value = sums.tax_value + tax;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::acquisitions::amount::DecimalMark;

    fn amount(text: &str) -> Amount {
        Amount::parse(text, DecimalMark::Point).unwrap()
    }

    fn line(quantity: u16, unit: [&str; 2], rate: i64, tax: &str) -> LineSum {
        LineSum {
            quantity,
            status: LineStatus::New,
            unit: Taxed {
                included: amount(unit[0]),
                excluded: amount(unit[1]),
            },
            estimated: Taxed {
                included: amount("1"),
                excluded: amount("1"),
            },
            tax_rate: TaxRate::from_ten_thousandths(rate).unwrap(),
            tax_value: amount(tax),
        }
    }

    fn money(text: &str) -> Balance {
        Balance::from(amount(text))
    }

    #[test]
    fn a_line_costs_its_rounded_unit_price_times_its_copies() {
        let half = line(3, ["10.005", "9.5285"], 500, "1.4295");
        let exact = line_total(&half, PriceRounding::Exact);
        assert_eq!(exact.included, money("30.015"));
        assert_eq!(exact.excluded, money("28.5855"));
        let cents = line_total(&half, PriceRounding::NearestCent);
        assert_eq!(cents.included, money("30.03"));
        assert_eq!(cents.excluded, money("28.59"));
        // A unit price of zero falls back to the estimated cost, as Perl's `||`.
        let free = LineSum {
            unit: Taxed {
                included: Amount::ZERO,
                excluded: Amount::ZERO,
            },
            ..half
        };
        assert_eq!(line_total(&free, PriceRounding::Exact).included, money("3"));
    }

    #[test]
    fn the_basket_sums_every_line_but_cancelled_ones_by_tax_rate() {
        let lines = [
            line(2, ["10.50", "10"], 500, "1.005"),
            line(1, ["20", "20"], 0, "0"),
            line(1, ["5.25", "5"], 500, "0.25"),
            LineSum {
                status: LineStatus::Cancelled,
                ..line(9, ["99", "99"], 500, "9")
            },
        ];
        let totals = basket_totals(&lines, PriceRounding::NearestCent);
        assert_eq!(totals.all.quantity, 4);
        assert_eq!(totals.all.tax_included, money("46.25"));
        assert_eq!(totals.all.tax_excluded, money("45"));
        // The basket's tax is not rounded; each rate's is.
        assert_eq!(totals.all.tax_value, money("1.255"));
        let rates: Vec<i64> = totals
            .by_rate
            .iter()
            .map(|(rate, _)| rate.ten_thousandths())
            .collect();
        assert_eq!(rates, [0, 500]);
        let five = totals.by_rate[1].1;
        assert_eq!(five.quantity, 3);
        assert_eq!(five.tax_value, money("1.26"));
        assert_eq!(five.tax_included, money("26.25"));
        assert_eq!(
            basket_totals(&[], PriceRounding::Exact),
            BasketTotals::default()
        );
    }
}
