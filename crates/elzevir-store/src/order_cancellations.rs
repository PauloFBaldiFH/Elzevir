// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's reasons for cancelling an order line on SQLite
//! (docs/specs/acquisitions/orders.md, item 19), kept as the payment methods are.

use elzevir_app::baskets::BasketId;
use elzevir_app::commands::WriteRefusal;
use elzevir_app::item_deletion::KeepRecord;
use elzevir_app::order_cancellations::{
    CancelReason, CancelReasonChange, CancelReasonId, Cancellation, CancelledRecord, LineCancel,
    LineCancelled, RecordKept,
};
use elzevir_app::order_lines::{LineChangeRefusal, LineId, LineOutput};
use elzevir_domain::acquisitions::order_line::LineStatus;
use elzevir_domain::catalog::{InstanceId, WorkId};
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::baskets::Manager;
use crate::instance_deletion::{delete_instance, first_keep, keeps};
use crate::{CommandFailed, StoreError, WriteTx};

type Checked<T> = Result<T, CommandFailed<WriteRefusal>>;

fn refused(refusal: LineChangeRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::OrderLines(refusal))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// The reasons, by name without regard to case.
pub(crate) fn read(connection: &Connection) -> Result<Vec<CancelReason>, rusqlite::Error> {
    let mut statement = connection
        .prepare("SELECT id, name FROM order_cancel_reasons ORDER BY name COLLATE NAMES, id")?;
    statement
        .query_map([], |row| {
            Ok(CancelReason {
                id: CancelReasonId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect()
}

/// Whether a reason other than `id` has `name`; compared in Rust, since SQLite's `NOCASE`
/// folds ASCII letters only.
fn taken(connection: &Connection, name: &str, id: Option<CancelReasonId>) -> Checked<bool> {
    let register = "SELECT id, name FROM order_cancel_reasons";
    crate::names::taken(connection, register, [], name, id.map(|id| id.0)).map_err(storage)
}

/// Adds, renames or removes a reason (item 19).
pub(crate) fn change(connection: &Connection, change: &CancelReasonChange) -> Checked<LineOutput> {
    let change = change.clone().checked().map_err(refused)?;
    let changed = match &change {
        CancelReasonChange::Add { name } => {
            if taken(connection, name, None)? {
                return Err(refused(LineChangeRefusal::CancelReasonTaken));
            }
            connection.execute(
                "INSERT INTO order_cancel_reasons (name) VALUES (?1)",
                [name],
            )
        }
        CancelReasonChange::Rename { id, name } => {
            if taken(connection, name, Some(*id))? {
                return Err(refused(LineChangeRefusal::CancelReasonTaken));
            }
            connection.execute(
                "UPDATE order_cancel_reasons SET name = ?2 WHERE id = ?1",
                params![id.0, name],
            )
        }
        CancelReasonChange::Remove { id } => {
            connection.execute("DELETE FROM order_cancel_reasons WHERE id = ?1", [id.0])
        }
    }
    .map_err(storage)?;
    if changed == 0 {
        return Err(refused(LineChangeRefusal::UnknownCancelReason));
    }
    Ok(LineOutput::CancelReasonChanged)
}

/// When and why line `id` was cancelled.
pub(crate) fn cancellation(
    connection: &Connection,
    id: LineId,
) -> Result<Option<LineCancelled>, rusqlite::Error> {
    connection
        .query_row(
            "SELECT cancelled_on, reason FROM order_line_cancellations WHERE line_id = ?1",
            [id.0],
            |row| {
                Ok(LineCancelled {
                    on: crate::baskets::day(row, 0)?,
                    reason: row.get(1)?,
                })
            },
        )
        .optional()
}

/// What cancelling reads of a line.
struct ToCancel {
    basket: BasketId,
    row_version: i64,
    status: String,
    instance: Option<InstanceId>,
}

/// Cancels the line `asked` names (item 19): the version and who may manage the basket checked, the
/// reason's name read, a received line refused, the line marked cancelled with its day, its Items deleted when
/// nothing keeps them, its suggestion accepted again and, when asked, its record deleted
/// when nothing uses it. Koha: `Koha::Acquisition::Order::cancel`, `cancelorder.pl`.
pub(crate) fn cancel(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    asked: &LineCancel,
) -> Checked<Cancellation> {
    let reason = asked.reason;
    let reason = move |db: &Connection| reason.map(|id| reason_name(db, id)).transpose();
    cancel_for(tx, manager, asked, reason)
}

/// Cancels the line `asked` names as [`cancel`] does, for the reason `reason` gives in words.
pub(crate) fn cancel_for(
    tx: &WriteTx<'_>,
    manager: Option<&Manager>,
    asked: &LineCancel,
    reason: impl FnOnce(&Connection) -> Checked<Option<String>>,
) -> Checked<Cancellation> {
    let (id, row_version) = (asked.id, asked.row_version);
    let connection = tx.connection();
    let line = to_cancel(connection, id)?;
    crate::order_lines::basket_facts(connection, line.basket, manager)?;
    if line.row_version != row_version {
        return Err(refused(LineChangeRefusal::Stale));
    }
    if line.status == LineStatus::Cancelled.as_str() {
        return Err(refused(LineChangeRefusal::AlreadyCancelled));
    }
    if line.status == LineStatus::Complete.as_str() {
        return Err(refused(LineChangeRefusal::CancelReceived));
    }
    let reason = reason(connection)?;
    // Marked first, so the record's other lines are counted without this one.
    mark(connection, id, &asked.at, reason.as_deref())?;
    let items = crate::order_line_items::of_line(connection, id)?;
    let items = crate::item_deletion::delete_each(tx, &items)?;
    crate::order_line_suggestions::unorder(tx, id, &asked.at)?;
    let record = match line.instance {
        Some(instance) if asked.delete_record => record_fate(tx, instance)?,
        Some(_) | None => CancelledRecord::Untouched,
    };
    Ok(Cancellation {
        id,
        row_version: row_version + 1,
        items,
        record,
    })
}

/// The line as cancelling reads it.
fn to_cancel(connection: &Connection, id: LineId) -> Checked<ToCancel> {
    connection
        .query_row(
            "SELECT basket_id, row_version, status, instance_id FROM order_lines WHERE id = ?1",
            [id.0],
            |row| {
                Ok(ToCancel {
                    basket: BasketId(row.get(0)?),
                    row_version: row.get(1)?,
                    status: row.get(2)?,
                    instance: row.get::<_, Option<i64>>(3)?.map(InstanceId),
                })
            },
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(LineChangeRefusal::Unknown(id)))
}

/// The name of reason `id`.
fn reason_name(connection: &Connection, id: CancelReasonId) -> Checked<String> {
    connection
        .query_row(
            "SELECT name FROM order_cancel_reasons WHERE id = ?1",
            [id.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(LineChangeRefusal::UnknownCancelReason))
}

/// Marks line `id` cancelled on today with `reason`; a day already recorded stays, as
/// Koha keeps an older `datecancellationprinted`.
pub(crate) fn mark(
    connection: &Connection,
    id: LineId,
    at: &Zoned,
    reason: Option<&str>,
) -> Checked<()> {
    connection
        .execute(
            "UPDATE order_lines SET status = ?2, row_version = row_version + 1 WHERE id = ?1",
            params![id.0, LineStatus::Cancelled.as_str()],
        )
        .map_err(storage)?;
    connection
        .execute(
            "INSERT INTO order_line_cancellations (line_id, cancelled_on, reason)
             VALUES (?1, ?2, ?3)
             ON CONFLICT (line_id) DO UPDATE SET reason = excluded.reason",
            params![id.0, at.date().to_string(), reason],
        )
        .map_err(storage)?;
    Ok(())
}

/// Deletes the record of a cancelled line unless something keeps it: Koha's reasons in
/// its order (another line that is not cancelled, a subscription, an Item), then the
/// catalog's own.
fn record_fate(tx: &WriteTx<'_>, instance: InstanceId) -> Checked<CancelledRecord> {
    let connection = tx.connection();
    let kept = |reason| Ok(CancelledRecord::Kept { instance, reason });
    if keeps(connection, KeepRecord::Order, instance)? {
        return kept(RecordKept::OtherLines);
    }
    if keeps(connection, KeepRecord::Subscription, instance)? {
        return kept(RecordKept::Subscription);
    }
    let Some(work) = work_without_items(connection, instance)? else {
        return kept(RecordKept::Items);
    };
    if let Some(reason) = first_keep(connection, instance)? {
        return kept(RecordKept::Catalog(reason));
    }
    let work = delete_instance(tx, instance, work)?;
    Ok(CancelledRecord::Deleted { instance, work })
}

/// The Work of `instance` when it has no Item, else `None`.
fn work_without_items(connection: &Connection, instance: InstanceId) -> Checked<Option<WorkId>> {
    connection
        .query_row(
            "SELECT work_id FROM instances n
             WHERE id = ?1 AND NOT EXISTS (SELECT 1 FROM items WHERE instance_id = n.id)",
            [instance.0],
            |row| Ok(WorkId(row.get(0)?)),
        )
        .optional()
        .map_err(storage)
}
