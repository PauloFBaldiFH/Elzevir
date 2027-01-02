// SPDX-License-Identifier: GPL-3.0-or-later
//! Moving an order line to another vendor's open basket on SQLite
//! (docs/specs/acquisitions/orders.md, item 20; Koha: `TransferOrder`).

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_lines::{LineChangeRefusal, LineId};
use elzevir_app::order_transfers::{LineTransfer, LineTransfers, TransferEnd, Transferred};
use elzevir_domain::acquisitions::order_line::LineStatus;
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

/// What moving reads of a line.
struct ToMove {
    basket: BasketId,
    row_version: i64,
    status: String,
    received: i64,
}

/// Moves the line `asked` names to another open basket (item 20): the version, who may
/// manage both baskets and whether copies were received checked; the line cancelled with
/// no reason, a copy made in the other basket with the same record, fund, terms and prices
/// (new, as the open basket's lines are), its Items and suggestion handed to the copy, and
/// the move recorded. Koha: `TransferOrder`, which copies the order's row, moves
/// `aqorders_items` and writes `aqorders_transfers`.
pub(crate) fn transfer(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    asked: &LineTransfer,
) -> Checked<Transferred> {
    let connection = tx.connection();
    let line = to_move(connection, asked.id)?;
    crate::order_lines::basket_facts(connection, line.basket, manager)?;
    if line.row_version != asked.row_version {
        return Err(refused(LineChangeRefusal::Stale));
    }
    if line.status == LineStatus::Cancelled.as_str() {
        return Err(refused(LineChangeRefusal::AlreadyCancelled));
    }
    if line.received > 0
        || line.status == LineStatus::PartlyReceived.as_str()
        || line.status == LineStatus::Complete.as_str()
    {
        return Err(refused(LineChangeRefusal::Received));
    }
    if asked.basket == line.basket {
        return Err(refused(LineChangeRefusal::SameBasket));
    }
    let (_, closed) = crate::order_lines::basket_facts(connection, asked.basket, manager)?;
    if closed {
        return Err(refused(LineChangeRefusal::BasketClosed));
    }
    crate::order_cancellations::mark(connection, asked.id, &asked.at, None)?;
    let copy = copy_line(connection, asked.id, asked.basket)?;
    for table in [
        "UPDATE order_line_items SET line_id = ?2 WHERE line_id = ?1",
        "UPDATE order_line_suggestions SET line_id = ?2 WHERE line_id = ?1",
    ] {
        connection
            .execute(table, params![asked.id.0, copy.0])
            .map_err(storage)?;
    }
    crate::order_line_subscriptions::copy(connection, asked.id, copy)?;
    crate::order_line_branches::copy(connection, asked.id, copy)?;
    crate::edi::quotes::copy_ref(connection, asked.id, copy).map_err(storage)?;
    connection
        .execute(
            "INSERT INTO order_line_transfers (from_line_id, to_line_id, transferred_on)
             VALUES (?1, ?2, ?3)",
            params![asked.id.0, copy.0, asked.at.date().to_string()],
        )
        .map_err(storage)?;
    Ok(Transferred {
        from: asked.id,
        to: copy,
    })
}

/// The line as moving reads it.
fn to_move(connection: &Connection, id: LineId) -> Checked<ToMove> {
    connection
        .query_row(
            "SELECT basket_id, row_version, status, received FROM order_lines WHERE id = ?1",
            [id.0],
            |row| {
                Ok(ToMove {
                    basket: BasketId(row.get(0)?),
                    row_version: row.get(1)?,
                    status: row.get(2)?,
                    received: row.get(3)?,
                })
            },
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(LineChangeRefusal::Unknown(id)))
}

/// Copies line `id` into `basket` as a new line, keeping its record, fund, terms, prices,
/// creator and day of creation (Koha copies the whole row but its number).
fn copy_line(connection: &Connection, id: LineId, basket: BasketId) -> Checked<LineId> {
    connection
        .execute(
            concat!(
                "INSERT INTO order_lines (
                 id, basket_id, instance_id, deleted_instance_id, fund_id, quantity, currency,
                 rate, list_includes_tax, list_price, discount, tax_rate, typed_replacement,
                 typed_unit, retail, replacement, estimated, unit, retail_tax_included,
                 retail_tax_excluded, estimated_tax_included, estimated_tax_excluded,
                 unit_tax_included, unit_tax_excluded, tax_value, uncertain, note,
                 vendor_note, delivery_on, status, creator_id, created_on)
             SELECT ",
                next_id!(order_lines),
                ", ?2, instance_id, deleted_instance_id, fund_id, quantity, currency,
                 rate, list_includes_tax, list_price, discount, tax_rate, typed_replacement,
                 typed_unit, retail, replacement, estimated, unit, retail_tax_included,
                 retail_tax_excluded, estimated_tax_included, estimated_tax_excluded,
                 unit_tax_included, unit_tax_excluded, tax_value, uncertain, note,
                 vendor_note, delivery_on, ?3, creator_id, created_on
             FROM order_lines WHERE id = ?1"
            ),
            params![id.0, basket.0, LineStatus::New.as_str()],
        )
        .map_err(storage)?;
    Ok(LineId(connection.last_insert_rowid()))
}

/// Where line `id` came from and went to by a move.
pub(crate) fn transfers(
    connection: &Connection,
    id: LineId,
) -> Result<LineTransfers, rusqlite::Error> {
    let end = |sql: &str| {
        connection
            .query_row(sql, [id.0], |row| {
                Ok(TransferEnd {
                    line: LineId(row.get(0)?),
                    basket: BasketId(row.get(1)?),
                    basket_name: row.get(2)?,
                    vendor_name: row.get(3)?,
                    on: crate::baskets::day(row, 4)?,
                })
            })
            .optional()
    };
    Ok(LineTransfers {
        from: end("SELECT l.id, b.id, b.name, v.name, t.transferred_on
             FROM order_line_transfers t
             JOIN order_lines l ON l.id = t.from_line_id
             JOIN baskets b ON b.id = l.basket_id
             JOIN vendors v ON v.id = b.vendor_id
             WHERE t.to_line_id = ?1")?,
        to: end("SELECT l.id, b.id, b.name, v.name, t.transferred_on
             FROM order_line_transfers t
             JOIN order_lines l ON l.id = t.to_line_id
             JOIN baskets b ON b.id = l.basket_id
             JOIN vendors v ON v.id = b.vendor_id
             WHERE t.from_line_id = ?1")?,
    })
}
