// SPDX-License-Identifier: GPL-3.0-or-later
//! The year close's move of the lines still awaited to another budget
//! (docs/specs/acquisitions/budgets.md, items 25 and 26; orders.md, item 22).
//!
//! The fund a line goes to is found by its code, and what a fund left unspent is
//! [`unspent`]; this reads and writes the rows in the command's one transaction.

use std::collections::BTreeMap;

use elzevir_app::audit_entities::AuditEntity;
use elzevir_app::budgets::{BudgetChangeRefusal, BudgetOutput, FundLine, FundMoved, LineMove};
use elzevir_app::commands::WriteRefusal;
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::budget::BudgetId;
use elzevir_domain::acquisitions::fund::{FundId, FundNode};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::acquisitions::totals::{
    AdjustmentCost, FundValues, InvoiceCost, LineCost, fund_totals, unspent,
};
use jiff::civil::Date;
use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError, funds, order_lines};

/// The name of the close in the History ([`elzevir_app::budgets::BudgetCommand::kind`]).
const MOVE_LINES: &str = "acquisitions.move_order_lines";

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: BudgetChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Budgets(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Moves the lines of `change.from` still awaited to the funds with the same codes in
/// `change.to`, then, when asked, adds what each fund left unspent to its match. A fund
/// with no match keeps its lines and is reported without one.
///
/// Koha: `C4::Budgets::MoveOrders`, as `admin/aqbudgetperiods.pl` calls it on
/// `cud-close_confirmed`. Koha returns without a word for the same budget or an inactive
/// one; Elzevir refuses them, and a locked one too (item 26).
pub(crate) fn move_lines(connection: &Connection, change: &LineMove) -> Checked<BudgetOutput> {
    if change.from == change.to {
        return Err(refused(BudgetChangeRefusal::SameBudget));
    }
    flags(connection, change.from)?;
    let (active, locked) = flags(connection, change.to)?;
    if !active {
        return Err(refused(BudgetChangeRefusal::Inactive));
    }
    if locked {
        return Err(refused(BudgetChangeRefusal::Locked));
    }
    let from = funds::read_funds(connection, change.from).map_err(storage)?;
    let matches: BTreeMap<String, FundLine> = funds::read_funds(connection, change.to)
        .map_err(storage)?
        .into_iter()
        .map(|line| (line.draft.fund.code.key(), line))
        .collect();
    let mut report = Vec::with_capacity(from.len());
    for fund in &from {
        let to = matches.get(&fund.draft.fund.code.key()).map(|line| line.id);
        let lines = match to {
            Some(to) => awaited_moved(connection, fund.id, to).map_err(storage)?,
            None => 0,
        };
        report.push(FundMoved {
            fund: fund.id,
            code: fund.draft.fund.code.clone(),
            to,
            lines,
            unspent_moved: Amount::ZERO,
            carried_on: None,
        });
    }
    if change.move_unspent {
        let values = FundValues {
            include_tax: change.include_tax,
            rounding: change.rounding,
        };
        add_unspent(
            connection,
            change.from,
            &from,
            &matches,
            values,
            &mut report,
        )?;
    }
    Ok(BudgetOutput::LinesMoved(report))
}

/// Whether budget `id` is active and whether it is locked.
fn flags(connection: &Connection, id: BudgetId) -> Checked<(bool, bool)> {
    connection
        .query_row(
            "SELECT active, locked FROM budgets WHERE id = ?1",
            [id.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(BudgetChangeRefusal::UnknownBudget(id)))
}

/// Moves the lines of fund `from` that are still awaited to fund `to`, returning how many.
///
/// Koha: `C4::Acquisition::SearchOrders` with `pending`: a line not cancelled with fewer
/// copies received than ordered, or any line of a standing basket that is new, ordered or
/// partly received.
fn awaited_moved(
    connection: &Connection,
    from: FundId,
    to: FundId,
) -> Result<usize, rusqlite::Error> {
    connection.execute(
        "UPDATE order_lines SET fund_id = ?2, row_version = row_version + 1
         WHERE fund_id = ?1 AND status <> ?3
           AND (received < quantity
                OR (status IN (?4, ?5, ?6)
                    AND basket_id IN (SELECT id FROM baskets WHERE standing = 1)))",
        params![
            from.0,
            to.0,
            LineStatus::Cancelled.as_str(),
            LineStatus::New.as_str(),
            LineStatus::Ordered.as_str(),
            LineStatus::PartlyReceived.as_str(),
        ],
    )
}

/// Adds to each match what its fund left unspent: the fund's amount less what it and its
/// subtree spent (its lines, shipping costs and invoice adjustments), once the lines have moved, when that is more than nothing.
///
/// Koha: `C4::Budgets::MoveOrders`, `move_remaining_unspent`, with
/// `GetBudgetHierarchySpent`; Koha writes the match's amount without checking the budget's
/// total or the parent's amount, and so does Elzevir. Koha adds the same money at every run;
/// Elzevir carries it once (item 25).
fn add_unspent(
    connection: &Connection,
    budget: BudgetId,
    from: &[FundLine],
    matches: &BTreeMap<String, FundLine>,
    values: FundValues,
    report: &mut [FundMoved],
) -> Checked<()> {
    let nodes: Vec<FundNode> = from
        .iter()
        .map(|line| FundNode {
            id: line.id,
            parent: line.draft.fund.parent,
            allocated: line.draft.fund.allocated,
        })
        .collect();
    let lines: Vec<LineCost> = order_lines::read_budget_lines(connection, budget)
        .map_err(storage)?
        .into_iter()
        .map(|line| line.cost)
        .collect();
    let invoices = invoice_costs(connection, budget).map_err(storage)?;
    let totals = fund_totals(&nodes, &lines, &invoices, values);
    for (moved, fund) in report.iter_mut().zip(from) {
        let Some(to) = moved.to else {
            continue;
        };
        let spent = totals
            .get(&fund.id)
            .map(|totals| totals.subtree.spent)
            .unwrap_or_default();
        moved.carried_on = carried_on(connection, fund.id, budget).map_err(storage)?;
        if moved.carried_on.is_some() {
            continue;
        }
        let left = unspent(fund.draft.fund.allocated, spent);
        let had = matches
            .get(&fund.draft.fund.code.key())
            .map_or(Amount::ZERO, |line| line.draft.fund.allocated);
        let total = Amount::clamped(i128::from(had.millionths()) + i128::from(left.millionths()));
        connection
            .execute(
                "UPDATE funds SET allocated = ?2 WHERE id = ?1",
                params![to.0, total.millionths()],
            )
            .map_err(storage)?;
        moved.unspent_moved = left;
    }
    Ok(())
}

/// The day a close of `budget` carried what fund `from` left unspent, as the History has it;
/// `None` when none did.
fn carried_on(
    connection: &Connection,
    from: FundId,
    budget: BudgetId,
) -> Result<Option<Date>, rusqlite::Error> {
    let day: Option<String> = connection
        .query_row(
            "SELECT substr(l.at, 1, 10) FROM audit_entities e
             JOIN audit_log l ON l.seq = e.audit_seq
             WHERE e.entity_kind = ?1 AND e.entity_id = ?2 AND l.kind = ?3
               AND json_extract(l.command, '$.Budgets.MoveLines.from') = ?4
             ORDER BY l.seq LIMIT 1",
            params![AuditEntity::Fund.number(), from.0, MOVE_LINES, budget.0],
            |row| row.get(0),
        )
        .optional()?;
    day.map(|day| {
        day.parse().map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(0, Type::Text, Box::new(error))
        })
    })
    .transpose()
}

