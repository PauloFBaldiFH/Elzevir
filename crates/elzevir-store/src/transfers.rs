// SPDX-License-Identifier: GPL-3.0-or-later
//! `circ.transfer` and `circ.cancel_transfer`, and the transfers to receive
//! (docs/specs/circulation/transfers.md).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::loans::{CheckinRefusal, CheckinRequest, checked_barcode};
use elzevir_app::transfers::{
    BranchWork, IncomingTransfer, MAX_LIMIT_PAIRS, TransferId, TransferLimitsChange,
    TransferOutcome, TransferRefusal, TransferRequest, Transferred, limits_mark,
};
use elzevir_domain::catalog::{BranchId, ItemId, PolicyId};
use elzevir_domain::checkin::LoanOutcome;
use elzevir_domain::hold::HoldItem;
use elzevir_domain::policy::CirculationPolicy;
use jiff::Zoned;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension, params};

use crate::circulation_rules::read_rules;
use crate::course_rules::current_policy;
use crate::holds::{CheckinItem, hold_at_checkin};
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

pub(crate) fn refused(refusal: TransferRefusal) -> CommandFailed<WriteRefusal> {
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
    on_loan: bool,
}

fn find_item(
    connection: &Connection,
    barcode: &str,
    today: Date,
) -> rusqlite::Result<Option<Item>> {
    connection
        .query_row(
            "SELECT i.id, i.home_branch, i.policy_id, i.instance_id,
                    EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
             FROM items i WHERE i.barcode = ?1",
            [crate::policy::scanned_barcode(connection, barcode)?],
            |row| {
                Ok(Item {
                    id: row.get(0)?,
                    home: BranchId(row.get(1)?),
                    policy: current_policy(
                        connection,
                        ItemId(row.get(0)?),
                        PolicyId(row.get(2)?),
                        today,
                    )?,
                    instance: row.get(3)?,
                    on_loan: row.get(4)?,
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
pub(crate) fn transfer(
    connection: &Connection,
    request: &TransferRequest,
    policy: &CirculationPolicy,
) -> Applied {
    let barcode = checked_barcode(&request.barcode)
        .ok_or_else(|| refused(TransferRefusal::UnknownBarcode))?;
    let item = find_item(connection, barcode, request.at.date())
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
    if blocked(connection, item.policy, request.from, request.to).map_err(storage)? {
        return Err(refused(TransferRefusal::NotAllowed));
    }
    let returned_from = if item.on_loan {
        let checkin = CheckinRequest {
            barcode: barcode.to_owned(),
            desk: request.from,
            at: request.at.clone(),
            returned: None,
            at_desk: false,
            parts_checked: true,
            fill_hold: false,
            branch_desk: None,
        };
        match crate::returns::checkin(connection, &checkin, policy) {
            Ok(WriteOutput::Circulation(CirculationOutput::CheckedIn(back)))
                if back.loan == LoanOutcome::KeptLost =>
            {
                return Err(refused(TransferRefusal::KeptLost));
            }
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
    };
    let today = request.at.date();
    let hold =
        hold_at_checkin(connection, &rules, &at_desk, ((today, today), policy)).map_err(storage)?;
    let mut hold_back = false;
    let outcome = match hold {
        Some(found) if !request.ignore_hold => TransferOutcome::HoldFound(found),
        ignored => {
            hold_back = put_back_unless_for(connection, item.id, Some(request.to), policy)
                .map_err(storage)?;
            send(connection, item.id, request).map_err(storage)?;
            TransferOutcome::Sent { ignored }
        }
    };
    Ok(WriteOutput::Circulation(CirculationOutput::Transferred(
        Transferred {
            item: ItemId(item.id),
            returned_from,
            outcome,
            hold_back,
        },
    )))
}

/// The hold set aside with the Item goes back to the head of the queue, for the Item goes
/// somewhere else or nowhere, unless it was on its way to `to` for it (holds.md, item 16b).
fn put_back_unless_for(
    connection: &Connection,
    item: i64,
    to: Option<BranchId>,
    policy: &CirculationPolicy,
) -> rusqlite::Result<bool> {
    let still_for_it = connection
        .prepare_cached(
            "SELECT 1 FROM holds WHERE item_id = ?1 AND found = 'T' AND pickup_id = ?2",
        )?
        .exists(params![item, to.map(|to| to.0)])?;
    if still_for_it {
        return Ok(false);
    }
    Ok(crate::holds::put_back(connection, item, None, policy)?.is_some())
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
/// branch it left (Koha: `Koha::Item::Transfer::cancel`). A hold it travelled for goes back
/// to the head of the queue, where the next check-in finds it (holds.md, item 16b).
pub(crate) fn cancel(
    connection: &Connection,
    transfer: TransferId,
    policy: &CirculationPolicy,
) -> Applied {
    let item: Option<i64> = connection
        .query_row(
            "DELETE FROM transfers WHERE id = ?1 AND arrived_at IS NULL RETURNING item_id",
            [transfer.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?;
    let Some(item) = item else {
        return Err(refused(TransferRefusal::NoTransfer));
    };
    let hold_back = put_back_unless_for(connection, item, None, policy).map_err(storage)?;
    Ok(WriteOutput::Circulation(
        CirculationOutput::TransferCancelled { hold_back },
    ))
}

/// Ends the open transfer of an Item that leaves on loan, and says which it was, for the
/// checkout to be undone.
///
/// Koha: `C4::Circulation::AddIssue` ("Forced branchtransfer").
pub(crate) fn end_at_checkout(
    connection: &Connection,
    item: i64,
    at: &str,
) -> rusqlite::Result<Option<i64>> {
    connection
        .query_row(
            "UPDATE transfers SET arrived_at = ?2 WHERE item_id = ?1 AND arrived_at IS NULL
             RETURNING id",
            params![item, at],
            |row| row.get(0),
        )
        .optional()
}

/// A stored moment; `column` is the one it was read from.
fn moment(text: &str, column: usize) -> rusqlite::Result<Zoned> {
    crate::renewals::zoned(text, column)
}

/// What waits at each branch, by name (item 25).
pub(crate) fn network_work(connection: &Connection) -> rusqlite::Result<Vec<BranchWork>> {
    let mut work = connection
        .prepare_cached(
            "SELECT b.id, b.name,
                    (SELECT count(*) FROM hold_designations d JOIN holds h ON h.id = d.hold_id
                     WHERE d.branch_id = b.id AND h.found IS NULL),
                    (SELECT count(*) FROM transfers t
                     WHERE t.from_branch = b.id AND t.arrived_at IS NULL
                       AND t.to_branch <> t.from_branch
                       AND NOT EXISTS
                           (SELECT 1 FROM shipment_items s WHERE s.transfer_id = t.id))
             FROM branches b ORDER BY b.name COLLATE NAMES, b.id",
        )?
        .query_map([], |row| {
            Ok(BranchWork {
                branch: BranchId(row.get(0)?),
                name: row.get(1)?,
                to_pull: row.get(2)?,
                unlisted: row.get(3)?,
                coming: Vec::new(),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut statement = connection
        .prepare_cached("SELECT to_branch, sent_at FROM transfers WHERE arrived_at IS NULL")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        let (to, sent_at): (i64, String) = (row.get(0)?, row.get(1)?);
        if let Some(branch) = work.iter_mut().find(|one| one.branch.0 == to) {
            branch.coming.push(moment(&sent_at, 1)?);
        }
    }
    Ok(work)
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
            sent_at: moment(&sent_at, 6)?,
            reason: row.get(7)?,
        })
    })?;
    rows.collect()
}

/// Whether a limit forbids the Items of `policy` to go from `from` to `to`; an Item may
/// always stay where it is (item 11).
///
/// Koha: `Koha::Item::can_be_transferred`, `C4::Circulation::IsBranchTransferAllowed`.
pub(crate) fn blocked(
    connection: &Connection,
    policy: PolicyId,
    from: BranchId,
    to: BranchId,
) -> rusqlite::Result<bool> {
    if from == to {
        return Ok(false);
    }
    connection
        .query_row(
            "SELECT 1 FROM transfer_limits
             WHERE policy_id = ?1 AND from_branch = ?2 AND to_branch = ?3",
            params![policy.0, from.0, to.0],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

/// A policy's limits, by branch from and to.
pub(crate) fn limits(
    connection: &Connection,
    policy: PolicyId,
) -> rusqlite::Result<Vec<(BranchId, BranchId)>> {
    let mut statement = connection.prepare_cached(
        "SELECT from_branch, to_branch FROM transfer_limits
         WHERE policy_id = ?1 ORDER BY from_branch, to_branch",
    )?;
    let rows = statement.query_map([policy.0], |row| {
        Ok((BranchId(row.get(0)?), BranchId(row.get(1)?)))
    })?;
    rows.collect()
}

fn policy_exists(connection: &Connection, policy: PolicyId) -> rusqlite::Result<bool> {
    connection
        .query_row(
            "SELECT 1 FROM circulation_policies WHERE id = ?1",
            [policy.0],
            |_| Ok(()),
        )
        .optional()
        .map(|found| found.is_some())
}

/// Applies `circ.set_transfer_limits`: the policy's limits become the pairs given, each
/// once; a pair of one branch with itself is left out, since an Item may always stay.
pub(crate) fn set_limits(connection: &Connection, change: &TransferLimitsChange) -> Applied {
    if change.blocked.len() > MAX_LIMIT_PAIRS
        || !policy_exists(connection, change.policy).map_err(storage)?
    {
        return Err(refused(TransferRefusal::UnknownBranch));
    }
    for (from, to) in &change.blocked {
        for branch in [*from, *to] {
            if !branch_exists(connection, branch).map_err(storage)? {
                return Err(refused(TransferRefusal::UnknownBranch));
            }
        }
    }
    crate::read_marks::unchanged(
        change.read.as_ref(),
        || limits(connection, change.policy).map(|stored| Some(limits_mark(&stored))),
        CirculationRefusal::Stale,
    )?;
    connection
        .execute(
            "DELETE FROM transfer_limits WHERE policy_id = ?1",
            [change.policy.0],
        )
        .map_err(storage)?;
    for (from, to) in change.blocked.iter().filter(|(from, to)| from != to) {
        connection
            .execute(
                "INSERT OR IGNORE INTO transfer_limits (policy_id, from_branch, to_branch)
                 VALUES (?1, ?2, ?3)",
                params![change.policy.0, from.0, to.0],
            )
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::TransferLimitsSet,
    ))
}
