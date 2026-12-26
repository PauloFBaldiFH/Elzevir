// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.change_payment_method`: the register of the methods the library receives payments
//! in (docs/specs/circulation/account.md, items 50 to 53).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::patron_payment_methods::{
    PaymentMethod, PaymentMethodChange, PaymentMethodId, PaymentMethodRefusal,
};
use rusqlite::{Connection, OptionalExtension, params};

use crate::{CommandFailed, StoreError};

const fn refused(refusal: PaymentMethodRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(
        CirculationRefusal::PaymentMethod(refusal),
    ))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Migration 284: the name of the method a payment was received in. Running it again
/// changes nothing.
pub(crate) fn add_column(connection: &Connection) -> rusqlite::Result<()> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('account_lines')
                        WHERE name = 'payment_method')",
        [],
        |row| row.get(0),
    )?;
    if present {
        return Ok(());
    }
    connection.execute_batch("ALTER TABLE account_lines ADD COLUMN payment_method TEXT")
}

/// Whether the method `name` is cash, whatever the case of its letters; `None` when the
/// register has none of that name.
pub(crate) fn cash_of(connection: &Connection, name: &str) -> rusqlite::Result<Option<bool>> {
    connection
        .query_row(
            "SELECT is_cash FROM patron_payment_methods WHERE name = ?1 COLLATE NOCASE",
            [name],
            |row| row.get(0),
        )
        .optional()
}

/// Adds, renames or removes a method (item 50).
pub(crate) fn change(
    connection: &Connection,
    change: &PaymentMethodChange,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    let change = change.clone().checked().map_err(refused)?;
    let taken = |name: &str, but: Option<i64>| -> Result<(), CommandFailed<WriteRefusal>> {
        connection
            .query_row(
                "SELECT 1 FROM patron_payment_methods WHERE name = ?1 AND id IS NOT ?2",
                params![name, but],
                |_| Ok(()),
            )
            .optional()
            .map_err(storage)?
            .map_or(Ok(()), |()| Err(refused(PaymentMethodRefusal::Taken)))
    };
    let changed = match &change {
        PaymentMethodChange::Add { name } => {
            taken(name, None)?;
            connection.execute(
                "INSERT INTO patron_payment_methods (name) VALUES (?1)",
                [name],
            )
        }
        PaymentMethodChange::Rename { id, name } => {
            taken(name, Some(id.0))?;
            connection.execute(
                "UPDATE patron_payment_methods SET name = ?2 WHERE id = ?1",
                params![id.0, name],
            )
        }
        PaymentMethodChange::SetCash { id, is_cash } => connection.execute(
            "UPDATE patron_payment_methods SET is_cash = ?2 WHERE id = ?1",
            params![id.0, is_cash],
        ),
        PaymentMethodChange::Remove { id } => {
            connection.execute("DELETE FROM patron_payment_methods WHERE id = ?1", [id.0])
        }
    }
    .map_err(storage)?;
    if changed == 0 {
        return Err(refused(PaymentMethodRefusal::Unknown));
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::PaymentMethodChanged,
    ))
}

/// Every method, by name.
pub(crate) fn methods(connection: &Connection) -> rusqlite::Result<Vec<PaymentMethod>> {
    let mut statement = connection.prepare_cached(
        "SELECT id, name, is_cash FROM patron_payment_methods ORDER BY name COLLATE NOCASE, id",
    )?;
    statement
        .query_map([], |row| {
            Ok(PaymentMethod {
                id: PaymentMethodId(row.get(0)?),
                name: row.get(1)?,
                is_cash: row.get(2)?,
            })
        })?
        .collect()
}

/// Whether the register has a method to choose.
pub(crate) fn any(connection: &Connection) -> rusqlite::Result<bool> {
    connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM patron_payment_methods)",
        [],
        |row| row.get(0),
    )
}

/// The name of a method of the register, and whether it is cash.
pub(crate) fn stated(
    connection: &Connection,
    method: PaymentMethodId,
) -> rusqlite::Result<Option<(String, bool)>> {
    connection
        .query_row(
            "SELECT name, is_cash FROM patron_payment_methods WHERE id = ?1",
            [method.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
}
