// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.change_cancellation_reason` and the list of reasons for cancelling a hold
//! (docs/specs/circulation/holds.md, items 20 to 24).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::hold_reasons::{
    CancellationReason, CancellationReasonId, ReasonChange, ReasonRefusal, checked_reason_change,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: ReasonRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Reason(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Whether another reason than `id` has `name`, ignoring case.
fn taken(connection: &Connection, name: &str, id: Option<i64>) -> rusqlite::Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM hold_cancellation_reasons WHERE name = ?1 AND id IS NOT ?2",
            params![name, id],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

/// Applies `circ.change_cancellation_reason` (item 20).
pub(crate) fn change(connection: &Connection, change: &ReasonChange) -> Applied {
    let change = checked_reason_change(change.clone()).map_err(refused)?;
    let changed = match &change {
        ReasonChange::Add { name } => {
            if taken(connection, name, None).map_err(storage)? {
                return Err(refused(ReasonRefusal::Taken));
            }
            connection
                .execute(
                    "INSERT INTO hold_cancellation_reasons (name) VALUES (?1)",
                    [name],
                )
                .map_err(storage)?
        }
        ReasonChange::Rename { id, name } => {
            if taken(connection, name, Some(id.0)).map_err(storage)? {
                return Err(refused(ReasonRefusal::Taken));
            }
            connection
                .execute(
                    "UPDATE hold_cancellation_reasons SET name = ?2 WHERE id = ?1",
                    params![id.0, name],
                )
                .map_err(storage)?
        }
        ReasonChange::Remove { id } => connection
            .execute(
                "DELETE FROM hold_cancellation_reasons WHERE id = ?1",
                [id.0],
            )
            .map_err(storage)?,
    };
    if changed == 0 {
        return Err(refused(ReasonRefusal::Unknown));
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::CancellationReasonChanged,
    ))
}

/// The reason's name, when it exists (item 21).
pub(crate) fn name(
    connection: &Connection,
    reason: CancellationReasonId,
) -> rusqlite::Result<Option<String>> {
    connection
        .query_row(
            "SELECT name FROM hold_cancellation_reasons WHERE id = ?1",
            [reason.0],
            |row| row.get(0),
        )
        .optional()
}

/// Every reason, by name.
pub(crate) fn reasons(connection: &Connection) -> rusqlite::Result<Vec<CancellationReason>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name FROM hold_cancellation_reasons ORDER BY name COLLATE NOCASE, id",
    )?;
    statement
        .query_map([], |row| {
            Ok(CancellationReason {
                id: CancellationReasonId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect()
}
