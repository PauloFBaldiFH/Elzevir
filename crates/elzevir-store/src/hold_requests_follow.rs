// SPDX-License-Identifier: GPL-3.0-or-later
//! A request for any edition follows its Work (docs/specs/circulation/any-edition.md, item
//! 10): `circ.follow_requests`, run every hour, brings each request to the editions the Work
//! has now. The catalog commands do not wait for it: until it runs, a request stands as it
//! was.

use elzevir_app::circulation_rules::CirculationOutput;
use elzevir_app::commands::{WriteOutput, WriteRefusal};
use elzevir_app::holds::{HoldChannel, HoldId};
use elzevir_domain::catalog::{BranchId, InstanceId, WorkId};
use elzevir_domain::hold::{HoldTarget, RequestId};
use elzevir_domain::patron::PatronId;
use elzevir_domain::policy::{CirculationPolicy, HoldPlacer};
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::hold_requests::{dissolve_small, drop_hold, editions};
use crate::holds::{NewHold, StartAndNote, insert, rules_answer};
use crate::{CommandFailed, StoreError};

type Failed = CommandFailed<WriteRefusal>;

fn storage(error: rusqlite::Error) -> Failed {
    StoreError::from(error).into()
}

/// The two numbers of each row of `sql`.
fn pairs(connection: &Connection, sql: &str) -> rusqlite::Result<Vec<(i64, i64)>> {
    connection
        .prepare_cached(sql)?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

/// Applies `circ.follow_requests`.
pub(crate) fn follow(
    connection: &Connection,
    at: &jiff::Zoned,
    policy: &CirculationPolicy,
) -> Result<WriteOutput, Failed> {
    follow_the_editions(connection).map_err(storage)?;
    unite(connection).map_err(storage)?;
    let left = leave(connection).map_err(storage)?;
    let joined = join(connection, at, policy)?;
    for (request, _) in pairs(connection, "SELECT id, id FROM hold_requests").map_err(storage)? {
        dissolve_small(connection, RequestId(request)).map_err(storage)?;
    }
    Ok(WriteOutput::Circulation(
        CirculationOutput::RequestsFollowed { joined, left },
    ))
}

/// A request none of whose editions is of its Work any more, and all of one other, follows
/// that one: the editions were moved together, or a merge of Works was undone. A request with
/// no Work is a group from Koha, and follows none (item 16).
fn follow_the_editions(connection: &Connection) -> rusqlite::Result<()> {
    connection
        .execute(
            "UPDATE hold_requests SET work_id = moved.work
             FROM (SELECT h.request_id AS request, min(n.work_id) AS work
                   FROM holds h JOIN instances n ON n.id = h.instance_id
                   JOIN hold_requests r ON r.id = h.request_id
                   WHERE r.work_id IS NOT NULL
                   GROUP BY h.request_id
                   HAVING count(DISTINCT n.work_id) = 1 AND min(n.work_id) <> r.work_id) AS moved
             WHERE hold_requests.id = moved.request",
            [],
        )
        .map(drop)
}

/// Two requests of one patron for one Work become one, with the older day and its pickup branch:
/// the Works were merged, or the patrons. An Item set aside is where it is, so its hold keeps the
/// branch it waits at or travels to.
fn unite(connection: &Connection) -> rusqlite::Result<()> {
    let twins = pairs(
        connection,
        "SELECT DISTINCT kept.id, other.id
         FROM hold_requests kept
         JOIN hold_requests other ON other.work_id = kept.work_id
              AND (other.placed_on, other.id) > (kept.placed_on, kept.id)
         JOIN holds a ON a.request_id = kept.id
         JOIN holds b ON b.request_id = other.id AND b.patron_id = a.patron_id
         ORDER BY kept.placed_on, kept.id, other.id",
    )?;
    for (kept, other) in twins {
        // Of three, the second is gone when its own turn to keep comes.
        let still: bool = connection.query_row(
            "SELECT count(*) = 2 FROM hold_requests WHERE id IN (?1, ?2)",
            [kept, other],
            |row| row.get(0),
        )?;
        if !still {
            continue;
        }
        connection.execute(
            "UPDATE holds SET request_id = ?1,
                    pickup_id = CASE WHEN found IS NULL
                        THEN coalesce((SELECT k.pickup_id FROM holds k WHERE k.request_id = ?1
                                       ORDER BY k.found IS NOT NULL, k.id LIMIT 1), pickup_id)
                        ELSE pickup_id END
             WHERE request_id = ?2",
            [kept, other],
        )?;
        connection.execute(
            "INSERT OR IGNORE INTO hold_request_exclusions (request_id, instance_id)
             SELECT ?1, instance_id FROM hold_request_exclusions WHERE request_id = ?2",
            [kept, other],
        )?;
        connection.execute("DELETE FROM hold_requests WHERE id = ?1", [other])?;
    }
    Ok(())
}

/// The holds that leave their request: a second one on the same edition, after a merge of
/// records, and one on an edition now of another Work. The one set aside stays. How many.
fn leave(connection: &Connection) -> rusqlite::Result<usize> {
    let going = pairs(
        connection,
        "SELECT h.id, h.instance_id FROM holds h
         JOIN hold_requests r ON r.id = h.request_id
         JOIN instances n ON n.id = h.instance_id
         WHERE h.found IS NULL
           AND ((r.work_id IS NOT NULL AND n.work_id <> r.work_id)
                OR EXISTS (SELECT 1 FROM holds twin
                           WHERE twin.request_id = h.request_id
                             AND twin.instance_id = h.instance_id AND twin.id <> h.id
                             AND (twin.found IS NOT NULL OR twin.id < h.id)))
         ORDER BY h.id",
    )?;
    for (hold, instance) in &going {
        drop_hold(connection, HoldId(*hold), InstanceId(*instance))?;
    }
    Ok(going.len())
}

/// A request that may gain an edition.
struct Following {
    request: RequestId,
    work: WorkId,
    patron: PatronId,
    pickup: BranchId,
    channel: HoldChannel,
    /// The hold an edition that joins copies its days, its note and its suspension from.
    like: HoldId,
}

/// Requests whose Work has an edition the patron neither holds nor took out.
fn following(connection: &Connection) -> rusqlite::Result<Vec<Following>> {
    connection
        .prepare_cached(
            "SELECT r.id, r.work_id, h.patron_id, h.pickup_id, h.channel, h.id
             FROM hold_requests r
             JOIN holds h ON h.id = (SELECT id FROM holds WHERE request_id = r.id
                                     ORDER BY found IS NOT NULL, id LIMIT 1)
             WHERE EXISTS (
                 SELECT 1 FROM instances n
                 WHERE n.work_id = r.work_id AND n.opac_hidden = 0
                   AND EXISTS (SELECT 1 FROM items i WHERE i.instance_id = n.id)
                   AND NOT EXISTS (SELECT 1 FROM holds o
                                   WHERE o.instance_id = n.id AND o.patron_id = h.patron_id)
                   AND NOT EXISTS (SELECT 1 FROM hold_request_exclusions x
                                   WHERE x.request_id = r.id AND x.instance_id = n.id))
             ORDER BY r.placed_on, r.id",
        )?
        .query_map([], |row| {
            let channel: Option<u8> = row.get(4)?;
            Ok(Following {
                request: RequestId(row.get(0)?),
                work: WorkId(row.get(1)?),
                patron: PatronId(row.get(2)?),
                pickup: BranchId(row.get(3)?),
                channel: HoldChannel::ALL
                    .iter()
                    .copied()
                    .find(|known| Some(known.code()) == channel)
                    .unwrap_or(HoldChannel::Imported),
                like: HoldId(row.get(5)?),
            })
        })?
        .collect()
}

/// Whether the patron of `request` neither holds `instance` nor took it out.
fn wanted(
    connection: &Connection,
    request: &Following,
    instance: InstanceId,
) -> rusqlite::Result<bool> {
    connection
        .prepare_cached(
            "SELECT NOT EXISTS (SELECT 1 FROM holds WHERE instance_id = ?1 AND patron_id = ?2)
                AND NOT EXISTS (SELECT 1 FROM hold_request_exclusions
                                WHERE instance_id = ?1 AND request_id = ?3)",
        )?
        .query_row([instance.0, request.patron.0, request.request.0], |row| {
            row.get(0)
        })
        .optional()
        .map(|wanted| wanted.unwrap_or(false))
}

/// The editions that serve now and did not, each at the end of its own queue; how many. The
/// oldest request comes first.
fn join(
    connection: &Connection,
    at: &jiff::Zoned,
    policy: &CirculationPolicy,
) -> Result<usize, Failed> {
    let mut joined = 0;
    for request in following(connection).map_err(storage)? {
        for edition in editions(connection, request.work).map_err(storage)? {
            let instance = edition.instance;
            if !edition.seen
                || edition.serial
                || edition.in_parts
                || !wanted(connection, &request, instance).map_err(storage)?
            {
                continue;
            }
            let hold = NewHold {
                patron: request.patron,
                instance,
                target: HoldTarget::Record,
                volume: None,
                pickup: request.pickup,
                placer: HoldPlacer::Staff,
                // Copied below from the other holds of the request, already checked.
                days: None,
                note: None,
                exception: None,
                at,
            };
            let joins = Some(request.request);
            let (answer, _) = rules_answer(connection, &hold, policy, joins)?;
            if answer.is_err() {
                continue;
            }
            let start = (
                request.channel,
                StartAndNote::default(),
                Some(request.request),
            );
            let placed = insert(connection, &hold, start, policy).map_err(storage)?;
            connection
                .execute(
                    "UPDATE holds SET (suspended, suspended_until, starts_on, wanted_until,
                                       expires_on, note)
                         = (SELECT suspended, suspended_until, starts_on, wanted_until,
                                   expires_on, note FROM holds WHERE id = ?2)
                     WHERE id = ?1",
                    params![placed.hold.0, request.like.0],
                )
                .map_err(storage)?;
            joined += 1;
        }
    }
    Ok(joined)
}
