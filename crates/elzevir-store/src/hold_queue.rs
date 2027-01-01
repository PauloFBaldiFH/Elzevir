// SPDX-License-Identifier: GPL-3.0-or-later
//! The hold queue of a title read from SQLite, and moving a hold in it
//! (docs/specs/circulation/holds.md, items 52 to 58).

use std::collections::BTreeMap;

use elzevir_app::circulation_rules::{CirculationOutput, CirculationRefusal};
use elzevir_app::circulation_settings::Impact;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::hold_queue::{
    CopiesAt, HoldMove, HoldMoved, QueuedTitle, QueuedTitles, TitleHold, TitleQueue, VolumeWanted,
};
use elzevir_app::holds::HoldRefused;
use elzevir_domain::catalog::{BranchId, InstanceId};
use elzevir_domain::hold::{Found, HoldId, HoldShelf};
use elzevir_domain::hold_queue::{HoldsPerItem, QueueMoveRefusal, move_in_queue};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::CirculationPolicy;
use rusqlite::{Connection, OptionalExtension, params};

use crate::holds::{date, shelved_items, suspension};
use crate::{CommandFailed, StoreError};

/// The Work's main contributor, for an Instance `n`.
const AUTHOR: &str = "(SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
     WHERE c.work_id = n.work_id ORDER BY c.is_primary DESC, c.position LIMIT 1)";

fn refused(refusal: impl Into<HoldRefused>) -> CommandFailed<WriteRefusal> {
    CommandFailed::Rejected(WriteRefusal::Circulation(CirculationRefusal::Hold(
        refusal.into(),
    )))
}

fn storage(error: rusqlite::Error) -> CommandFailed<WriteRefusal> {
    StoreError::from(error).into()
}

