// SPDX-License-Identifier: GPL-3.0-or-later
//! Invoices' adjustments and the library's reasons for them on SQLite
//! (docs/specs/acquisitions/receiving.md, items 6 and 7).
//!
//! The rules of one adjustment are checked by
//! [`elzevir_domain::acquisitions::adjustment::Adjustment::checked`]; the invoice, the fund
//! and the version read are checked here, in the command's transaction.

use elzevir_app::invoice_adjustments::{
    AdjustmentChange, AdjustmentId, AdjustmentReason, AdjustmentReasonChange, AdjustmentReasonId,
    InvoiceAdjustment, StoredAdjustment,
};
use elzevir_app::invoices::{InvoiceChangeRefusal, InvoiceId, InvoiceOutput};
use elzevir_domain::acquisitions::adjustment::{Adjustment, reason_name};
use elzevir_domain::acquisitions::fund::FundId;
use elzevir_domain::acquisitions::invoice::number_key;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::invoices::{Checked, check_fund, refused, storage};

/// Applies a change to an invoice's adjustments as `actor`.
pub(crate) fn apply(
    connection: &Connection,
    actor: Option<i64>,
    change: &AdjustmentChange,
) -> Checked<InvoiceOutput> {
    match change {
        AdjustmentChange::Add {
            invoice,
            adjustment,
            send: _,
        } => {
            let known = connection
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM invoices WHERE id = ?1)",
                    [invoice.0],
                    |row| row.get::<_, bool>(0),
                )
                .map_err(storage)?;
            if !known {
                return Err(refused(InvoiceChangeRefusal::Unknown(*invoice)));
            }
            let checked = checked(connection, actor, adjustment, None)?;
            let (amount, reason, note, fund, encumber) = columns(&checked, adjustment.fund);
            connection
                .execute(
                    "INSERT INTO invoice_adjustments
                         (invoice_id, amount, reason, note, fund_id, encumber_while_open)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![invoice.0, amount, reason, note, fund, encumber],
                )
                .map_err(storage)?;
            Ok(InvoiceOutput::AdjustmentSaved {
                id: AdjustmentId(connection.last_insert_rowid()),
                row_version: 1,
            })
        }
        AdjustmentChange::Edit {
            id,
            row_version,
            adjustment,
        } => {
            let named = current(connection, *id, *row_version)?;
            let checked = checked(connection, actor, adjustment, named)?;
            let (amount, reason, note, fund, encumber) = columns(&checked, adjustment.fund);
            connection
                .execute(
                    "UPDATE invoice_adjustments SET amount = ?2, reason = ?3, note = ?4,
                         fund_id = ?5, encumber_while_open = ?6, row_version = row_version + 1
                     WHERE id = ?1",
                    params![id.0, amount, reason, note, fund, encumber],
                )
                .map_err(storage)?;
            Ok(InvoiceOutput::AdjustmentSaved {
                id: *id,
                row_version: row_version + 1,
            })
        }
        AdjustmentChange::Delete { id, row_version } => {
            current(connection, *id, *row_version)?;
            connection
                .execute("DELETE FROM invoice_adjustments WHERE id = ?1", [id.0])
                .map_err(storage)?;
            Ok(InvoiceOutput::AdjustmentDeleted(*id))
        }
    }
}

/// The columns of a checked adjustment.
fn columns(
    adjustment: &Adjustment,
    fund: Option<FundId>,
) -> (i64, Option<&str>, &str, Option<i64>, bool) {
    (
        adjustment.amount,
        adjustment.reason.as_deref(),
        adjustment.note.as_str(),
        fund.map(|fund| fund.0),
        adjustment.encumber_while_open,
    )
}

/// The adjustment checked, with its fund, which follows the rule of the shipping fund
/// (item 6): `named` is the fund it already names.
fn checked(
    connection: &Connection,
    actor: Option<i64>,
    adjustment: &InvoiceAdjustment,
    named: Option<FundId>,
) -> Checked<Adjustment> {
    let checked = adjustment.adjustment.clone().checked().map_err(refused)?;
    check_fund(connection, actor, adjustment.fund, named)?;
    Ok(checked)
}

