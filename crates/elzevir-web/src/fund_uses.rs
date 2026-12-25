// SPDX-License-Identifier: GPL-3.0-or-later
//! How each fund of a budget is used, on the budget's page
//! (docs/specs/acquisitions/budgets.md, items 14 and 16 to 20): ordered, spent and
//! available for the fund and its subtree, its warnings, and the lines, shipping costs
//! and adjustments (docs/specs/acquisitions/receiving.md, item 8) behind each total.

use elzevir_app::budgets::FundLine;
use elzevir_app::invoices::FundInvoiceCost;
use elzevir_app::order_lines::FundLineCost;
use elzevir_domain::acquisitions::fund::FundNode;
use elzevir_domain::acquisitions::totals::{
    Balance, FundTotals, FundValues, FundWarning, InvoiceCost, LineCost, Source, Thresholds,
    Totals, fund_totals, line_charge, warnings,
};
use elzevir_web_templates::{FundUseLine, FundUseRow, FundUseSums, I18n};

use crate::budgets::{amount_text, balance_text, decimal_mark};
use crate::vendor_purchasing::scaled_text;

/// The sums shown for `totals` of a fund given `allocated`.
fn sums(t: &I18n, totals: Totals, available: Balance) -> FundUseSums {
    FundUseSums {
        ordered: balance_text(t, totals.ordered),
        spent: balance_text(t, totals.spent),
        available: balance_text(t, available),
        overdrawn: available < Balance::ZERO,
    }
}

/// What a warning says.
pub(crate) fn warning_text(t: &I18n, warning: FundWarning) -> String {
    match warning {
        // With nothing being ordered this fires only once the fund is overdrawn,
        // which the available column already shows in figures.
        FundWarning::OverAvailable { .. } => t.get("funds-warning-overdrawn"),
        FundWarning::OverPercent { percent } => t.get_with(
            "funds-warning-over-percent",
            "percent",
            &scaled_text(percent.hundredths(), 2, decimal_mark(t)),
        ),
        FundWarning::OverAmount { amount } => t.get_with(
            "funds-warning-over-amount",
            "amount",
            &amount_text(t, amount),
        ),
    }
}

/// What a total was summed from.
struct Costs<'a> {
    lines: &'a [FundLineCost],
    invoices: &'a [FundInvoiceCost],
    values: FundValues,
}

/// The lines, shipping costs and adjustments behind `sources`, each with what it adds.
fn behind(t: &I18n, sources: &[Source], costs: &Costs<'_>) -> Vec<FundUseLine> {
    sources
        .iter()
        .filter_map(|source| match source {
            Source::Line(index) => {
                let line = costs.lines.get(*index)?;
                let (amount, _) = line_charge(&line.cost, costs.values)?;
                Some(FundUseLine {
                    href: format!("/equipe/aquisicao/linhas/{}", line.line.0),
                    title: line.title.clone(),
                    amount: balance_text(t, amount),
                })
            }
            Source::Shipping(index) => {
                let invoice = costs.invoices.get(*index)?;
                let (_, amount) = invoice.cost.shipping?;
                Some(invoice_line(t, invoice, "funds-use-shipping", amount))
            }
            Source::Adjustment {
                invoice,
                adjustment,
            } => {
                let invoice = costs.invoices.get(*invoice)?;
                let amount = invoice.cost.adjustments.get(*adjustment)?.amount;
                Some(invoice_line(t, invoice, "funds-use-adjustment", amount))
            }
        })
        .collect()
}

/// A shipping cost or an adjustment of `invoice`, named by `key` and linked to the invoice.
fn invoice_line(t: &I18n, invoice: &FundInvoiceCost, key: &str, amount: i64) -> FundUseLine {
    FundUseLine {
        href: format!("{}/{}", crate::invoices::LIST, invoice.invoice.0),
        title: t.get_with(key, "number", &invoice.number),
        amount: balance_text(t, Balance::from_millionths(i128::from(amount))),
    }
}

/// The rows of `ordered` (the funds in the tree's order, with their depth) for the
/// `lines` and the `invoices`' shipping costs and adjustments charged to them, the lines
/// summed as `values` says.
pub(crate) fn use_rows(
    t: &I18n,
    ordered: &[(&FundLine, usize)],
    has_children: impl Fn(&FundLine) -> bool,
    lines: &[FundLineCost],
    invoices: &[FundInvoiceCost],
    values: FundValues,
    max_depth: usize,
) -> Vec<FundUseRow> {
    let nodes: Vec<FundNode> = ordered
        .iter()
        .map(|(line, _)| FundNode {
            id: line.id,
            parent: line.draft.fund.parent,
            allocated: line.draft.fund.allocated,
        })
        .collect();
    let line_costs: Vec<LineCost> = lines.iter().map(|line| line.cost).collect();
    let invoice_costs: Vec<InvoiceCost> = invoices
        .iter()
        .map(|invoice| invoice.cost.clone())
        .collect();
    let totals = fund_totals(&nodes, &line_costs, &invoice_costs, values);
    let costs = Costs {
        lines,
        invoices,
        values,
    };
    ordered
        .iter()
        .map(|(line, depth)| {
            let fund = &line.draft.fund;
            let totals_of = totals
                .get(&line.id)
                .cloned()
                .unwrap_or_else(FundTotals::default);
            let thresholds = Thresholds {
                allocated: fund.allocated,
                percent: fund.warn_percent,
                amount: fund.warn_amount,
            };
            FundUseRow {
                code: fund.code.as_str().to_owned(),
                name: fund.name.clone(),
                depth: (*depth).min(max_depth),
                allocated: amount_text(t, fund.allocated),
                own: sums(t, totals_of.own, totals_of.available),
                subtree: has_children(line)
                    .then(|| sums(t, totals_of.subtree, totals_of.available_subtree)),
                warnings: warnings(thresholds, totals_of.own, Balance::ZERO)
                    .into_iter()
                    .map(|warning| warning_text(t, warning))
                    .collect(),
                ordered_lines: behind(t, &totals_of.ordered_from, &costs),
                spent_lines: behind(t, &totals_of.spent_from, &costs),
            }
        })
        .collect()
}
