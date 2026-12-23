// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing the receipt of an order line on SQLite (docs/specs/acquisitions/receiving.md,
//! item 20; Koha: `C4::Acquisition::CancelReceipt`).
//!
//! What undoing does to the line is decided by
//! [`elzevir_domain::acquisitions::receipt::Undoable`]; the line, its basket, its
//! receipt, its parent and its Items are read here, in the command's transaction.

use elzevir_app::invoices::{InvoiceChangeRefusal, InvoiceCommand, InvoiceOutput};
use elzevir_app::item_deletion::DeletedResult;
use elzevir_app::order_line_items::ON_ORDER;
use elzevir_app::order_lines::LineId;
use elzevir_app::order_receipts::{ReceiptUndo, Undone};
use elzevir_app::quality_rules::{FIRST_COPY_RETURNED, FirstCopy};
use elzevir_domain::acquisitions::amount::Amount;
use elzevir_domain::acquisitions::basket::ItemsMade;
use elzevir_domain::acquisitions::rate::TaxRate;
use elzevir_domain::acquisitions::receipt::{Parent, UndoRefusal, UndoShape, Undoable};
use elzevir_domain::acquisitions::receiving_price::{ordering_tax_value, receiving_tax_value};
use elzevir_domain::catalog::{InstanceId, ItemId};
use rusqlite::{Connection, OptionalExtension, params};

use crate::catalog::record_changed;
use crate::invoices::{Checked, refused, storage};
use crate::order_receipts::items_on_order;
use crate::{CommandFailed, WriteTx};

/// What undoing reads of the received line, its basket and its receipt.
struct ReceivedLine {
    row_version: i64,
    instance: Option<InstanceId>,
    quantity: u16,
    standing: bool,
    items_made: Option<ItemsMade>,
    received: bool,
    parent: Option<LineId>,
    invoice_closed: bool,
}

/// Undoes the receipt of `undo.line` (item 20): the line is ordered again, or merged back
/// into the line it was split from.
pub(crate) fn undo_receipt(tx: &WriteTx<'_>, undo: &ReceiptUndo) -> Checked<InvoiceOutput> {
    let connection = tx.connection();
    let line = read_received(connection, undo.line)?;
    if line.row_version != undo.line_version {
        let repeated = crate::order_receipts::already_recorded(
            tx,
            undo.line,
            |command| matches!(command, InvoiceCommand::UndoReceipt(recorded) if recorded == undo),
        )?;
        return Err(refused(if repeated {
            InvoiceChangeRefusal::AlreadyUndone
        } else {
            InvoiceChangeRefusal::LineStale
        }));
    }
    let parent = match line.parent {
        Some(parent) => Some((parent, parent_state(connection, parent)?)),
        None => None,
    };
    let shape = Undoable {
        received: line.received,
        standing: line.standing,
        parent: parent.map(|(_, state)| state),
    }
    .undo()
    .map_err(|refusal| match (refusal, parent) {
        (UndoRefusal::ParentReceived, Some((parent, _))) => {
            refused(InvoiceChangeRefusal::ParentReceived(parent))
        }
        (UndoRefusal::NotReceived, _) => refused(InvoiceChangeRefusal::NotReceived),
        _ => refused(InvoiceChangeRefusal::ParentGone),
    })?;
    // Elzevir's own refusal: a closed invoice's spending stays as it was closed.
    if line.invoice_closed {
        return Err(refused(InvoiceChangeRefusal::UndoOnClosedInvoice));
    }
    let awaiting = parent.map_or(undo.line, |(parent, _)| parent);
    let items = items_on_order(connection, undo.line).map_err(storage)?;
    if line.items_made.unwrap_or(undo.library) == ItemsMade::Receiving {
        delete_made(tx, &items)?;
    } else {
        give_back(connection, &items, awaiting, undo)?;
        if let Some(instance) = line.instance
            && !items.is_empty()
        {
            record_changed(tx, instance).map_err(CommandFailed::from)?;
        }
    }
    match shape {
        UndoShape::Itself => {
            reopen(connection, undo.line)?;
            crate::order_arrivals::untell(connection, undo.line).map_err(storage)?;
        }
        UndoShape::IntoParent { grows } => {
            if grows {
                grow(connection, awaiting, line.quantity, undo)?;
            }
            connection
                .execute("DELETE FROM order_lines WHERE id = ?1", [undo.line.0])
                .map_err(storage)?;
        }
    }
    if let Some(instance) = line.instance {
        announce_no_copy(tx, instance)?;
    }
    Ok(InvoiceOutput::ReceiptUndone(Undone {
        awaiting,
        merged: shape != UndoShape::Itself,
    }))
}

