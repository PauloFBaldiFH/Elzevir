// SPDX-License-Identifier: GPL-3.0-or-later
//! What invoices charge the funds besides their lines: shipping costs and adjustments
//! (docs/specs/acquisitions/receiving.md, item 8), read for the budget's page and for the
//! totals read one fund at a time. How they count is
//! [`elzevir_domain::acquisitions::totals`]'s.

use std::collections::BTreeMap;

use elzevir_app::invoices::{FundInvoiceCost, InvoiceId};
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::totals::{AdjustmentCost, InvoiceCost};
use rusqlite::{Connection, params};

/// The invoices with a shipping cost or an adjustment charged to a fund of the budget.
const BUDGET_INVOICES: &str = "SELECT i.id, i.number, i.closed_on IS NOT NULL, i.shipping,
        i.shipping_fund_id
     FROM invoices i
     WHERE (i.shipping > 0 AND i.shipping_fund_id IN (SELECT id FROM funds WHERE budget_id = ?1))
        OR EXISTS (SELECT 1 FROM invoice_adjustments a JOIN funds f ON f.id = a.fund_id
                   WHERE a.invoice_id = i.id AND f.budget_id = ?1)
     ORDER BY i.id";

/// Their adjustments charged to a fund of the budget, in the order they were added.
const BUDGET_ADJUSTMENTS: &str = "SELECT a.invoice_id, a.fund_id, a.amount,
        a.encumber_while_open
     FROM invoice_adjustments a JOIN funds f ON f.id = a.fund_id
     WHERE f.budget_id = ?1
     ORDER BY a.invoice_id, a.id";

/// The invoices with a shipping cost or an adjustment charged to the fund.
const FUND_INVOICES: &str = "SELECT i.id, i.number, i.closed_on IS NOT NULL, i.shipping,
        i.shipping_fund_id
     FROM invoices i
     WHERE (i.shipping > 0 AND i.shipping_fund_id = ?1)
        OR EXISTS (SELECT 1 FROM invoice_adjustments a
                   WHERE a.invoice_id = i.id AND a.fund_id = ?1)
     ORDER BY i.id";

/// Their adjustments charged to the fund.
const FUND_ADJUSTMENTS: &str = "SELECT a.invoice_id, a.fund_id, a.amount,
        a.encumber_while_open
     FROM invoice_adjustments a
     WHERE a.fund_id = ?1
     ORDER BY a.invoice_id, a.id";

/// What the invoices charge the funds of budget `budget`, by invoice. A shipping cost
/// charged outside the budget comes along, and the totals leave it out.
pub(crate) fn budget_invoices(
    connection: &Connection,
    budget: BudgetId,
) -> Result<Vec<FundInvoiceCost>, rusqlite::Error> {
    read(connection, BUDGET_INVOICES, BUDGET_ADJUSTMENTS, budget.0)
}

/// What the invoices charge fund `fund`, by invoice.
pub(crate) fn fund_invoices(
    connection: &Connection,
    fund: FundId,
) -> Result<Vec<InvoiceCost>, rusqlite::Error> {
    Ok(read(connection, FUND_INVOICES, FUND_ADJUSTMENTS, fund.0)?
        .into_iter()
        .map(|invoice| invoice.cost)
        .collect())
}

fn read(
    connection: &Connection,
    invoices_sql: &str,
    adjustments_sql: &str,
    key: i64,
) -> Result<Vec<FundInvoiceCost>, rusqlite::Error> {
    let mut statement = connection.prepare(invoices_sql)?;
    let mut invoices: BTreeMap<i64, FundInvoiceCost> = statement
        .query_map(params![key], |row| {
            let shipping: Option<i64> = row.get(3)?;
            let fund: Option<i64> = row.get(4)?;
            Ok((
                row.get::<_, i64>(0)?,
                FundInvoiceCost {
                    invoice: InvoiceId(row.get(0)?),
                    number: row.get(1)?,
                    cost: InvoiceCost {
                        closed: row.get(2)?,
                        shipping: shipping
                            .filter(|amount| *amount > 0)
                            .zip(fund)
                            .map(|(amount, fund)| (FundId(fund), amount)),
                        adjustments: Vec::new(),
                    },
                },
            ))
        })?
        .collect::<Result<_, _>>()?;
    let mut statement = connection.prepare(adjustments_sql)?;
    let adjustments = statement.query_map(params![key], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            AdjustmentCost {
                fund: Some(FundId(row.get(1)?)),
                amount: row.get(2)?,
                encumber_while_open: row.get(3)?,
            },
        ))
    })?;
    for adjustment in adjustments {
        let (invoice, adjustment) = adjustment?;
        if let Some(invoice) = invoices.get_mut(&invoice) {
            invoice.cost.adjustments.push(adjustment);
        }
    }
    Ok(invoices.into_values().collect())
}
