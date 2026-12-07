// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund totals against Koha's, recorded by `tools/koha-parity/fund_totals.pl`
//! (docs/specs/acquisitions/budgets.md, items 17 to 19).

use super::*;
use crate::acquisitions::amount::{DecimalMark, parse_scaled};

/// The recording.
const ORACLE: &str = include_str!("../../tests/data/koha-fund-totals-oracle.tsv");

/// The recorded lines that start with `kind`, split at tabs, without the kind.
fn recorded(kind: &str) -> impl Iterator<Item = Vec<&'static str>> + '_ {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
        .map(|fields| fields[1..].to_vec())
}

/// A recorded decimal, which may be negative, in millionths.
fn millionths(text: &str) -> i64 {
    let (sign, digits) = text.strip_prefix('-').map_or((1, text), |rest| (-1, rest));
    sign * parse_scaled(digits, 6, DecimalMark::Point, i64::MAX).unwrap()
}

/// A recorded decimal, or `None` for `-` (NULL).
fn known(text: &str) -> Option<i64> {
    (text != "-").then(|| millionths(text))
}

fn fund(text: &str) -> Option<FundId> {
    (text != "-").then(|| FundId(text.parse().unwrap()))
}

fn funds() -> Vec<FundNode> {
    recorded("fund")
        .map(|fields| FundNode {
            id: fund(fields[0]).unwrap(),
            parent: fund(fields[1]),
            allocated: Amount::from_millionths(millionths(fields[2])).unwrap(),
        })
        .collect()
}

fn lines() -> Vec<LineCost> {
    recorded("line")
        .map(|fields| {
            let [fund_number, quantity, received, cancelled, costs @ ..] = &fields[..] else {
                panic!("bad line {fields:?}");
            };
            let state = if *cancelled == "1" {
                LineState::Cancelled
            } else if *received == "0" {
                LineState::Ordered
            } else {
                LineState::Received
            };
            let price = |included: &str, excluded: &str| Price {
                tax_included: known(included),
                tax_excluded: known(excluded),
            };
            LineCost {
                fund: fund(fund_number).unwrap(),
                quantity: quantity.parse().unwrap(),
                state,
                estimated: price(costs[0], costs[1]),
                unit: price(costs[2], costs[3]),
            }
        })
        .collect()
}

fn invoices() -> Vec<InvoiceCost> {
    let mut invoices: Vec<InvoiceCost> = recorded("invoice")
        .map(|fields| InvoiceCost {
            closed: fields[1] == "1",
            shipping: fund(fields[2]).zip(known(fields[3])),
            adjustments: Vec::new(),
        })
        .collect();
    for fields in recorded("adjustment") {
        let invoice: usize = fields[0].parse().unwrap();
        invoices[invoice - 1].adjustments.push(AdjustmentCost {
            fund: fund(fields[1]),
            amount: millionths(fields[2]),
            encumber_while_open: fields[3] == "1",
        });
    }
    invoices
}

#[test]
fn each_fund_and_subtree_sums_as_koha_does() {
    let (funds, lines, invoices) = (funds(), lines(), invoices());
    assert_eq!((funds.len(), lines.len(), invoices.len()), (6, 13, 4));
    let mut compared = 0;
    for fields in recorded("totals") {
        let [tax, rounding, fund_number, expected @ ..] = &fields[..] else {
            panic!("bad line {fields:?}");
        };
        let values = FundValues {
            include_tax: *tax == "included",
            rounding: if *rounding == "nearest_cent" {
                PriceRounding::NearestCent
            } else {
                PriceRounding::Exact
            },
        };
        let totals = fund_totals(&funds, &lines, &invoices, values);
        let sums = &totals[&fund(fund_number).unwrap()];
        let found = [
            sums.own.ordered,
            sums.own.spent,
            sums.subtree.ordered,
            sums.subtree.spent,
        ];
        let expected = expected
            .iter()
            .map(|text| Balance::from_millionths(millionths(text).into()));
        assert!(
            found.into_iter().eq(expected),
            "fund {fund_number}, tax {tax}, {rounding}: {found:?} against {fields:?}"
        );
        compared += 1;
    }
    assert_eq!(compared, 24);
}

#[test]
fn prices_round_to_the_cent_as_mariadb_casts_them() {
    let mut compared = 0;
    for fields in recorded("cast") {
        let rounded = PriceRounding::NearestCent.round(millionths(fields[0]).into());
        assert_eq!(rounded, i128::from(millionths(fields[1])), "{fields:?}");
        compared += 1;
    }
    assert_eq!(compared, 13);
}