/// Says that no receipt of `instance` is left (docs/specs/catalog/quality-rules.md, items
/// 26 and 27).
fn announce_no_copy(tx: &WriteTx<'_>, instance: InstanceId) -> Checked<()> {
    let left: bool = tx
        .connection()
        .query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM order_lines l JOIN order_line_receipts r ON r.line_id = l.id
                 WHERE l.instance_id = ?1 AND r.received_on IS NOT NULL)",
            [instance.0],
            |row| row.get(0),
        )
        .map_err(storage)?;
    if !left {
        tx.emit_effect(
            FIRST_COPY_RETURNED,
            &FirstCopy {
                instance,
                received_on: None,
            },
        )
        .map_err(CommandFailed::from)?;
    }
    Ok(())
}

fn read_received(connection: &Connection, id: LineId) -> Checked<ReceivedLine> {
    let found = connection
        .query_row(
            "SELECT l.row_version, l.instance_id, l.quantity, b.standing, b.items_made,
                 r.received_on IS NOT NULL, r.parent_id, coalesce(i.closed_on IS NOT NULL, 0)
             FROM order_lines l
             JOIN baskets b ON b.id = l.basket_id
             LEFT JOIN order_line_receipts r ON r.line_id = l.id
             LEFT JOIN invoices i ON i.id = r.invoice_id
             WHERE l.id = ?1",
            [id.0],
            |row| {
                Ok(ReceivedLine {
                    row_version: row.get(0)?,
                    instance: row.get::<_, Option<i64>>(1)?.map(InstanceId),
                    quantity: row.get(2)?,
                    standing: row.get(3)?,
                    items_made: row
                        .get::<_, Option<String>>(4)?
                        .as_deref()
                        .and_then(ItemsMade::from_name),
                    received: row.get::<_, Option<bool>>(5)?.unwrap_or(false),
                    parent: row.get::<_, Option<i64>>(6)?.map(LineId),
                    invoice_closed: row.get(7)?,
                })
            },
        )
        .optional()
        .map_err(storage)?;
    found.ok_or_else(|| refused(InvoiceChangeRefusal::UnknownLine(id)))
}

/// Whether `parent` still exists and whether it was received in full since.
fn parent_state(connection: &Connection, parent: LineId) -> Checked<Parent> {
    let received = connection
        .query_row(
            "SELECT r.received_on IS NOT NULL FROM order_lines l
             LEFT JOIN order_line_receipts r ON r.line_id = l.id
             WHERE l.id = ?1",
            [parent.0],
            |row| row.get::<_, Option<bool>>(0),
        )
        .optional()
        .map_err(storage)?;
    Ok(match received {
        None => Parent::Gone,
        Some(Some(true)) => Parent::Received,
        Some(_) => Parent::Awaiting,
    })
}

/// Deletes the Items made on receiving with the catalog's Item deletion; one the catalog
/// keeps refuses the whole undo, naming it.
///
/// Koha: `_cancel_items_receipt` deletes them with plain SQL, whatever holds them.
fn delete_made(tx: &WriteTx<'_>, items: &[ItemId]) -> Checked<()> {
    let outcomes = crate::item_deletion::delete_each(tx, items)?;
    if let Some((item, reason)) = outcomes.iter().find_map(|outcome| match outcome.result {
        DeletedResult::Refused(reason) => Some((outcome.item, reason)),
        DeletedResult::Deleted | DeletedResult::Gone => None,
    }) {
        return Err(refused(InvoiceChangeRefusal::ItemKept { item, reason }));
    }
    Ok(())
}