/// Every title with holds in its queue, where one past `long_past` holds for each Item is
/// long.
///
/// Koha: `circ/reserveratios.pl` counts the holds of each record and its Items in
/// circulation; it leaves out the records with none and the damaged Items.
pub(crate) fn queued_titles(
    connection: &Connection,
    long_past: HoldsPerItem,
) -> rusqlite::Result<QueuedTitles> {
    let mut statement = connection.prepare_cached(&format!(
        "SELECT n.id, n.title, {AUTHOR}, q.queued, q.oldest,
                (SELECT count(*) FROM items i
                 WHERE i.instance_id = n.id
                   AND i.lost = 0 AND i.withdrawn = 0 AND i.not_for_loan <= 0
                   AND NOT EXISTS (SELECT 1 FROM kit_items k WHERE k.item_id = i.id))
         FROM (SELECT instance_id, count(*) AS queued, min(placed_on) AS oldest
               FROM holds WHERE found IS NULL GROUP BY instance_id) q
         JOIN instances n ON n.id = q.instance_id"
    ))?;
    let titles = statement
        .query_map([], |row| {
            let oldest: String = row.get(4)?;
            Ok(QueuedTitle {
                instance: InstanceId(row.get(0)?),
                title: row.get(1)?,
                author: row.get(2)?,
                queued: row.get(3)?,
                copies: row.get(5)?,
                oldest: date(&oldest, 4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(QueuedTitles { titles, long_past })
}

/// The titles whose queue is long with `in_force` and with the number previewed, `after`
/// (holds.md, item 61).
pub(crate) fn impact(
    connection: &Connection,
    in_force: HoldsPerItem,
    after: HoldsPerItem,
) -> rusqlite::Result<Impact> {
    let mut read = queued_titles(connection, in_force)?;
    let now = number(read.long());
    read.long_past = after;
    Ok(Impact::LongQueues {
        now,
        after: number(read.long()),
    })
}

fn number(count: usize) -> u64 {
    u64::try_from(count).unwrap_or(u64::MAX)
}

/// The holds of `instance` and its Items; `None` when there is no such Instance.
///
/// Koha: `reserve/request.pl` (the record's existing holds).
pub(crate) fn title_queue(
    connection: &Connection,
    instance: InstanceId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Option<TitleQueue>> {
    let Some((title, author)) = connection
        .query_row(
            &format!("SELECT n.title, {AUTHOR} FROM instances n WHERE n.id = ?1"),
            [instance.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?
    else {
        return Ok(None);
    };
    let (set_aside, queue) = holds(connection, instance)?
        .into_iter()
        .partition(|hold| hold.found.is_some());
    Ok(Some(TitleQueue {
        title,
        author,
        copies: copies(connection, instance, policy)?,
        set_aside,
        queue,
        long_past: policy.long_queue(),
    }))
}

/// The title's holds: those set aside first, by the day they were placed, then the queue.
fn holds(connection: &Connection, instance: InstanceId) -> rusqlite::Result<Vec<TitleHold>> {
    connection
        .prepare_cached(
            "SELECT h.id, h.patron_id, p.surname, coalesce(p.preferred_name, p.first_name), h.placed_on, h.pickup_id, b.name,
                    h.priority, h.found, h.suspended, h.suspended_until, h.item_level, i.barcode,
                    h.volume, NOT EXISTS (SELECT 1 FROM item_volumes v
                                          WHERE v.instance_id = h.instance_id
                                            AND v.key = lower(replace(h.volume, ' ', '')))
             FROM holds h
             JOIN patrons p ON p.id = h.patron_id
             JOIN branches b ON b.id = h.pickup_id
             LEFT JOIN items i ON i.id = h.item_id
             WHERE h.instance_id = ?1
             ORDER BY h.found IS NULL, h.priority, h.placed_on, h.id",
        )?
        .query_map([instance.0], |row| {
            let placed_on: String = row.get(4)?;
            let found: Option<String> = row.get(8)?;
            Ok(TitleHold {
                hold: HoldId(row.get(0)?),
                patron: PatronId(row.get(1)?),
                surname: row.get(2)?,
                first_name: row.get(3)?,
                placed_on: date(&placed_on, 4)?,
                pickup_id: BranchId(row.get(5)?),
                pickup: row.get(6)?,
                position: row.get(7)?,
                found: found.as_deref().and_then(Found::from_code),
                suspended: suspension(row.get(9)?, row.get(10)?, 10)?,
                one_item: row.get(11)?,
                volume: match row.get(13)? {
                    Some(volume) => Some(VolumeWanted {
                        volume,
                        gone: row.get(14)?,
                    }),
                    None => None,
                },
                barcode: row
                    .get::<_, Option<String>>(12)?
                    .filter(|barcode| !barcode.is_empty()),
            })
        })?
        .collect()
}

/// The title's Items at each branch they are at, by the branch's name.
fn copies(
    connection: &Connection,
    instance: InstanceId,
    policy: &CirculationPolicy,
) -> rusqlite::Result<Vec<CopiesAt>> {
    let mut at: BTreeMap<i64, [u32; 3]> = BTreeMap::new();
    for shelved in shelved_items(connection, instance.0, policy)? {
        let [on_shelf, out, gone] = at.entry(shelved.item.holding.0).or_default();
        *match shelved.shelf {
            HoldShelf::OnShelf => on_shelf,
            HoldShelf::Out => out,
            HoldShelf::OutOfCirculation => gone,
        } += 1;
    }
    let mut copies = at
        .into_iter()
        .map(|(branch, [on_shelf, out, out_of_circulation])| {
            let branch = connection
                .prepare_cached("SELECT name FROM branches WHERE id = ?1")?
                .query_row([branch], |row| row.get(0))?;
            Ok(CopiesAt {
                branch,
                on_shelf,
                out,
                out_of_circulation,
            })
        })
        .collect::<rusqlite::Result<Vec<_>>>()?;
    copies.sort_by(|a, b| a.branch.cmp(&b.branch));
    Ok(copies)
}

/// Applies `circ.move_hold` inside the writer's transaction: the hold gets the position
/// asked for, and those it passes shift by one.
///
/// Koha: `C4::Reserves::AlterPriority`, `FixPriority` with `rank`
pub(crate) fn move_hold(
    connection: &Connection,
    change: &HoldMove,
) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
    change.reason().map_err(refused)?;
    let (instance, patron): (i64, i64) = connection
        .query_row(
            "SELECT instance_id, patron_id FROM holds WHERE id = ?1",
            [change.hold.0],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(|| refused(QueueMoveRefusal::NotInQueue))?;
    let queue = connection
        .prepare_cached(
            "SELECT id FROM holds WHERE instance_id = ?1 AND found IS NULL
             ORDER BY priority, id",
        )
        .and_then(|mut statement| {
            statement
                .query_map([instance], |row| row.get(0).map(HoldId))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(storage)?;
    let moved = move_in_queue(&queue, change.hold, change.from, change.to).map_err(refused)?;
    for (hold, position) in moved.order.iter().zip(1_i64..) {
        connection
            .prepare_cached("UPDATE holds SET priority = ?2 WHERE id = ?1 AND priority <> ?2")
            .and_then(|mut statement| statement.execute(params![hold.0, position]))
            .map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(CirculationOutput::HoldMoved(
        HoldMoved {
            patron: PatronId(patron),
            passed: moved.passed,
        },
    )))
}
