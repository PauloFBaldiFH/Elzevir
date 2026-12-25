// SPDX-License-Identifier: GPL-3.0-or-later
//! The fund's warnings when a line is saved (docs/specs/acquisitions/orders.md, item 17).
//!
//! The warnings themselves are [`elzevir_domain::acquisitions::totals::warnings`]; this
//! reads what they compare, in the command's transaction: the fund's thresholds and the
//! lines and invoice charges already on it.

use elzevir_app::order_lines::LineId;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::fund::{FundId, Percent};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::{
    Balance, FundValues, FundWarning, LineCost, LineState, Price, Thresholds, Totals,
    invoice_totals, line_charge, warnings,
};
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension};

/// The warnings fund `fund` gives when `adding` is charged to it, its lines summed as
/// `values` says; `excluded` is the line being edited, whose old cost counts as free.
/// No warnings for a fund that is gone (the caller has refused it already).
///
/// Koha: `acqui/addorder.pl`, `confirm_budget_exceeding`: the fund's own spent and
/// ordered, less the edited line's old cost.
pub(crate) fn fund_warnings(
    connection: &Connection,
    fund: FundId,
    adding: &LineCost,
    values: FundValues,
    excluded: Option<LineId>,
) -> Result<Vec<FundWarning>, rusqlite::Error> {
    let Some(thresholds) = thresholds(connection, fund)? else {
        return Ok(Vec::new());
    };
    let own = own_totals(connection, fund, values, excluded)?;
    let adding = line_charge(adding, values).map_or(Balance::ZERO, |(charge, _)| charge);
    Ok(warnings(thresholds, own, adding))
}

pub(crate) fn thresholds(
    connection: &Connection,
    fund: FundId,
) -> Result<Option<Thresholds>, rusqlite::Error> {
    let stored = connection
        .query_row(
            "SELECT allocated, warn_percent, warn_amount FROM funds WHERE id = ?1",
            [fund.0],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .optional()?;
    let Some((allocated, percent, amount)) = stored else {
        return Ok(None);
    };
    let money = |column: usize, value: i64| {
        Amount::from_millionths(value).map_err(|error| conversion(column, &error))
    };
    Ok(Some(Thresholds {
        allocated: money(0, allocated)?,
        percent: percent
            .map(Percent::from_hundredths)
            .transpose()
            .map_err(|error| conversion(1, &error))?,
        amount: amount.map(|value| money(2, value)).transpose()?,
    }))
}

/// What the fund's own lines, but `excluded`, and the invoices' shipping costs and
/// adjustments charged to it have ordered and spent.
///
/// Koha: `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`.
pub(crate) fn own_totals(
    connection: &Connection,
    fund: FundId,
    values: FundValues,
    excluded: Option<LineId>,
) -> Result<Totals, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT quantity, status, received, estimated_tax_included, estimated_tax_excluded,
                unit_tax_included, unit_tax_excluded
         FROM order_lines WHERE fund_id = ?1 AND id IS NOT ?2",
    )?;
    let lines = statement.query_map(
        rusqlite::params![fund.0, excluded.map(|line| line.0)],
        |row| {
            let state = line_state(&row.get::<_, String>(1)?, row.get(2)?);
            let price = |at: usize| -> Result<Price, rusqlite::Error> {
                Ok(Price {
                    tax_included: Some(row.get(at)?),
                    tax_excluded: Some(row.get(at + 1)?),
                })
            };
            Ok(LineCost {
                fund,
                quantity: row.get(0)?,
                state,
                estimated: price(3)?,
                unit: price(5)?,
            })
        },
    )?;
    let mut totals = invoice_totals(
        fund,
        &crate::invoice_costs::fund_invoices(connection, fund)?,
    );
    for line in lines {
        match line_charge(&line?, values) {
            Some((charge, true)) => totals.spent = totals.spent + charge,
            Some((charge, false)) => totals.ordered = totals.ordered + charge,
            None => {}
        }
    }
    Ok(totals)
}

/// How a line counts in its fund's totals: a cancelled line nowhere, one with something
/// received as spent, any other as ordered.
///
/// Koha: `C4::Budgets::GetBudgetOrdered`, `GetBudgetSpent`.
pub(crate) fn line_state(status: &str, received: i64) -> LineState {
    if status == LineStatus::Cancelled.as_str() {
        LineState::Cancelled
    } else if received > 0 {
        LineState::Received
    } else {
        LineState::Ordered
    }
}

fn conversion(column: usize, error: &impl std::fmt::Display) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(column, Type::Integer, error.to_string().into())
}
