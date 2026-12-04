// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.transfer` and `circ.cancel_transfer`, and the transfers to receive
//! (docs/specs/circulation/transfers.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckinRefusal, CheckinRequest, checked_barcode};
use elzevir_app::transfers::{
    IncomingTransfer, TransferId, TransferOutcome, TransferRefusal, TransferRequest, Transferred,
};
use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::hold::HoldItem;
use rusqlite::{Connection, OptionalExtension, params};

use crate::circulation_rules::read_rules;
use crate::holds::{CheckinItem, hold_at_checkin};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn refused(refusal: TransferRefusal) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Transfer(
        refusal,
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// What the transfer reads of the Item.
struct Item {
    id: i64,
    home: BranchId,
    policy: PolicyId,
    instance: i64,
    not_for_loan: i64,
    on_loan: bool,
}

fn find_item(connection: &Connection, barcode: &str) -> rusqlite::Result<Option<Item>> {
    connection
        .query_row(
            "SELECT i.id, i.home_branch, i.policy_id, i.instance_id, i.not_for_loan,
                    EXISTS (SELECT 1 FROM loans l WHERE l.item_id = i.id)
             FROM items i WHERE i.barcode = ?1",
            [barcode],
            |row| {
                Ok(Item {
                    id: row.get(0)?,
                    home: BranchId(row.get(1)?),
                    policy: PolicyId(row.get(2)?),
                    instance: row.get(3)?,
                    not_for_loan: row.get(4)?,
                    on_loan: row.get(5)?,
                })
            },
        )
        .optional()
}

fn branch_exists(connection: &Connection, branch: BranchId) -> rusqlite::Result<bool> {
    connection
        .query_row("SELECT 1 FROM branches WHERE id = ?1", [branch.0], |_| {
            Ok(())
        })
        .optional()
        .map(|found| found.is_some())
}

/// Applies `circ.transfer` inside the writer's transaction: a loan ends first, a hold
/// holds the Item back unless the staff ignore it, and the Item leaves the desk's branch.
///
/// Koha: `C4::Circulation::transferbook` and `C4::Items::ModItemTransfer`.
pub(crate) fn transfer(connection: &Connection, request: &TransferRequest) -> Applied {
    let barcode = checked_barcode(&request.barcode)
        .ok_or_else(|| refused(TransferRefusal::UnknownBarcode))?;
    let item = find_item(connection, barcode)
        .map_err(storage)?
        .ok_or_else(|| refused(TransferRefusal::UnknownBarcode))?;
    for branch in [request.from, request.to] {
        if !branch_exists(connection, branch).map_err(storage)? {
            return Err(refused(TransferRefusal::UnknownBranch));
        }
    }
    if request.from == request.to {
        return Err(refused(TransferRefusal::SameBranch));
    }
    let returned_from = if item.on_loan {
        let checkin = CheckinRequest {
            barcode: barcode.to_owned(),
            desk: request.from,
            at: request.at.clone(),
            record_local_use: false,
        };
        match crate::returns::checkin(connection, &checkin) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(back))) => back.patron,
            Err(CommandFailed::Rejected(WriteRefusal::Circulation(
                CirculationRefusal::Checkin(CheckinRefusal::Withdrawn),
            ))) => return Err(refused(TransferRefusal::Withdrawn)),
            Err(failed) => return Err(failed),
            Ok(_) => None,
        }
    } else {
        None
    };
    let rules = read_rules(connection).map_err(storage)?;
    let at_desk = CheckinItem {
        item: HoldItem {
            id: ItemId(item.id),
            home: item.home,
            holding: request.from,
            policy: item.policy,
        },
        instance: item.instance,
        not_for_loan: item.not_for_loan,
    };
    let hold = hold_at_checkin(connection, &rules, &at_desk).map_err(storage)?;
    let outcome = match hold {
        Some(found) if !request.ignore_hold => TransferOutcome::HoldFound(found),
        ignored => {
            send(connection, item.id, request).map_err(storage)?;
            TransferOutcome::Sent { ignored }
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::Transferred(
        Transferred {
            item: ItemId(item.id),
            returned_from,
            outcome,
        },
    )))
}

/// The Item is at the desk's branch and in transit; a manual transfer replaces any open
/// one (Koha: `request_transfer` with `replace`).
fn send(connection: &Connection, item: i64, request: &TransferRequest) -> rusqlite::Result<()> {
    connection.execute(
        "UPDATE items SET holding_branch = ?2, row_version = row_version + 1 WHERE id = ?1",
        params![item, request.from.0],
    )?;
    connection.execute(
        "DELETE FROM transfers WHERE item_id = ?1 AND arrived_at IS NULL",
        [item],
    )?;
    connection.execute(
        "INSERT INTO transfers (item_id, from_branch, to_branch, reason, sent_at)
         VALUES (?1, ?2, ?3, 'Manual', ?4)",
        params![item, request.from.0, request.to.0, request.at.to_string()],
    )?;
    Ok(())
}

/// Applies `circ.cancel_transfer`: the open transfer ends and the Item stays at the
/// branch it left (Koha: `Koha::Item::Transfer::cancel`).
pub(crate) fn cancel(connection: &Connection, transfer: TransferId) -> Applied {
    let removed = connection
        .execute(
            "DELETE FROM transfers WHERE id = ?1 AND arrived_at IS NULL",
            [transfer.0],
        )
        .map_err(storage)?;
    if removed == 0 {
        return Err(refused(TransferRefusal::NoTransfer));
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::TransferCancelled,
    ))
}

/// The open transfers to `branch`, the oldest first (Koha: `circ/transferstoreceive.pl`).
pub(crate) fn to_receive(
    connection: &Connection,
    branch: BranchId,
) -> rusqlite::Result<Vec<IncomingTransfer>> {
    let mut statement = connection.prepare_cached(
        "SELECT t.id, t.item_id, i.barcode, n.title, i.call_number, b.name, t.sent_at,
                t.reason
         FROM transfers t
         JOIN items i ON i.id = t.item_id
         JOIN instances n ON n.id = i.instance_id
         JOIN branches b ON b.id = t.from_branch
         WHERE t.to_branch = ?1 AND t.arrived_at IS NULL
         ORDER BY t.sent_at, t.id",
    )?;
    let rows = statement.query_map([branch.0], |row| {
        let sent_at: String = row.get(6)?;
        Ok(IncomingTransfer {
            id: TransferId(row.get(0)?),
            item: ItemId(row.get(1)?),
            barcode: row.get(2)?,
            title: row.get(3)?,
            call_number: row.get(4)?,
            from: row.get(5)?,
            sent_at: sent_at.parse().map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    6,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?,
            reason: row.get(7)?,
        })
    })?;
    rows.collect()
}
