// SPDX-License-Identifier: GPL-3.0-or-later
//! The circulation choices on SQLite (ADR 0021, item 4;
//! docs/specs/operations/policy-choices.md, items 12 to 16): one row of
//! `circulation_settings`, written through the writer. Each choice has its own statement,
//! chosen by an exhaustive match, so a choice added to the registry does not compile until
//! it says which column it writes.

use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsRefusal,
};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use rusqlite::{Connection, params};

use crate::{CommandFailed, StoreError, WriteTx};

/// The value a column holds: `NULL` empties it.
fn stored(value: Option<ChoiceValue>) -> Option<i64> {
    value.map(|value| match value {
        ChoiceValue::Boolean(on) => i64::from(on),
    })
}

/// Writes `value` into the choice's column; with `row_version`, only if the row is still
/// at that version. Says whether the row changed.
fn write(
    connection: &Connection,
    choice: Choice,
    value: Option<ChoiceValue>,
    row_version: Option<i64>,
) -> Result<bool, StoreError> {
    let sql = match choice.0 {
        ChoiceKey::ReturnBeforeExpiry => {
            "UPDATE circulation_settings
                SET return_before_expiry = ?1, row_version = row_version + 1
              WHERE id = 1 AND (?2 IS NULL OR row_version = ?2)"
        }
    };
    Ok(connection.execute(sql, params![stored(value), row_version])? == 1)
}

/// Applies a circulation choices command.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &CirculationSettingsCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    command.check().map_err(refused)?;
    let connection = tx.connection();
    match command {
        CirculationSettingsCommand::Save {
            choice,
            value,
            row_version,
        } => {
            if !write(connection, *choice, Some(*value), Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::Reset {
            choice,
            row_version,
        } => {
            if !write(connection, *choice, None, Some(*row_version))? {
                return Err(refused(CirculationSettingsRefusal::Stale));
            }
        }
        CirculationSettingsCommand::MigrateKoha { values } => {
            for (choice, value) in values {
                write(connection, *choice, Some(*value), None)?;
            }
        }
    }
    Ok(WriteOutput::CirculationSettings)
}

fn refused(refusal: CirculationSettingsRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::CirculationSettings(refusal))
}