/// Gives the line's other Items to `awaiting`, the line that awaits the copies now, with
/// the not-for-loan number the library sets on undoing.
///
/// Koha: `_cancel_items_receipt` (`ModItemOrder`), then
/// `AcqItemSetSubfieldsWhenReceiptIsCancelled`.
fn give_back(
    connection: &Connection,
    items: &[ItemId],
    awaiting: LineId,
    undo: &ReceiptUndo,
) -> Checked<()> {
    let mut moved = connection
        .prepare_cached("UPDATE order_line_items SET line_id = ?2 WHERE item_id = ?1")
        .map_err(storage)?;
    let mut status = connection
        .prepare_cached(
            "UPDATE items SET not_for_loan = ?2, row_version = row_version + 1
             WHERE id = ?1 AND not_for_loan <> ?2",
        )
        .map_err(storage)?;
    for item in items {
        moved
            .execute(params![item.0, awaiting.0])
            .map_err(storage)?;
        let current: i64 = connection
            .query_row(
                "SELECT not_for_loan FROM items WHERE id = ?1",
                [item.0],
                |row| row.get(0),
            )
            .map_err(storage)?;
        status
            .execute(params![
                item.0,
                undo.item_status.status_after(current, ON_ORDER)
            ])
            .map_err(storage)?;
    }
    Ok(())
}

/// Orders a line received in full again: nothing received, no day or invoice. Its fund,
/// prices on receiving and invoice price stay, as in Koha.
fn reopen(connection: &Connection, line: LineId) -> Checked<()> {
    connection
        .execute(
            "UPDATE order_lines SET received = 0, status = 'ordered',
                 row_version = row_version + 1
             WHERE id = ?1",
            [line.0],
        )
        .map_err(storage)?;
    connection
        .execute(
            "UPDATE order_line_receipts SET received_on = NULL, invoice_id = NULL
             WHERE line_id = ?1",
            [line.0],
        )
        .map_err(storage)?;
    Ok(())
}

/// Gives `copies` back to `parent`, which is ordered again with its tax values computed
/// again for its new quantity (item 13); the tax value on receiving only where the line
/// keeps a tax rate on receiving, as Koha's SQL multiplies by `NULL` otherwise.
fn grow(connection: &Connection, parent: LineId, copies: u16, undo: &ReceiptUndo) -> Checked<()> {
    let (quantity, estimated, rate, unit, receiving_rate) = connection
        .query_row(
            "SELECT l.quantity, l.estimated_tax_excluded, l.tax_rate, l.unit_tax_excluded,
                 r.tax_rate
             FROM order_lines l LEFT JOIN order_line_receipts r ON r.line_id = l.id
             WHERE l.id = ?1",
            [parent.0],
            |row| {
                Ok((
                    row.get::<_, u16>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, i64>(2)?,
                    row.get::<_, i64>(3)?,
                    row.get::<_, Option<i64>>(4)?,
                ))
            },
        )
        .map_err(storage)?;
    let quantity = quantity.saturating_add(copies);
    let amount = |millionths| Amount::from_millionths(millionths).map_err(stored);
    let tax_rate = |rate| TaxRate::from_ten_thousandths(rate).map_err(stored);
    let ordering = ordering_tax_value(amount(estimated)?, tax_rate(rate)?, quantity, undo.rounding);
    connection
        .execute(
            "UPDATE order_lines SET quantity = ?2, status = 'ordered', tax_value = ?3,
                 row_version = row_version + 1
             WHERE id = ?1",
            params![parent.0, quantity, ordering.millionths()],
        )
        .map_err(storage)?;
    if let Some(rate) = receiving_rate {
        let receiving =
            receiving_tax_value(amount(unit)?, tax_rate(rate)?, quantity, undo.rounding);
        connection
            .execute(
                "UPDATE order_line_receipts SET tax_value = ?2 WHERE line_id = ?1",
                params![parent.0, receiving.millionths()],
            )
            .map_err(storage)?;
    }
    Ok(())
}

/// A stored amount or rate out of range, as a storage failure.
fn stored(error: impl std::fmt::Display) -> CommandFailed<elzevir_app::commands::WriteRefusal> {
    storage(rusqlite::Error::FromSqlConversionFailure(
        0,
        rusqlite::types::Type::Integer,
        error.to_string().into(),
    ))
}
