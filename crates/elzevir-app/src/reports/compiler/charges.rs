// SPDX-License-Identifier: GPL-3.0-or-later
//! What a fund was charged, summed as the budget pages sum it (docs/specs/acquisitions/budgets.md,
//! items 17 to 19). The rule is [`elzevir_domain::acquisitions::totals`]'s; here it is written
//! for the database, which adds up the lines of every fund of a report, and a test of the store
//! compares the two.

use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::{FundValues, PriceRounding};

use super::joins::{Builder, Reached};
use crate::reports::model::Charge;

/// Millionths in a cent.
pub(super) const CENT: i64 = 10_000;

impl Builder<'_> {
    /// What an order line charges its fund, or everything a fund was charged. A line that
    /// charges it nothing, or in the other part, is zero.
    pub(super) fn charged(&mut self, row: &Reached, charge: Charge) -> String {
        if row.entity.stored.table() == Some("order_lines") {
            // The entity has the number of the status, not its word.
            let kept = format!("<> {}", LineStatus::Cancelled.code());
            if let Charge::Cost { taxed } = charge {
                return cost(&row.alias, self.fund_values.rounding, taxed);
            }
            return line(&row.alias, &kept, self.fund_values, charge);
        }
        match charge {
            Charge::Ordered | Charge::Spent => self.of_fund(row, charge),
            // Only of a line, which the model holds.
            Charge::Cost { .. } => "0".to_owned(),
            Charge::Available => format!(
                "({}.allocated - {} - {})",
                row.alias,
                self.of_fund(row, Charge::Ordered),
                self.of_fund(row, Charge::Spent),
            ),
        }
    }

    /// The lines of the fund, the shipping costs charged to it, which are always spent, and
    /// the adjustments, spent once their invoice is closed and ordered before that if they are
    /// to be.
    ///
    /// Koha: `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`.
    fn of_fund(&mut self, row: &Reached, charge: Charge) -> String {
        let key = row.key();
        let (lines, adjusted, invoice) = (self.alias(), self.alias(), self.alias());
        let of_lines = format!(
            "coalesce((SELECT sum({}) FROM order_lines {lines} WHERE {lines}.fund_id = {key}), 0)",
            line(
                &lines,
                &format!("<> '{}'", LineStatus::Cancelled.as_str()),
                self.fund_values,
                charge
            )
        );
        let counts = if charge == Charge::Spent {
            format!("{invoice}.closed_on IS NOT NULL")
        } else {
            format!("{invoice}.closed_on IS NULL AND {adjusted}.encumber_while_open <> 0")
        };
        let of_adjustments = format!(
            "coalesce((SELECT sum({adjusted}.amount) FROM invoice_adjustments {adjusted} \
             JOIN invoices {invoice} ON {invoice}.id = {adjusted}.invoice_id \
             WHERE {adjusted}.fund_id = {key} AND {counts}), 0)"
        );
        if charge != Charge::Spent {
            return format!("({of_lines} + {of_adjustments})");
        }
        let shipped = self.alias();
        format!(
            "({of_lines} + {of_adjustments} + coalesce((SELECT sum({shipped}.shipping) \
             FROM invoices {shipped} WHERE {shipped}.shipping_fund_id = {key}), 0))"
        )
    }
}

/// What a line charges in one part. `kept` tells its status from that of a cancelled one.
///
/// Koha: `C4::Budgets::FieldsForCalculatingFundValues`, `C4::Acquisition::get_rounding_sql`.
fn line(alias: &str, kept: &str, values: FundValues, charge: Charge) -> String {
    let (counts, price) = if charge == Charge::Spent {
        (">", "unit")
    } else {
        ("=", "estimated")
    };
    let tax = if values.include_tax {
        "included"
    } else {
        "excluded"
    };
    let price = rounded(format!("{alias}.{price}_tax_{tax}"), values.rounding);
    format!(
        "(CASE WHEN {alias}.received {counts} 0 AND {alias}.status {kept} \
         THEN {price} * {alias}.quantity ELSE 0 END)"
    )
}

/// What a line costs in all, as [`elzevir_domain::acquisitions::basket_totals::line_total`]
/// has it.
fn cost(alias: &str, rounding: PriceRounding, taxed: bool) -> String {
    let tax = if taxed { "included" } else { "excluded" };
    let paid = format!("{alias}.unit_tax_{tax}");
    let estimated = format!("{alias}.estimated_tax_{tax}");
    let one = format!("(CASE WHEN {paid} <> 0 THEN {paid} ELSE {estimated} END)");
    format!("({} * {alias}.quantity)", rounded(one, rounding))
}

/// A price of one copy, as the library rounds it. No price of a line is negative.
fn rounded(price: String, rounding: PriceRounding) -> String {
    match rounding {
        PriceRounding::Exact => price,
        PriceRounding::NearestCent => format!("(({price} + {CENT} / 2) / {CENT} * {CENT})"),
    }
}
