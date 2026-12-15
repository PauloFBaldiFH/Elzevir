// SPDX-License-Identifier: GPL-3.0-or-later
//! The stored prices of order lines against Koha's, recorded by
//! `tools/koha-parity/order_prices.pl`, and the order form's prices against Koha's
//! `acq.js`, recorded by `tools/koha-parity/order_form_prices.cjs`
//! (docs/specs/acquisitions/orders.md, item 16).

use super::*;
use crate::acquisitions::amount::{DecimalMark, parse_scaled};
use crate::acquisitions::fund::{FundId, FundNode};
use crate::acquisitions::totals::{Balance, FundValues, LineCost, LineState, Price, fund_totals};

/// The recording of stored prices.
const ORACLE: &str = include_str!("../../tests/data/koha-order-prices-oracle.tsv");
/// The recording of the form's prices.
const FORM: &str = include_str!("../../tests/data/koha-order-form-prices.tsv");

/// The lines of `recording` that start with `kind`, split at tabs, without the kind.
fn recorded<'a>(recording: &'a str, kind: &'a str) -> impl Iterator<Item = Vec<&'a str>> + 'a {
    recording
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
        .map(|fields| fields[1..].to_vec())
}

fn amount(text: &str) -> Amount {
    Amount::from_millionths(parse_scaled(text, 6, DecimalMark::Point, i64::MAX).unwrap()).unwrap()
}

fn discount(text: &str) -> Discount {
    Discount::parse(text, DecimalMark::Point).unwrap().unwrap()
}

fn tax_rate(fraction: &str) -> TaxRate {
    TaxRate::from_ten_thousandths(parse_scaled(fraction, 4, DecimalMark::Point, i64::MAX).unwrap())
        .unwrap()
}

/// Whether Koha reads `typed` as a fraction rather than a percentage: a discount above
/// zero and at most 1 (orders.md, item 16).
fn read_as_fraction(typed: &str) -> bool {
    let discount = discount(typed).ten_thousandths();
    discount > 0 && discount <= 10_000
}

/// The inputs by number: retail price, estimated cost, unit price as typed, discount,
/// tax rate, quantity.
fn inputs() -> Vec<Vec<&'static str>> {
    recorded(ORACLE, "input")
        .map(|fields| fields[1..].to_vec())
        .collect()
}

/// The line `input` makes, as `addorder.pl` receives it.
fn ordering(input: &[&str], list_includes_tax: bool, rounding: PriceRounding) -> Ordering {
    let [retail, estimated, unit, typed, tax, quantity] = input else {
        panic!("bad input {input:?}");
    };
    Ordering {
        retail: amount(retail),
        unit: amount(if unit.is_empty() { estimated } else { unit }),
        discount: discount(typed),
        tax_rate: tax_rate(tax),
        quantity: quantity.parse().unwrap(),
        list_includes_tax,
        rounding,
    }
}

fn rounding(text: &str) -> PriceRounding {
    if text == "nearest_cent" {
        PriceRounding::NearestCent
    } else {
        PriceRounding::Exact
    }
}

#[test]
fn stored_prices_are_koha_s() {
    let inputs = inputs();
    assert_eq!(inputs.len(), 14);
    let mut compared = 0;
    for fields in recorded(ORACLE, "line") {
        let [included, rounded, number, stored @ ..] = &fields[..] else {
            panic!("bad line {fields:?}");
        };
        let input = &inputs[number.parse::<usize>().unwrap() - 1];
        let line = ordering(input, *included == "1", rounding(rounded));
        let prices = ordering_prices(&line);
        let koha = stored[7..]
            .iter()
            .map(|text| amount(text))
            .collect::<Vec<_>>();
        let [
            retail_in,
            retail_out,
            estimated_in,
            estimated_out,
            unit_in,
            unit_out,
            tax,
        ] = koha[..]
        else {
            panic!("bad prices {stored:?}");
        };
        let found = (prices.retail, prices.unit, prices.tax_value);
        let expected = (
            Taxed {
                included: retail_in,
                excluded: retail_out,
            },
            Taxed {
                included: unit_in,
                excluded: unit_out,
            },
            tax,
        );
        assert_eq!(found, expected, "{fields:?}");
        let estimated = Taxed {
            included: estimated_in,
            excluded: estimated_out,
        };
        if read_as_fraction(input[3]) {
            // Koha took 0.5 as 50% and 1 as 100%; the percentage is kept here.
            assert_ne!(prices.estimated, estimated, "{fields:?}");
        } else {
            assert_eq!(prices.estimated, estimated, "{fields:?}");
        }
        compared += 1;
    }
    assert_eq!(compared, 56);
}

