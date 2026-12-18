// SPDX-License-Identifier: GPL-3.0-or-later
//! Each fund's ordered, spent and available amounts, as Koha shows them and as the
//! Elzevir sums them (docs/specs/migration/koha-verification.md, item 30).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_domain::acquisitions::fund::FundNode;
use elzevir_domain::acquisitions::totals::{
    FundValues, InvoiceCost, LineCost, PriceRounding, fund_totals,
};

use super::{Cause, Footprint, Table, TableCheck, Unexplained, sorted};
use crate::koha_migration::{KohaOrderLineRow, KohaPlan, koha_millionths};
use crate::koha_prefs::PrefsDump;

/// What one budget charges its funds, as the Elzevir holds it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FoundBudgetCosts {
    /// Every fund of the budget, with the Koha number of those the switch brought.
    pub funds: Vec<(Option<String>, FundNode)>,
    /// The order lines charged to its funds.
    pub lines: Vec<LineCost>,
    /// The invoices' shipping costs and adjustments charged to its funds.
    pub invoices: Vec<InvoiceCost>,
}

/// A fund's figures in millionths, as Koha's funds page shows them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FundFigures {
    /// Its own lines ordered and not received, and encumbering adjustments.
    pub ordered: i128,
    /// Its own lines received, shipping costs and closed invoices' adjustments.
    pub spent: i128,
    /// `ordered` of it and every fund under it.
    pub total_ordered: i128,
    /// `spent` of it and every fund under it.
    pub total_spent: i128,
    /// Allocated minus the totals.
    pub available: i128,
}

