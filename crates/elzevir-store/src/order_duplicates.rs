// SPDX-License-Identifier: GPL-3.0-or-later
//! Copying order lines into an open basket on SQLite (docs/specs/acquisitions/orders.md,
//! item 21; Koha: `Koha::Acquisition::Order::duplicate_to`).

use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_duplicates::LineDuplication;
use elzevir_app::order_lines::{LineChangeRefusal, LineId};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, OptionalExtension, params};

use crate::baskets::Manager;
use crate::next_id::next_id;
use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LineChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Copies the lines `asked` names into its open basket, which the staff member manages,
/// in the order given (item 21): each copy new, with the same record, terms and prices,
/// the fund and notes given or its line's, created by the staff member today, and its
/// line's Items copied without barcodes. A line whose record was deleted is refused, and
/// each fund is checked as a new line's is. Koha: `duplicate_to`, which copies the row
/// but its number, receipt, invoice and cancellation.
pub(crate) fn duplicate(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    asked: &LineDuplication,
) -> Checked<Vec<LineId>> {
    let connection = tx.connection();
    let asked = asked.clone().checked().map_err(refused)?;
    let asked = &asked;
    let (_, closed) = crate::order_lines::basket_facts(connection, asked.basket, manager)?;
    if closed {
        return Err(refused(LineChangeRefusal::BasketClosed));
    }
    let mut copies = Vec::with_capacity(asked.lines.len());
    for &line in &asked.lines {
        let (instance, fund) = source(connection, line)?;
        let fund = asked.fund.unwrap_or(fund);
        crate::order_lines::check_fund(connection, tx.actor(), fund, None)?;
        let copy = copy_line(connection, line, asked, fund, tx.actor())?;
        crate::order_line_subscriptions::copy(connection, line, copy)?;
        crate::order_line_branches::copy(connection, line, copy)?;
        // A subscription's issues make its Items (item 25; Koha: `duplicate_to` copies
        // none for a subscription order).
        if crate::order_line_subscriptions::of(connection, copy)?.is_none() {
            crate::order_line_items::copy_unnumbered(
                connection,
                line,
                copy,
                instance,
                asked.today,
            )?;
        }
        copies.push(copy);
    }
    Ok(copies)
}

/// The record and fund of line `id`.
fn source(connection: &Connection, id: LineId) -> Checked<(InstanceId, FundId)> {
    let found = connection
        .query_row(
            "SELECT instance_id, fund_id FROM order_lines WHERE id = ?1",
            [id.0],
            |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(storage)?;
    match found {
        None => Err(refused(LineChangeRefusal::Unknown(id))),
        Some((None, _)) => Err(refused(LineChangeRefusal::RecordDeleted(id))),
        Some((Some(record), paid_by)) => Ok((InstanceId(record), FundId(paid_by))),
    }
}

/// Copies line `id` into the basket `asked` names as a new line paid by `fund`.
fn copy_line(
    connection: &Connection,
    id: LineId,
    asked: &LineDuplication,
    fund: FundId,
    actor: Option<i64>,
) -> Checked<LineId> {
    connection
        .execute(
            concat!(
                "INSERT INTO order_lines (
                 id, basket_id, instance_id, fund_id, quantity, currency, rate,
                 list_includes_tax, list_price, discount, tax_rate, typed_replacement,
                 typed_unit, retail, replacement, estimated, unit, retail_tax_included,
                 retail_tax_excluded, estimated_tax_included, estimated_tax_excluded,
                 unit_tax_included, unit_tax_excluded, tax_value, uncertain, note,
                 vendor_note, delivery_on, status, creator_id, created_on)
             SELECT ",
                next_id!(order_lines),
                ", ?2, instance_id, ?3, quantity, currency, rate,
                 list_includes_tax, list_price, discount, tax_rate, typed_replacement,
                 typed_unit, retail, replacement, estimated, unit, retail_tax_included,
                 retail_tax_excluded, estimated_tax_included, estimated_tax_excluded,
                 unit_tax_included, unit_tax_excluded, tax_value, uncertain,
                 coalesce(?4, note), coalesce(?5, vendor_note), delivery_on, ?6, ?7, ?8
             FROM order_lines WHERE id = ?1"
            ),
            params![
                id.0,
                asked.basket.0,
                fund.0,
                asked.note,
                asked.vendor_note,
                LineStatus::New.as_str(),
                actor,
                asked.today.to_string()
            ],
        )
        .map_err(storage)?;
    Ok(LineId(connection.last_insert_rowid()))
}
