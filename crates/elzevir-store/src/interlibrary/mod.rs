// SPDX-License-Identifier: GPL-3.0-or-later
//! The interlibrary loans, on `SQLite` (docs/specs/circulation/interlibrary-loan.md).

mod partners;

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput};
use rusqlite::Connection;

use crate::{CommandFailed, WriteTx};

/// Applies one command inside the writer's transaction.
pub(crate) fn apply(
    tx: &WriteTx<'_>,
    command: &InterlibraryCommand,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let output = match command {
        InterlibraryCommand::Partner(command) => {
            InterlibraryOutput::Partner(partners::apply(tx.connection(), command)?)
        }
    };
    Ok(WriteOutput::Interlibrary(output))
}

/// How many partners the library keeps.
pub(crate) fn partner_count(connection: &Connection) -> rusqlite::Result<u64> {
    connection
        .query_row("SELECT count(*) FROM partner_libraries", [], |row| {
            row.get::<_, i64>(0)
        })
        .map(|count| u64::try_from(count).unwrap_or(0))
}
