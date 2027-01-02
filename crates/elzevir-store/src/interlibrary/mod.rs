// SPDX-License-Identifier: GPL-3.0-or-later
//! The interlibrary loans, on `SQLite` (docs/specs/circulation/interlibrary-loan.md).

mod arrivals;
mod asks;
mod batches;
pub(crate) mod columns;
mod copies;
mod copy_reads;
mod costs;
pub(crate) mod koha;
mod koha_copies;
mod labels;
mod messages;
mod notices;
mod own;
mod partners;
pub(crate) mod privacy;
mod request_reads;
mod requests;
mod sendings;

use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::interlibrary::{InterlibraryCommand, InterlibraryOutput};
use elzevir_app::modules::InterlibraryUse;
use rusqlite::{Connection, Row};

pub(crate) use arrivals::{at_the_desk, lent, not_ours, of_partner, wanted_back};
pub(crate) use notices::{address_again, mail_impact};

pub(crate) use sendings::{came_back, is_away, last_back};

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
        InterlibraryCommand::Heard(heard) => messages::hear(tx, heard)?,
        InterlibraryCommand::Request(command) => requests::apply(tx, command)?,
        InterlibraryCommand::Own(command) => own::apply(tx, command)?,
        InterlibraryCommand::Batch(command) => batches::apply(tx, command)?,
        InterlibraryCommand::Copy(command) => copies::apply(tx, command)?,
    };
    Ok(WriteOutput::Interlibrary(output))
}

/// A count, which is never negative.
fn count_at(row: &Row<'_>, column: usize) -> rusqlite::Result<u64> {
    Ok(row.get::<_, i64>(column)?.unsigned_abs())
}

/// How many copies from our own shelves are open.
pub(crate) fn open_copies(connection: &Connection) -> rusqlite::Result<u64> {
    copies::open(connection)
}

/// What the library keeps in the module (item 30).
pub(crate) fn in_use(connection: &Connection) -> rusqlite::Result<InterlibraryUse> {
    connection.query_row(
        "SELECT (SELECT count(*) FROM partner_libraries),
                (SELECT count(*) FROM interlibrary_requests
                 WHERE finished_on IS NULL AND shelf = 0)",
        [],
        |row| {
            Ok(InterlibraryUse {
                partners: count_at(row, 0)?,
                open: count_at(row, 1)?,
            })
        },
    )
}
