// SPDX-License-Identifier: GPL-3.0-or-later
//! The prices of receipts against Koha's, recorded by
//! `tools/koha-parity/receiving_prices.pl` (docs/specs/acquisitions/receiving.md,
//! item 13).

use super::*;
use crate::acquisitions::amount::{DecimalMark, parse_scaled};

/// The recording.
const ORACLE: &str = include_str!("../../tests/data/koha-receiving-prices-oracle.tsv");

/// The columns of a recorded row, after its keys, in the order printed.
const COLUMNS: [&str; 14] = [
    "quantity",
    "quantityreceived",
    "orderstatus",
    "unitprice",
    "unitprice_tax_included",
    "unitprice_tax_excluded",
    "tax_rate_on_receiving",
    "tax_value_on_receiving",
    "ecost_tax_included",
    "ecost_tax_excluded",
    "tax_rate_on_ordering",
    "tax_value_on_ordering",
    "invoice_unitprice",
    "invoice_currency",
];

/// The lines of the recording that start with `kind`, split at tabs, without the kind.
fn recorded(kind: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    ORACLE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split('\t').collect::<Vec<_>>())
        .filter(move |fields| fields.first() == Some(&kind))
        .map(|fields| fields.get(1..).unwrap().to_vec())
}

fn amount(text: &str) -> Amount {
    Amount::from_millionths(parse_scaled(text, 6, DecimalMark::Point, i64::MAX).unwrap()).unwrap()
}

fn tax_rate(fraction: &str) -> TaxRate {
    TaxRate::from_ten_thousandths(parse_scaled(fraction, 4, DecimalMark::Point, i64::MAX).unwrap())
        .unwrap()
}

fn rounding(text: &str) -> PriceRounding {
    if text == "nearest_cent" {
        PriceRounding::NearestCent
    } else {
        PriceRounding::Exact
    }
}

/// One stored row of `aqorders`.
#[derive(Debug, Clone)]
struct Row {
    /// Invoice prices include tax, rounding, input number, receipt number.
    case: (String, String, String, String),
    /// Whether it is the line itself rather than one split from it.
    line: bool,
    /// `same` or `other`.
    fund: String,
    columns: Vec<&'static str>,
}

impl Row {
    fn get(&self, column: &str) -> &'static str {
        let at = COLUMNS.iter().position(|name| *name == column).unwrap();
        self.columns.get(at).unwrap()
    }

    fn amount(&self, column: &str) -> Amount {
        amount(self.get(column))
    }

    fn quantity(&self) -> u16 {
        self.get("quantity").parse().unwrap()
    }
}

fn rows() -> Vec<Row> {
    recorded("row")
        .map(|fields| {
            let [included, rounding, number, step, role, fund, columns @ ..] = fields.as_slice()
            else {
                panic!("bad row {fields:?}");
            };
            assert_eq!(columns.len(), COLUMNS.len(), "{fields:?}");
            Row {
                case: (
                    (*included).to_owned(),
                    (*rounding).to_owned(),
                    (*number).to_owned(),
                    (*step).to_owned(),
                ),
                line: *role == "line",
                fund: (*fund).to_owned(),
                columns: columns.to_vec(),
            }
        })
        .collect()
}

/// One recorded receipt with the rows before and after it.
struct Receipt {
    included: bool,
    rounding: PriceRounding,
    standing: bool,
    /// As in the input: `offer`, `invoice:<price>` or a price.
    price: &'static str,
    tax_rate: TaxRate,
    copies: u16,
    fund: &'static str,
    /// The unit price the page sent.
    typed: Amount,
    /// The line before the receipt.
    before: Row,
    /// The line after it.
    after: Row,
    /// The line split from it, when the receipt split it.
    split: Option<Row>,
}

fn receipts() -> Vec<Receipt> {
    let inputs: Vec<Vec<&str>> = recorded("input").collect();
    let rows = rows();
    let at = |case: &(String, String, String, String)| -> Vec<Row> {
        rows.iter()
            .filter(|row| &row.case == case)
            .cloned()
            .collect()
    };
    recorded("typed")
        .map(|fields| {
            let [included, rounding_text, number, step, typed] = fields.as_slice() else {
                panic!("bad typed {fields:?}");
            };
            let input = inputs
                .iter()
                .find(|input| input.first() == Some(number))
                .unwrap();
            let step_number: usize = step.parse().unwrap();
            let [price, tax, copies, fund] = input
                .get(8 + step_number - 1)
                .unwrap()
                .split('|')
                .collect::<Vec<_>>()[..]
            else {
                panic!("bad receipt {input:?}");
            };
            let key = |step: usize| {
                (
                    (*included).to_owned(),
                    (*rounding_text).to_owned(),
                    (*number).to_owned(),
                    step.to_string(),
                )
            };
            let before = at(&key(step_number - 1));
            let after = at(&key(step_number));
            let splits_before = before.iter().filter(|row| !row.line).count();
            let split = after
                .iter()
                .filter(|row| !row.line)
                .nth(splits_before)
                .cloned();
            Receipt {
                included: *included == "1",
                rounding: rounding(rounding_text),
                standing: input.get(7) == Some(&"1"),
                price,
                tax_rate: tax_rate(tax),
                copies: copies.parse().unwrap(),
                fund,
                typed: amount(typed),
                before: before.iter().find(|row| row.line).cloned().unwrap(),
                after: after.iter().find(|row| row.line).cloned().unwrap(),
                split,
            }
        })
        .collect()
}

