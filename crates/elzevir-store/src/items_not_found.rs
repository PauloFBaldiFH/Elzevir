// SPDX-License-Identifier: GPL-3.0-or-later
//! The Items a branch did not find on its shelves, and the holds no branch can send
//! (docs/adr/0033-which-branch-pulls-a-hold.md, item 5; docs/specs/circulation/holds-to-pull.md,
//! items 24 to 28).

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds_to_pull::{
    ItemNotFound, NotFoundList, NotOnShelf, NotOnShelfRefusal, StuckHold, StuckReason,
};
use elzevir_domain::catalog::{BranchId, InstanceId, ItemId};
use elzevir_domain::hold::HoldId;
use rusqlite::{Connection, params};

use crate::cached::CachedStatements;
use crate::hold_volumes::of_volume;
use crate::holds::date;
use crate::{CommandFailed, StoreError};

type Applied = Result<WriteOutput, CommandFailed<WriteRefusal>>;

fn stale() -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::NotOnShelf(
        NotOnShelfRefusal::Stale,
    )))
}

/// The Item is marked, when it is still free and the hold still waits for it.
pub(crate) fn mark(
    connection: &Connection,
    asked: &NotOnShelf,
    actor: Option<i64>,
) -> Result<(), CommandFailed<WriteRefusal>> {
    let marked = connection
        .execute_cached(
            concat!(
                "INSERT OR IGNORE INTO items_not_found (item_id, noted_at, noted_by)
             SELECT i.id, ?3, ?4 FROM holds h JOIN items i ON i.instance_id = h.instance_id
             WHERE h.id = ?1 AND i.id = ?2 AND h.found IS NULL
               AND (h.item_id IS NULL OR h.item_id = i.id) AND ",
                of_volume!(),
                "
               AND i.lost = 0 AND i.withdrawn = 0
               AND NOT EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
               AND NOT EXISTS (SELECT 1 FROM transfers t
                               WHERE t.item_id = i.id AND t.arrived_at IS NULL)"
            ),
            params![
                asked.hold.0,
                asked.item.0,
                asked.at.timestamp().to_string(),
                actor
            ],
        )
        .map_err(StoreError::from)?;
    if marked == 0 { Err(stale()) } else { Ok(()) }
}

/// The barcode of `item` was read: it is where it was looked for, or somewhere else.
pub(crate) fn read_again(connection: &Connection, item: i64) -> rusqlite::Result<bool> {
    let deleted = connection
        .prepare_cached("DELETE FROM items_not_found WHERE item_id = ?1")?
        .execute([item])?;
    Ok(deleted > 0)
}

/// Applies `circ.item_found_again`.
pub(crate) fn found_again(connection: &Connection, item: ItemId) -> Applied {
    if read_again(connection, item.0).map_err(StoreError::from)? {
        Ok(WriteOutput::Circulation(CirculationOutput::ItemFoundAgain))
    } else {
        Err(stale())
    }
}

/// The Items marked that stand at `branch`, or at any, in the order of the shelves.
fn marked(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<Vec<ItemNotFound>> {
    connection
        .prepare_cached(
            "SELECT i.id, coalesce(i.barcode, ''), n.title, i.call_number, b.name, l.name,
                    m.noted_at, a.login
             FROM items_not_found m
             JOIN items i ON i.id = m.item_id
             JOIN instances n ON n.id = i.instance_id
             JOIN branches b ON b.id = i.holding_branch
             LEFT JOIN sublocations l ON l.id = i.sublocation_id
             LEFT JOIN staff_accounts a ON a.id = m.noted_by
             WHERE ?1 IS NULL OR i.holding_branch = ?1
             ORDER BY b.name COLLATE NAMES, l.name COLLATE NAMES, i.call_number, i.id",
        )?
        .query_map([branch.map(|branch| branch.0)], |row| {
            Ok(ItemNotFound {
                item: ItemId(row.get(0)?),
                barcode: row.get(1)?,
                title: row.get(2)?,
                call_number: row.get(3)?,
                branch: row.get(4)?,
                location: row.get(5)?,
                noted_at: row.get(6)?,
                noted_by: row.get(7)?,
            })
        })?
        .collect()
}

/// The holds to pick up at `branch`, or at any, that no copy will reach by itself: none is
/// on a shelf for them, and none is on loan, on its way or set aside, to come back.
fn stuck(connection: &Connection, branch: Option<BranchId>) -> rusqlite::Result<Vec<StuckHold>> {
    connection
        .prepare_cached(concat!(
            "WITH waiting AS (
                 SELECT h.id, h.instance_id, h.item_id, h.pickup_id,
                        coalesce(h.starts_on, h.placed_on) AS since
                 FROM hold_designations d JOIN holds h ON h.id = d.hold_id
                 WHERE d.reason = 'no_copy' AND h.found IS NULL AND h.suspended = 0
                   AND (?1 IS NULL OR h.pickup_id = ?1)
             ), copies AS (
                 SELECT w.id AS hold,
                        EXISTS (SELECT 1 FROM items_not_found m WHERE m.item_id = i.id) AS missing,
                        EXISTS (SELECT 1 FROM items_out l WHERE l.item_id = i.id)
                        OR EXISTS (SELECT 1 FROM transfers t
                                   WHERE t.item_id = i.id AND t.arrived_at IS NULL)
                        OR EXISTS (SELECT 1 FROM holds s
                                   WHERE s.item_id = i.id AND s.found IS NOT NULL) AS coming
                 FROM waiting w JOIN items i ON i.instance_id = w.instance_id
                 JOIN holds h ON h.id = w.id
                 WHERE (w.item_id IS NULL OR w.item_id = i.id) AND ",
            of_volume!(),
            "
                   AND i.lost = 0 AND i.withdrawn = 0 AND i.not_for_loan = 0
             )
             SELECT w.id, w.instance_id, n.title, b.name, w.since,
                    (SELECT count(*) FROM copies c WHERE c.hold = w.id AND c.missing),
                    (SELECT count(*) FROM copies c WHERE c.hold = w.id AND NOT c.missing)
             FROM waiting w
             JOIN instances n ON n.id = w.instance_id
             JOIN branches b ON b.id = w.pickup_id
             WHERE NOT EXISTS (SELECT 1 FROM copies c WHERE c.hold = w.id AND c.coming)
             ORDER BY w.since, w.id",
        ))?
        .query_map([branch.map(|branch| branch.0)], |row| {
            let since: String = row.get(4)?;
            let (missing, refused): (u32, u32) = (row.get(5)?, row.get(6)?);
            Ok(StuckHold {
                hold: HoldId(row.get(0)?),
                instance: InstanceId(row.get(1)?),
                title: row.get(2)?,
                pickup: row.get(3)?,
                since: date(&since, 4)?,
                reason: if missing > 0 {
                    StuckReason::NotFound(missing)
                } else if refused > 0 {
                    StuckReason::Refused
                } else {
                    StuckReason::NoneLeft
                },
            })
        })?
        .collect()
}

/// What the page of the Items not found shows, for `branch` or for all.
pub(crate) fn list(
    connection: &Connection,
    branch: Option<BranchId>,
) -> rusqlite::Result<NotFoundList> {
    Ok(NotFoundList {
        items: marked(connection, branch)?,
        holds: stuck(connection, branch)?,
    })
}