/// The fund of adjustment `id`; refuses an unknown adjustment, or one changed since
/// `row_version` was read.
fn current(connection: &Connection, id: AdjustmentId, row_version: i64) -> Checked<Option<FundId>> {
    let stored = connection
        .query_row(
            "SELECT fund_id, row_version FROM invoice_adjustments WHERE id = ?1",
            [id.0],
            |row| Ok((row.get::<_, Option<i64>>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(storage)?;
    let Some((fund, stored_version)) = stored else {
        return Err(refused(InvoiceChangeRefusal::UnknownAdjustment(id)));
    };
    if stored_version != row_version {
        return Err(refused(InvoiceChangeRefusal::Stale));
    }
    Ok(fund.map(FundId))
}

/// Changes the list of reasons (item 7).
pub(crate) fn change_reason(
    connection: &Connection,
    change: &AdjustmentReasonChange,
) -> Checked<InvoiceOutput> {
    let named =
        |name: &str| reason_name(name).ok_or_else(|| refused(InvoiceChangeRefusal::BadReasonName));
    match change {
        AdjustmentReasonChange::Add { name } => {
            let name = named(name)?;
            refuse_taken(connection, &name, None)?;
            connection
                .execute(
                    "INSERT INTO adjustment_reasons (name, name_key) VALUES (?1, ?2)",
                    params![name, number_key(&name)],
                )
                .map_err(storage)?;
        }
        AdjustmentReasonChange::Rename { id, name } => {
            let name = named(name)?;
            known_reason(connection, *id)?;
            refuse_taken(connection, &name, Some(*id))?;
            connection
                .execute(
                    "UPDATE adjustment_reasons SET name = ?2, name_key = ?3 WHERE id = ?1",
                    params![id.0, name, number_key(&name)],
                )
                .map_err(storage)?;
        }
        AdjustmentReasonChange::Remove { id } => {
            known_reason(connection, *id)?;
            connection
                .execute("DELETE FROM adjustment_reasons WHERE id = ?1", [id.0])
                .map_err(storage)?;
        }
    }
    Ok(InvoiceOutput::ReasonChanged)
}

fn known_reason(connection: &Connection, id: AdjustmentReasonId) -> Checked<()> {
    let known = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM adjustment_reasons WHERE id = ?1)",
            [id.0],
            |row| row.get::<_, bool>(0),
        )
        .map_err(storage)?;
    if known {
        Ok(())
    } else {
        Err(refused(InvoiceChangeRefusal::UnknownReason(id)))
    }
}

/// Refuses `name` when another reason but `except` has it without regard to case.
fn refuse_taken(
    connection: &Connection,
    name: &str,
    except: Option<AdjustmentReasonId>,
) -> Checked<()> {
    let taken = connection
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM adjustment_reasons WHERE name_key = ?1 AND id IS NOT ?2)",
            params![number_key(name), except.map(|id| id.0)],
            |row| row.get::<_, bool>(0),
        )
        .map_err(storage)?;
    if taken {
        Err(refused(InvoiceChangeRefusal::ReasonTaken))
    } else {
        Ok(())
    }
}

fn read_adjustment(row: &Row<'_>) -> Result<StoredAdjustment, rusqlite::Error> {
    Ok(StoredAdjustment {
        id: AdjustmentId(row.get(0)?),
        row_version: row.get(1)?,
        invoice: InvoiceId(row.get(2)?),
        adjustment: InvoiceAdjustment {
            adjustment: Adjustment {
                amount: row.get(3)?,
                reason: row.get(4)?,
                note: row.get(5)?,
                encumber_while_open: row.get(7)?,
            },
            fund: row.get::<_, Option<i64>>(6)?.map(FundId),
        },
    })
}

/// The adjustments of `invoice`, in the order they were added.
pub(crate) fn read_adjustments(
    connection: &Connection,
    invoice: InvoiceId,
) -> Result<Vec<StoredAdjustment>, rusqlite::Error> {
    let mut statement = connection.prepare(
        "SELECT id, row_version, invoice_id, amount, reason, note, fund_id, encumber_while_open
         FROM invoice_adjustments WHERE invoice_id = ?1 ORDER BY id",
    )?;
    statement.query_map([invoice.0], read_adjustment)?.collect()
}

/// The library's reasons, by name.
pub(crate) fn read_reasons(
    connection: &Connection,
) -> Result<Vec<AdjustmentReason>, rusqlite::Error> {
    let mut statement =
        connection.prepare("SELECT id, name FROM adjustment_reasons ORDER BY name_key, id")?;
    statement
        .query_map([], |row| {
            Ok(AdjustmentReason {
                id: AdjustmentReasonId(row.get(0)?),
                name: row.get(1)?,
            })
        })?
        .collect()
}