#[test]
fn each_fund_orders_what_koha_orders() {
    let inputs = inputs();
    let mut compared = 0;
    for fields in recorded(ORACLE, "ordered") {
        let [included, rounded, fund_tax, expected] = &fields[..] else {
            panic!("bad line {fields:?}");
        };
        let fund = FundId(1);
        let lines = inputs
            .iter()
            .filter(|input| !read_as_fraction(input[3]))
            .map(|input| {
                let line = ordering(input, *included == "1", rounding(rounded));
                let prices = ordering_prices(&line);
                LineCost {
                    fund,
                    quantity: i64::from(line.quantity),
                    state: LineState::Ordered,
                    estimated: Price {
                        tax_included: Some(prices.estimated.included.millionths()),
                        tax_excluded: Some(prices.estimated.excluded.millionths()),
                    },
                    unit: Price::default(),
                }
            })
            .collect::<Vec<_>>();
        let values = FundValues {
            include_tax: *fund_tax == "included",
            rounding: rounding(rounded),
        };
        let funds = [FundNode {
            id: fund,
            parent: None,
            allocated: Amount::ZERO,
        }];
        let ordered = fund_totals(&funds, &lines, &[], values)[&fund].own.ordered;
        // Koha's total also holds the two lines whose discount it read as a fraction.
        let fraction_lines = inputs
            .iter()
            .filter(|input| read_as_fraction(input[3]))
            .map(|input| {
                let ordering = ordering(input, *included == "1", rounding(rounded));
                koha_fraction_estimate(&fields, input, ordering)
            })
            .fold(Balance::ZERO, |sum, cost| sum + cost);
        assert_eq!(
            ordered + fraction_lines,
            Balance::from_millionths(amount(expected).millionths().into()),
            "{fields:?}"
        );
        compared += 1;
    }
    assert_eq!(compared, 8);
}

/// What Koha's fund counts for a line whose discount it read as a fraction: its stored
/// estimated cost on the side summed, rounded as summed, times the quantity.
fn koha_fraction_estimate(fields: &[&str], input: &[&str], line: Ordering) -> Balance {
    let number = inputs().iter().position(|other| other == input).unwrap() + 1;
    let stored = recorded(ORACLE, "line")
        .find(|line| line[0] == fields[0] && line[1] == fields[1] && line[2] == number.to_string())
        .unwrap();
    let side = if fields[2] == "included" { 12 } else { 13 };
    let cost = PriceRounding::round(line.rounding, amount(stored[side]).millionths().into());
    Balance::from_millionths(cost * i128::from(line.quantity))
}

/// Where the browser's floating point cuts the estimated cost a cent low: list price,
/// discount, and the exact cut the Elzevir offers (orders.md, item 16).
const FLOAT_MISSES: [(&str, &str, &str); 5] = [
    ("0.70", "10", "0.63"),
    ("0.58", "50", "0.29"),
    ("1.14", "50", "0.57"),
    ("1.40", "10", "1.26"),
    ("1.64", "25", "1.23"),
];

#[test]
fn the_form_offers_koha_s_prices() {
    let mut compared = 0;
    for fields in recorded(FORM, "form") {
        let [
            list,
            rate,
            typed,
            _quantity,
            retail,
            replacement,
            estimated,
            _total,
        ] = &fields[..]
        else {
            panic!("bad line {fields:?}");
        };
        let rate =
            ExchangeRate::from_scaled(parse_scaled(rate, 5, DecimalMark::Point, i64::MAX).unwrap())
                .unwrap();
        let form = form_prices(amount(list), rate, discount(typed));
        assert_eq!(form.retail, amount(retail), "{fields:?}");
        assert_eq!(form.replacement, amount(replacement), "{fields:?}");
        let miss = FLOAT_MISSES
            .iter()
            .find(|(price, percent, _)| price == list && percent == typed);
        let wanted = miss.map_or(*estimated, |(_, _, exact)| *exact);
        assert_eq!(form.estimated, amount(wanted), "{fields:?}");
        compared += 1;
    }
    assert_eq!(compared, 24);
}
