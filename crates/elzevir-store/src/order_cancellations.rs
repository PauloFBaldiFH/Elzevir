// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's reasons for cancelling an order line on SQLite
//! (docs/specs/acquisitions/orders.md, item 19), kept as the payment methods are.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::order_cancellations::{CancelReason, CancelReasonChange, CancelReasonId};
use elzevir_app::order_lines::LineChangeRefusal;
use rusqlite::{Connection, params};

use crate::{CommandFailed, StoreError};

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
        .prepare("SELECT id, name FROM order_cancel_reasons ORDER BY name COLLATE NOCASE, id")?;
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
    let wanted = name.to_lowercase();
    Ok(read(connection)
        .map_err(storage)?
        .into_iter()
        .any(|reason| Some(reason.id) != id && reason.name.to_lowercase() == wanted))
}

/// Adds, renames or removes a reason (item 19).
pub(crate) fn change(connection: &Connection, change: &CancelReasonChange) -> Checked<()> {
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
    Ok(())
}
