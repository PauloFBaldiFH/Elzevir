// SPDX-License-Identifier: GPL-3.0-or-later
//! Holds placed in a routing list's order as its slip is printed
//! (docs/specs/serials/routing-lists.md, items 14 to 16). Koha places them without
//! checking the circulation rules or the patron's blocks, since the list is the library's
//! own decision; so does Elzevir.

use elzevir_app::commands::WriteRefusal;
use elzevir_app::holds::HoldChannel;
use elzevir_app::routing_lists::{RoutingHoldsOutput, RoutingListRefusal};
use elzevir_app::subscriptions::SubscriptionId;
use elzevir_domain::hold_end::queue_end;
use elzevir_domain::patron::PatronId;
use elzevir_domain::patron_activity::Activity;
use elzevir_domain::serial::routing::moved;
use jiff::Zoned;
use rusqlite::{Connection, OptionalExtension, params};

use crate::holds::fix_priority;
use crate::next_id::next_id;
use crate::routing_lists::slip_branch;
use crate::{CommandFailed, StoreError, WriteTx};

type Failed = CommandFailed<WriteRefusal>;

fn refused(refusal: RoutingListRefusal) -> Failed {
    CommandFailed::Rejected(WriteRefusal::RoutingLists(refusal))
}

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// What a patron's holds on the record are, for the routing slip (item 15).
enum Held {
    /// None: a hold is placed.
    Nothing,
    /// A record-level hold waiting in the queue, which moves.
    Queued(i64),
    /// Only holds for one Item or set aside, which stay as they are.
    Other,
}

/// Places the holds of `subscription`'s slip for `list`, in order, on its record at the
/// slip's branch, on the day of `at` (items 14 to 16).
///
/// Koha: `serials/routing-preview.pl` `cud-save_and_preview` with
/// `RoutingListAddReserves`: a patron with a hold on the record gets `ModReserve` with
/// `rank` and the slip's branch, which finds only a record-level hold not set aside
/// (`itemnumber` undefined) and moves it through `FixPriority`; a patron with none gets
/// `AddReserve` with the list position as `priority`, then `FixPriority` numbers the
/// queue again in priority order (`_ShiftPriority` runs only with `AllowHoldDateInFuture`,
/// which Elzevir keeps off).
pub(crate) fn place(
    tx: &WriteTx<'_>,
    subscription: SubscriptionId,
    list: &[PatronId],
    at: &Zoned,
) -> Result<RoutingHoldsOutput, Failed> {
    let connection = tx.connection();
    let unknown = || refused(RoutingListRefusal::UnknownSubscription(subscription));
    let instance: i64 = connection
        .query_row(
            "SELECT instance_id FROM subscriptions WHERE id = ?1",
            [subscription.0],
            |row| row.get(0),
        )
        .optional()
        .map_err(storage)?
        .ok_or_else(unknown)?;
    let branch = slip_branch(connection, subscription)
        .map_err(storage)?
        .ok_or_else(unknown)?;
    let policy = tx.circulation_policy()?;
    let end = queue_end(at.date(), None, policy.hold_end()).map(|day| day.to_string());
    let mut output = RoutingHoldsOutput::default();
    for (position, patron) in (1_i64..).zip(list) {
        match held(connection, instance, patron.0).map_err(storage)? {
            Held::Nothing => {
                connection
                    .execute(
                        concat!(
                            "INSERT INTO holds (id, patron_id, instance_id, item_id, pickup_id,
                                            priority, placed_on, created_at, item_level, channel,
                                            expires_on)
                         VALUES (",
                            next_id!(holds),
                            ", ?1, ?2, NULL, ?3, ?4, ?5, ?6, 0, ?7, ?8)"
                        ),
                        params![
                            patron.0,
                            instance,
                            branch.0,
                            position,
                            at.date().to_string(),
                            at.to_string(),
                            HoldChannel::RoutingList.code(),
                            end
                        ],
                    )
                    .map_err(storage)?;
                let hold = connection.last_insert_rowid();
                fix_priority(connection, instance).map_err(storage)?;
                let active = (*patron, Activity::Hold, at.date());
                crate::patron_activity::note(connection, &policy, active).map_err(storage)?;
                crate::hold_placed_notices::queue(connection, hold, at, &policy)
                    .map_err(storage)?;
                output.placed += 1;
            }
            Held::Queued(hold) => {
                connection
                    .execute(
                        "UPDATE holds SET pickup_id = ?2 WHERE id = ?1",
                        params![hold, branch.0],
                    )
                    .map_err(storage)?;
                move_to(connection, instance, hold, position).map_err(storage)?;
                output.moved += 1;
            }
            Held::Other => output.left += 1,
        }
    }
    Ok(output)
}

/// The patron's holds on the Instance, as `routing-preview.pl` and `ModReserve` see them:
/// any hold at all, then the first record-level one not set aside.
fn held(connection: &Connection, instance: i64, patron: i64) -> rusqlite::Result<Held> {
    let any: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM holds WHERE instance_id = ?1 AND patron_id = ?2)",
        params![instance, patron],
        |row| row.get(0),
    )?;
    if !any {
        return Ok(Held::Nothing);
    }
    let queued: Option<i64> = connection
        .query_row(
            "SELECT id FROM holds
             WHERE instance_id = ?1 AND patron_id = ?2 AND item_id IS NULL AND found IS NULL
             ORDER BY id LIMIT 1",
            params![instance, patron],
            |row| row.get(0),
        )
        .optional()?;
    Ok(queued.map_or(Held::Other, Held::Queued))
}

/// Moves `hold` to `position` in the Instance's queue, past the end meaning last, and
/// numbers the queue again 1, 2, 3...
///
/// Koha: `C4::Reserves::FixPriority` with `reserve_id` and `rank` (without lowest
/// priority).
fn move_to(
    connection: &Connection,
    instance: i64,
    hold: i64,
    position: i64,
) -> rusqlite::Result<()> {
    let queue: Vec<i64> = connection
        .prepare_cached(
            "SELECT id FROM holds WHERE instance_id = ?1 AND found IS NULL
             ORDER BY priority, id",
        )?
        .query_map([instance], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let position = usize::try_from(position).unwrap_or(usize::MAX);
    for (id, priority) in moved(&queue, hold, position).into_iter().zip(1_i64..) {
        connection.execute(
            "UPDATE holds SET priority = ?2 WHERE id = ?1 AND priority <> ?2",
            params![id, priority],
        )?;
    }
    Ok(())
}