/// The invoices that charge a cost to the funds of `budget`: their shipping costs and
/// adjustments. Costs charged to another budget's funds are left out when summed.
///
/// Koha: `C4::Budgets::GetBudgetSpent`, the `aqinvoices.shipmentcost` and
/// `aqinvoice_adjustments` parts.
fn invoice_costs(
    connection: &Connection,
    budget: BudgetId,
) -> Result<Vec<InvoiceCost>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT i.id, i.shipping_fund_id, i.shipping, i.closed_on IS NOT NULL
         FROM invoices i
         WHERE i.shipping_fund_id IN (SELECT id FROM funds WHERE budget_id = ?1)
            OR i.id IN (SELECT a.invoice_id FROM invoice_adjustments a
                        JOIN funds f ON f.id = a.fund_id WHERE f.budget_id = ?1)
         ORDER BY i.id",
    )?;
    let invoices: Vec<(i64, Option<i64>, Option<i64>, bool)> = statement
        .query_map([budget.0], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })?
        .collect::<Result<_, _>>()?;
    let mut adjustments = connection.prepare(
        "SELECT fund_id, amount, encumber_while_open FROM invoice_adjustments
         WHERE invoice_id = ?1 ORDER BY id",
    )?;
    invoices
        .into_iter()
        .map(|(id, fund, shipping, closed)| {
            let adjustments = adjustments
                .query_map([id], |row| {
                    Ok(AdjustmentCost {
                        fund: row.get::<_, Option<i64>>(0)?.map(FundId),
                        amount: row.get(1)?,
                        encumber_while_open: row.get(2)?,
                    })
                })?
                .collect::<Result<_, _>>()?;
            Ok(InvoiceCost {
                closed,
                shipping: fund
                    .zip(shipping)
                    .map(|(fund, amount)| (FundId(fund), amount)),
                adjustments,
            })
        })
        .collect()
}