fn taxed(row: &Row, included: &str, excluded: &str) -> Taxed {
    Taxed {
        included: row.amount(included),
        excluded: row.amount(excluded),
    }
}

#[test]
fn the_recording_has_every_case() {
    let receipts = receipts();
    // 16 receipts, for two vendors and two roundings.
    assert_eq!(receipts.len(), 64);
    assert!(receipts.iter().any(|receipt| receipt.split.is_none()));
    assert!(receipts.iter().any(|receipt| receipt.standing));
}

#[test]
fn the_page_offers_koha_s_price() {
    let rate: i64 = parse_scaled(
        recorded("rate").next().unwrap().first().unwrap(),
        5,
        DecimalMark::Point,
        i64::MAX,
    )
    .unwrap();
    let rate = ExchangeRate::from_scaled(rate).unwrap();
    for receipt in receipts() {
        let expected = if receipt.price == "offer" {
            offered_price(
                taxed(
                    &receipt.before,
                    "unitprice_tax_included",
                    "unitprice_tax_excluded",
                ),
                taxed(&receipt.before, "ecost_tax_included", "ecost_tax_excluded"),
                receipt.included,
            )
        } else if let Some(foreign) = receipt.price.strip_prefix("invoice:") {
            invoice_price(amount(foreign), rate)
        } else {
            amount(receipt.price)
        };
        assert_eq!(expected, receipt.typed, "{:?}", receipt.before.case);
    }
}

#[test]
fn the_received_line_stores_koha_s_prices() {
    for receipt in receipts() {
        let received = receipt.split.as_ref().unwrap_or(&receipt.after);
        let case = &received.case;
        let prices = receiving_prices(&Receiving {
            typed: receipt.typed,
            estimated: taxed(&receipt.before, "ecost_tax_included", "ecost_tax_excluded"),
            tax_rate: receipt.tax_rate,
            quantity: receipt.copies,
            invoice_includes_tax: receipt.included,
            rounding: receipt.rounding,
        });
        assert_eq!(received.amount("unitprice"), prices.price, "{case:?}");
        assert_eq!(
            received.amount("unitprice_tax_included"),
            prices.unit.included,
            "{case:?}"
        );
        assert_eq!(
            received.amount("unitprice_tax_excluded"),
            prices.unit.excluded,
            "{case:?}"
        );
        assert_eq!(
            received.amount("tax_value_on_receiving"),
            prices.tax_value,
            "{case:?}"
        );
        assert_eq!(
            tax_rate(received.get("tax_rate_on_receiving")),
            receipt.tax_rate,
            "{case:?}"
        );
        assert_eq!(received.get("orderstatus"), "complete", "{case:?}");
        // Koha stores every line of a standing basket with quantity 1, the received one
        // too (`Koha::Acquisition::Order::store`); its received count says how many came.
        let quantity = if receipt.standing { 1 } else { receipt.copies };
        assert_eq!(received.quantity(), quantity, "{case:?}");
        assert_eq!(
            received.get("quantityreceived"),
            receipt.copies.to_string(),
            "{case:?}"
        );
        assert_eq!(received.fund, receipt.fund, "{case:?}");
        let (invoice_price, currency) = match receipt.price.strip_prefix("invoice:") {
            Some(foreign) => (amount(foreign), "FICT"),
            None => (prices.price, "active"),
        };
        assert_eq!(
            received.amount("invoice_unitprice"),
            invoice_price,
            "{case:?}"
        );
        assert_eq!(received.get("invoice_currency"), currency, "{case:?}");
    }
}

#[test]
fn a_split_computes_both_tax_values_again() {
    for receipt in receipts() {
        let Some(split) = receipt.split.as_ref() else {
            // Received in full: the line keeps its tax value on ordering.
            assert!(!receipt.standing);
            assert_eq!(receipt.before.quantity(), receipt.copies);
            assert_eq!(
                receipt.after.get("tax_value_on_ordering"),
                receipt.before.get("tax_value_on_ordering")
            );
            continue;
        };
        let case = &split.case;
        let original = &receipt.after;
        let left = if receipt.standing {
            1
        } else {
            receipt.before.quantity() - receipt.copies
        };
        assert_eq!(original.quantity(), left, "{case:?}");
        assert_eq!(original.get("orderstatus"), "partial", "{case:?}");
        assert_eq!(original.fund, "same", "{case:?}");
        let estimated = original.amount("ecost_tax_excluded");
        let ordering_rate = tax_rate(original.get("tax_rate_on_ordering"));
        for (row, quantity) in [(original, left), (split, receipt.copies)] {
            assert_eq!(
                row.amount("tax_value_on_ordering"),
                ordering_tax_value(estimated, ordering_rate, quantity, receipt.rounding),
                "{case:?}"
            );
        }
        // The line keeps its own unit price and tax rate on receiving: none until it is
        // received in full.
        assert_eq!(
            original.get("tax_rate_on_receiving"),
            receipt.before.get("tax_rate_on_receiving")
        );
        match receipt.before.get("tax_rate_on_receiving") {
            "-" => assert_eq!(original.get("tax_value_on_receiving"), "-", "{case:?}"),
            rate => assert_eq!(
                original.amount("tax_value_on_receiving"),
                receiving_tax_value(
                    original.amount("unitprice_tax_excluded"),
                    tax_rate(rate),
                    left,
                    receipt.rounding
                ),
                "{case:?}"
            ),
        }
        assert_eq!(
            original.get("invoice_unitprice"),
            split.get("invoice_unitprice"),
            "{case:?}"
        );
    }
}