impl FundFigures {
    /// Each figure with the name the report gives it.
    const fn named(self) -> [(&'static str, i128); 5] {
        [
            ("ordered", self.ordered),
            ("spent", self.spent),
            ("total_ordered", self.total_ordered),
            ("total_spent", self.total_spent),
            ("available", self.available),
        ]
    }
}

/// How the dump's library sums its funds.
///
/// Koha: `C4::Budgets::FieldsForCalculatingFundValues` (`CalculateFundValuesIncludingTax`),
/// `C4::Acquisition::get_rounding_sql` (`OrderPriceRounding`).
#[must_use]
pub fn koha_fund_values(preferences: &PrefsDump) -> FundValues {
    let value = |name: &str| {
        preferences
            .preferences
            .iter()
            .find(|preference| preference.name.eq_ignore_ascii_case(name))
            .map(|preference| preference.value.trim().to_owned())
    };
    FundValues {
        // Koha sums with tax unless the preference is 0.
        include_tax: value("CalculateFundValuesIncludingTax").as_deref() != Some("0"),
        rounding: if value("OrderPriceRounding").as_deref() == Some("nearest_cent") {
            PriceRounding::NearestCent
        } else {
            PriceRounding::Exact
        },
    }
}

/// A price column of a line, in millionths; `NULL` or unreadable is none, as SQL sums it.
fn price(row: &KohaOrderLineRow, column: &str) -> Option<i128> {
    row.prices
        .get(column)
        .and_then(|text| koha_millionths(text))
        .map(i128::from)
}

/// A count column; `NULL` or unreadable is none, which no comparison of SQL matches.
fn count(text: Option<&String>) -> Option<i128> {
    text.and_then(|text| text.trim().parse::<i128>().ok())
}

/// What the dump's rows charge each fund, by Koha number: `(ordered, spent)`.
fn own_charges(plan: &KohaPlan, values: FundValues) -> BTreeMap<u64, (i128, i128)> {
    let (estimated, unit) = if values.include_tax {
        ("ecost_tax_included", "unitprice_tax_included")
    } else {
        ("ecost_tax_excluded", "unitprice_tax_excluded")
    };
    let mut own: BTreeMap<u64, (i128, i128)> = BTreeMap::new();
    for row in &plan.order_lines {
        let (Some(fund), None) = (row.fund, row.cancelled_on) else {
            continue;
        };
        let Some(quantity) = count(row.quantity.as_ref()) else {
            continue;
        };
        let charge = own.entry(fund).or_default();
        match count(row.received.as_ref()) {
            Some(0) => {
                if let Some(price) = price(row, estimated) {
                    charge.0 += values.rounding.round(price) * quantity;
                }
            }
            Some(received) if received > 0 => {
                if let Some(price) = price(row, unit).or_else(|| price(row, estimated)) {
                    charge.1 += values.rounding.round(price) * quantity;
                }
            }
            _ => {}
        }
    }
    let closed: BTreeMap<u64, bool> = plan
        .invoices
        .invoices
        .iter()
        .map(|invoice| (invoice.id, invoice.closed_on.is_some()))
        .collect();
    for invoice in &plan.invoices.invoices {
        let shipping = invoice.shipping.as_deref().and_then(koha_millionths);
        if let (Some(fund), Some(cost)) = (invoice.shipping_fund, shipping) {
            own.entry(fund).or_default().1 += i128::from(cost);
        }
    }
    for adjustment in &plan.invoices.adjustments {
        let amount = adjustment.amount.as_deref().and_then(koha_millionths);
        let (Some(fund), Some(amount), Some(closed)) =
            (adjustment.fund, amount, closed.get(&adjustment.invoice))
        else {
            continue;
        };
        let charge = own.entry(fund).or_default();
        if *closed {
            charge.1 += i128::from(amount);
        } else if adjustment.encumber_open {
            charge.0 += i128::from(amount);
        }
    }
    own
}

/// Each fund's figures from the dump's rows, by Koha number.
///
/// Koha: `C4::Budgets::GetBudgetHierarchy` (its totals), with `total_remaining` as
/// `admin/aqbudgets.pl` computes it.
#[must_use]
pub fn koha_fund_figures(plan: &KohaPlan, values: FundValues) -> BTreeMap<u64, FundFigures> {
    let own = own_charges(plan, values);
    let mut children: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
    for row in &plan.funds {
        if let Some(parent) = row.parent {
            children.entry(parent).or_default().push(row.id);
        }
    }
    let mut figures = BTreeMap::new();
    for row in &plan.funds {
        let (ordered, spent) = own.get(&row.id).copied().unwrap_or_default();
        // The subtree, each fund once even if the dump's tree loops.
        let mut seen = BTreeSet::from([row.id]);
        let mut next = vec![row.id];
        let (mut total_ordered, mut total_spent) = (0, 0);
        while let Some(fund) = next.pop() {
            let (ordered, spent) = own.get(&fund).copied().unwrap_or_default();
            total_ordered += ordered;
            total_spent += spent;
            for child in children.get(&fund).into_iter().flatten() {
                if seen.insert(*child) {
                    next.push(*child);
                }
            }
        }
        let allocated = row
            .allocated
            .as_deref()
            .and_then(koha_millionths)
            .map_or(0, i128::from);
        figures.insert(
            row.id,
            FundFigures {
                ordered,
                spent,
                total_ordered,
                total_spent,
                available: allocated - total_spent - total_ordered,
            },
        );
    }
    figures
}

/// Each fund's figures as the Elzevir sums them, by Koha number.
#[must_use]
pub fn elzevir_fund_figures(
    budgets: &[FoundBudgetCosts],
    values: FundValues,
) -> BTreeMap<String, FundFigures> {
    let mut figures = BTreeMap::new();
    for budget in budgets {
        let nodes: Vec<FundNode> = budget.funds.iter().map(|(_, node)| *node).collect();
        let totals = fund_totals(&nodes, &budget.lines, &budget.invoices, values);
        for (koha, node) in &budget.funds {
            let (Some(koha), Some(totals)) = (koha, totals.get(&node.id)) else {
                continue;
            };
            figures.insert(
                koha.clone(),
                FundFigures {
                    ordered: totals.own.ordered.millionths(),
                    spent: totals.own.spent.millionths(),
                    total_ordered: totals.subtree.ordered.millionths(),
                    total_spent: totals.subtree.spent.millionths(),
                    available: totals.available_subtree.millionths(),
                },
            );
        }
    }
    figures
}

/// Compares each fund's figures, by `budget_id` (item 30): Koha's from the dump with
/// `koha_values`, the Elzevir's from what it holds with `values`, its own settings.
#[must_use]
pub fn fund_amounts(
    plan: &KohaPlan,
    found: &Footprint,
    koha_values: FundValues,
    values: FundValues,
) -> TableCheck {
    let mut check = TableCheck::new(Table::FundAmounts);
    let (_, read) = plan.budgets_batch();
    let left: BTreeMap<u64, _> = read.funds_left.iter().copied().collect();
    let koha = koha_fund_figures(plan, koha_values);
    let elzevir = elzevir_fund_figures(&found.fund_costs, values);
    for row in &plan.funds {
        check.in_dump += 1;
        let number = row.id.to_string();
        if let Some(why) = left.get(&row.id) {
            check.explain(Cause::Fund(*why), &number);
            continue;
        }
        let (Some(expected), Some(stored)) = (koha.get(&row.id), elzevir.get(&number)) else {
            check.differ(&number, Unexplained::Missing);
            continue;
        };
        check.arrived += 1;
        for ((figure, koha), (_, elzevir)) in expected.named().into_iter().zip(stored.named()) {
            if koha != elzevir {
                check.differ(&number, Unexplained::Amount(figure, koha, elzevir));
            }
        }
    }
    sorted(check)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::koha_migration::{KohaAdjustmentRow, KohaFundRow, KohaInvoiceRow};

    fn fund(id: u64, parent: Option<u64>, allocated: &str) -> KohaFundRow {
        KohaFundRow {
            id,
            budget: Some(1),
            parent,
            allocated: Some(allocated.to_owned()),
            ..KohaFundRow::default()
        }
    }

    fn line(
        fund: u64,
        quantity: &str,
        received: &str,
        prices: &[(&'static str, &str)],
    ) -> KohaOrderLineRow {
        KohaOrderLineRow {
            fund: Some(fund),
            quantity: Some(quantity.to_owned()),
            received: Some(received.to_owned()),
            prices: prices
                .iter()
                .map(|(column, value)| (*column, (*value).to_owned()))
                .collect(),
            ..KohaOrderLineRow::default()
        }
    }

    const M: i128 = 1_000_000;

    /// Three funds in a line, each charged by lines, a shipping cost and adjustments.
    fn charged() -> KohaPlan {
        let mut cancelled = line(1, "5", "0", &[("ecost_tax_included", "100")]);
        cancelled.cancelled_on = Some(jiff::civil::date(2026, 3, 1));
        let mut plan = KohaPlan {
            funds: vec![
                fund(1, None, "1000"),
                fund(2, Some(1), "300"),
                fund(3, Some(2), "0"),
            ],
            order_lines: vec![
                // Ordered: ecost rounded, then times the quantity.
                line(
                    1,
                    "2",
                    "0",
                    &[
                        ("ecost_tax_included", "10.005"),
                        ("ecost_tax_excluded", "9"),
                    ],
                ),
                // Received without a unit price: the estimated cost stands in.
                line(
                    2,
                    "3",
                    "3",
                    &[("ecost_tax_included", "20"), ("ecost_tax_excluded", "18")],
                ),
                // Received with one.
                line(
                    3,
                    "1",
                    "1",
                    &[
                        ("ecost_tax_included", "20"),
                        ("unitprice_tax_included", "25.004"),
                    ],
                ),
                cancelled,
                // A received count Koha does not have counts nowhere.
                KohaOrderLineRow {
                    received: None,
                    ..line(1, "1", "0", &[("ecost_tax_included", "7")])
                },
            ],
            ..KohaPlan::default()
        };
        plan.invoices.invoices = vec![
            KohaInvoiceRow {
                id: 1,
                closed_on: Some(jiff::civil::date(2026, 4, 1)),
                shipping: Some("4.5".to_owned()),
                shipping_fund: Some(2),
                ..KohaInvoiceRow::default()
            },
            KohaInvoiceRow {
                id: 2,
                ..KohaInvoiceRow::default()
            },
        ];
        plan.invoices.adjustments = vec![
            // A closed invoice's adjustment is spent.
            KohaAdjustmentRow {
                id: 1,
                invoice: 1,
                amount: Some("-1".to_owned()),
                fund: Some(3),
                ..KohaAdjustmentRow::default()
            },
            // An open invoice's counts as ordered only when it encumbers.
            KohaAdjustmentRow {
                id: 2,
                invoice: 2,
                amount: Some("6".to_owned()),
                fund: Some(3),
                encumber_open: true,
                ..KohaAdjustmentRow::default()
            },
            KohaAdjustmentRow {
                id: 3,
                invoice: 2,
                amount: Some("50".to_owned()),
                fund: Some(3),
                ..KohaAdjustmentRow::default()
            },
        ];
        plan
    }

    #[test]
    fn koha_sums_the_dump_s_rows_as_get_budget_hierarchy_does() {
        let plan = charged();
        let exact = koha_fund_figures(&plan, FundValues::default());
        assert_eq!(
            exact[&3],
            FundFigures {
                ordered: 6 * M,
                spent: 25_004_000 - M,
                total_ordered: 6 * M,
                total_spent: 24_004_000,
                available: -30_004_000,
            }
        );
        assert_eq!(exact[&2].spent, 60 * M + 4_500_000);
        assert_eq!(exact[&2].total_spent, 64_500_000 + 24_004_000);
        assert_eq!(exact[&1].ordered, 20_010_000);
        assert_eq!(exact[&1].total_ordered, 26_010_000);
        assert_eq!(exact[&1].available, 1000 * M - 26_010_000 - 88_504_000);
        let to_the_cent = koha_fund_figures(
            &plan,
            FundValues {
                include_tax: true,
                rounding: PriceRounding::NearestCent,
            },
        );
        assert_eq!(to_the_cent[&1].ordered, 20_020_000);
        assert_eq!(to_the_cent[&3].spent, 25 * M - M);
        let without_tax = koha_fund_figures(
            &plan,
            FundValues {
                include_tax: false,
                rounding: PriceRounding::Exact,
            },
        );
        assert_eq!(without_tax[&1].ordered, 18 * M);
        // No unit price and no estimated cost without tax: the line sums nothing.
        assert_eq!(without_tax[&3].spent, -M);
    }

    #[test]
    fn a_tree_that_loops_sums_each_fund_once() {
        let plan = KohaPlan {
            funds: vec![fund(1, Some(2), "0"), fund(2, Some(1), "0")],
            order_lines: vec![line(1, "1", "0", &[("ecost_tax_included", "3")])],
            ..KohaPlan::default()
        };
        let figures = koha_fund_figures(&plan, FundValues::default());
        assert_eq!(figures[&1].total_ordered, 3 * M);
        assert_eq!(figures[&2].total_ordered, 3 * M);
    }

    #[test]
    fn the_dump_s_settings_are_koha_s_defaults_unless_changed() {
        use crate::koha_prefs::KohaPreference;
        let preference = |name: &str, value: &str| KohaPreference {
            name: name.to_owned(),
            value: value.to_owned(),
        };
        assert_eq!(
            koha_fund_values(&PrefsDump::default()),
            FundValues::default()
        );
        let changed = PrefsDump {
            preferences: vec![
                preference("calculatefundvaluesincludingtax", "0"),
                preference("OrderPriceRounding", "nearest_cent"),
            ],
            ..PrefsDump::default()
        };
        assert_eq!(
            koha_fund_values(&changed),
            FundValues {
                include_tax: false,
                rounding: PriceRounding::NearestCent,
            }
        );
    }
}
