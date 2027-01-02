// SPDX-License-Identifier: GPL-3.0-or-later
//! The rows that refer to an Instance, from the absorbed record to the kept one and back
//! (docs/specs/catalog/record-merge.md, items 5, 6 and 15). `tests/record_bin/merge_whole.rs`
//! lists every table that refers to an Instance and what a merge does with it.

use elzevir_app::entity_image::{ExternalIdentity, MatchKeyImage};
use elzevir_app::record_merge::{Moved, QueuedHold, Side};
use elzevir_domain::catalog::{InstanceId, MatchRule};
use rusqlite::{Connection, Params, params};

use crate::StoreError;
use crate::cached::CachedStatements;
use crate::courses::lists::{Of, repoint};

/// The numbers `sql` returns, in order.
pub(super) fn numbers(
    connection: &Connection,
    sql: &str,
    params: impl Params,
) -> Result<Vec<i64>, StoreError> {
    let mut found = connection
        .prepare_cached(sql)?
        .query_map(params, |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    found.sort_unstable();
    Ok(found)
}

/// Moves every row but the holds, and says which.
pub(super) fn to_kept(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<Moved, StoreError> {
    let both = params![absorbed.0, kept.0];
    let moved = |sql: &str| numbers(connection, sql, both);
    // The address of a cover serves a record without covers, so it is read before they move.
    let cover_link = connection.execute_cached(
        "UPDATE cover_links SET instance_id = ?2 WHERE instance_id = ?1
         AND NOT EXISTS (SELECT 1 FROM covers WHERE instance_id = ?2)
         AND NOT EXISTS (SELECT 1 FROM cover_links WHERE instance_id = ?2)",
        both,
    )? > 0;
    let deposit = connection
        .prepare_cached(
            "UPDATE repo_deposits SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 RETURNING hex(id)",
        )?
        .query_map(both, |row| row.get(0))?
        .next()
        .transpose()?;
    Ok(Moved {
        items: moved(
            "UPDATE items SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 RETURNING id",
        )?,
        subscriptions: moved(
            "UPDATE subscriptions SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 RETURNING id",
        )?,
        order_lines: moved(
            "UPDATE order_lines SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 RETURNING id",
        )?,
        suggestions: moved(
            "UPDATE suggestions SET instance_id = ?2 WHERE instance_id = ?1 RETURNING id",
        )?,
        reports: moved(
            "UPDATE record_reports SET instance_id = ?2 WHERE instance_id = ?1 RETURNING id",
        )?,
        gift_titles: moved(
            "UPDATE gift_titles SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 RETURNING id",
        )?,
        online_titles: moved(
            "UPDATE online_titles SET instance_id = ?2 WHERE instance_id = ?1 RETURNING id",
        )?,
        article_copies: moved(
            "UPDATE article_copies SET instance_id = ?2 WHERE instance_id = ?1
             RETURNING request_id",
        )?,
        list_entries: moved(
            "UPDATE record_list_entries SET instance_id = ?2
             WHERE instance_id = ?1
               AND list_id NOT IN (SELECT list_id FROM record_list_entries WHERE instance_id = ?2)
             RETURNING id",
        )?,
        reading_entries: repoint(connection, &Of::Instance(absorbed.0), kept.0)?,
        covers: moved(
            "UPDATE covers SET instance_id = ?2, position = position
                 + (SELECT coalesce(max(position), 0) FROM covers WHERE instance_id = ?2)
             WHERE instance_id = ?1 RETURNING id",
        )?,
        cover_link,
        deposit,
        identities: external(
            connection,
            "UPDATE import_identities SET instance_id = ?2
             WHERE instance_id = ?1 AND NOT EXISTS (
                 SELECT 1 FROM import_identities k
                 WHERE k.instance_id = ?2 AND k.origin = import_identities.origin
                   AND k.entity = import_identities.entity
                   AND k.system = import_identities.system
                   AND k.external_id = import_identities.external_id)
             RETURNING origin, system, external_id",
            both,
        )?,
        source_rows: external(
            connection,
            "UPDATE import_source_rows SET instance_id = ?2
             WHERE instance_id = ?1 AND NOT EXISTS (
                 SELECT 1 FROM import_source_rows k
                 WHERE k.instance_id = ?2 AND k.origin = import_source_rows.origin
                   AND k.system = import_source_rows.system
                   AND k.external_id = import_source_rows.external_id)
             RETURNING origin, system, external_id",
            both,
        )?,
        match_keys: gained_keys(connection, kept, absorbed)?,
        origins: connection
            .prepare_cached(
                "INSERT OR IGNORE INTO instance_origins (instance_id, origin)
                 SELECT ?2, origin FROM instance_origins WHERE instance_id = ?1 RETURNING origin",
            )?
            .query_map(both, |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?,
    })
}

fn external(
    connection: &Connection,
    sql: &str,
    both: &[&dyn rusqlite::ToSql],
) -> rusqlite::Result<Vec<ExternalIdentity>> {
    connection
        .prepare_cached(sql)?
        .query_map(both, |row| {
            Ok(ExternalIdentity {
                origin: row.get(0)?,
                system: row.get(1)?,
                external_id: row.get(2)?,
            })
        })?
        .collect()
}

/// The match keys of `absorbed` that `kept` did not have: importing the duplicate again
/// finds the record that stayed. The absorbed one keeps its own, for its image.
fn gained_keys(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<Vec<MatchKeyImage>, StoreError> {
    let rows = connection
        .prepare_cached(
            "INSERT OR IGNORE INTO match_keys (rule, key, instance_id)
             SELECT rule, key, ?2 FROM match_keys WHERE instance_id = ?1 RETURNING rule, key",
        )?
        .query_map(params![absorbed.0, kept.0], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })?
        .collect::<rusqlite::Result<Vec<(u8, String)>>>()?;
    rows.into_iter()
        .map(|(rule, key)| {
            let rule = MatchRule::from_code(rule)
                .ok_or_else(|| StoreError::Sqlite(format!("unknown match rule {rule}")))?;
            Ok(MatchKeyImage { rule, key })
        })
        .collect()
}

/// The holds of the two records as they are queued.
pub(super) fn queues(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<Vec<QueuedHold>, StoreError> {
    Ok(connection
        .prepare_cached(
            "SELECT id, instance_id, priority FROM holds WHERE instance_id IN (?1, ?2)
             ORDER BY instance_id = ?2, priority, id",
        )?
        .query_map(params![kept.0, absorbed.0], |row| {
            let of = if row.get::<_, i64>(1)? == kept.0 {
                Side::Kept
            } else {
                Side::Absorbed
            };
            Ok(QueuedHold {
                hold: row.get(0)?,
                of,
                priority: row.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?)
}

/// Moves the holds of `absorbed` and orders the queue by the date each was placed (item 6);
/// how many moved.
///
/// Koha: `C4::Reserves::MergeHolds`
pub(super) fn holds_to_kept(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
) -> Result<usize, StoreError> {
    let moved = connection.execute_cached(
        "UPDATE holds SET instance_id = ?2 WHERE instance_id = ?1",
        params![absorbed.0, kept.0],
    )?;
    if moved > 0 {
        // Waiting or in transit, a hold is out of the count.
        let queue: Vec<i64> = connection
            .prepare_cached(
                "SELECT id FROM holds WHERE instance_id = ?1 AND found IS NULL
                 ORDER BY placed_on, id",
            )?
            .query_map(params![kept.0], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        in_order(connection, &queue)?;
    }
    connection.execute_cached(
        "UPDATE bookings SET instance_id = ?2 WHERE instance_id = ?1",
        params![absorbed.0, kept.0],
    )?;
    Ok(moved)
}

/// Gives `queue` the priorities 1, 2, …
fn in_order(connection: &Connection, queue: &[i64]) -> rusqlite::Result<()> {
    for (hold, priority) in queue.iter().zip(1_i64..) {
        connection.execute_cached(
            "UPDATE holds SET priority = ?2 WHERE id = ?1 AND priority <> ?2",
            params![hold, priority],
        )?;
    }
    Ok(())
}

/// Moves back what [`to_kept`] moved and is still there (items 15 and 16).
pub(super) fn to_absorbed(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
    moved: &Moved,
) -> Result<(), StoreError> {
    for (sql, rows) in [
        (
            "UPDATE items SET instance_id = ?2, row_version = row_version + 1
             WHERE id = ?3 AND instance_id = ?1",
            &moved.items,
        ),
        (
            "UPDATE subscriptions SET instance_id = ?2, row_version = row_version + 1
             WHERE id = ?3 AND instance_id = ?1",
            &moved.subscriptions,
        ),
        (
            "UPDATE order_lines SET instance_id = ?2, row_version = row_version + 1
             WHERE id = ?3 AND instance_id = ?1",
            &moved.order_lines,
        ),
        (
            "UPDATE suggestions SET instance_id = ?2 WHERE id = ?3 AND instance_id = ?1",
            &moved.suggestions,
        ),
        (
            "UPDATE record_reports SET instance_id = ?2 WHERE id = ?3 AND instance_id = ?1",
            &moved.reports,
        ),
        (
            "UPDATE gift_titles SET instance_id = ?2, row_version = row_version + 1
             WHERE id = ?3 AND instance_id = ?1",
            &moved.gift_titles,
        ),
        (
            "UPDATE online_titles SET instance_id = ?2 WHERE id = ?3 AND instance_id = ?1",
            &moved.online_titles,
        ),
        (
            "UPDATE article_copies SET instance_id = ?2
             WHERE request_id = ?3 AND instance_id = ?1",
            &moved.article_copies,
        ),
        (
            // One the absorbed record has again, from its image, is not repeated.
            "UPDATE OR IGNORE record_list_entries SET instance_id = ?2
             WHERE id = ?3 AND instance_id = ?1",
            &moved.list_entries,
        ),
        (
            "UPDATE course_entries SET instance_id = ?2 WHERE id = ?3 AND instance_id = ?1",
            &moved.reading_entries,
        ),
    ] {
        for row in rows {
            connection.execute_cached(sql, params![kept.0, absorbed.0, row])?;
        }
    }
    covers_back(connection, kept, absorbed, moved)?;
    if moved.deposit.is_some() {
        connection.execute_cached(
            "UPDATE repo_deposits SET instance_id = ?2, row_version = row_version + 1
             WHERE instance_id = ?1 AND hex(id) = ?3",
            params![kept.0, absorbed.0, moved.deposit],
        )?;
    }
    for (sql, rows) in [
        (
            "UPDATE import_identities SET instance_id = ?2
             WHERE instance_id = ?1 AND origin = ?3 AND system = ?4 AND external_id = ?5",
            &moved.identities,
        ),
        (
            "UPDATE import_source_rows SET instance_id = ?2
             WHERE instance_id = ?1 AND origin = ?3 AND system = ?4 AND external_id = ?5",
            &moved.source_rows,
        ),
    ] {
        for row in rows {
            connection.execute_cached(
                sql,
                params![kept.0, absorbed.0, row.origin, row.system, row.external_id],
            )?;
        }
    }
    for key in &moved.match_keys {
        connection.execute_cached(
            "DELETE FROM match_keys WHERE instance_id = ?1 AND rule = ?2 AND key = ?3",
            params![kept.0, key.rule.code(), key.key],
        )?;
    }
    for origin in &moved.origins {
        connection.execute_cached(
            "DELETE FROM instance_origins WHERE instance_id = ?1 AND origin = ?2",
            params![kept.0, origin],
        )?;
    }
    Ok(())
}

/// The covers go back after any the absorbed record already has, and those of the kept one
/// are numbered again without them.
fn covers_back(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
    moved: &Moved,
) -> rusqlite::Result<()> {
    if moved.cover_link {
        connection.execute_cached(
            "UPDATE OR IGNORE cover_links SET instance_id = ?2 WHERE instance_id = ?1",
            params![kept.0, absorbed.0],
        )?;
    }
    if moved.covers.is_empty() {
        return Ok(());
    }
    for cover in &moved.covers {
        connection.execute_cached(
            "UPDATE covers SET instance_id = ?2,
                    position = 1 + (SELECT coalesce(max(position), 0) FROM covers
                                    WHERE instance_id = ?2)
             WHERE id = ?3 AND instance_id = ?1",
            params![kept.0, absorbed.0, cover],
        )?;
    }
    crate::covers::close_gaps(connection, kept)
}

/// Moves the holds of `absorbed` back and gives each queue the order it had, followed by the
/// holds placed since; one of these goes with the Item it names (item 15).
pub(super) fn holds_back(
    connection: &Connection,
    kept: InstanceId,
    absorbed: InstanceId,
    queue: &[QueuedHold],
) -> Result<(), StoreError> {
    for hold in queue.iter().filter(|hold| hold.of == Side::Absorbed) {
        connection.execute_cached(
            "UPDATE holds SET instance_id = ?2 WHERE id = ?3 AND instance_id = ?1",
            params![kept.0, absorbed.0, hold.hold],
        )?;
    }
    // The Items are back already.
    connection.execute_cached(
        "UPDATE holds SET instance_id = ?2
         WHERE instance_id = ?1 AND item_id IN (SELECT id FROM items WHERE instance_id = ?2)",
        params![kept.0, absorbed.0],
    )?;
    connection.execute_cached(
        "UPDATE bookings SET instance_id = ?2
         WHERE instance_id = ?1 AND coalesce(asked_item_id, item_id)
               IN (SELECT id FROM items WHERE instance_id = ?2)",
        params![kept.0, absorbed.0],
    )?;
    let was = |hold: i64| {
        queue
            .iter()
            .find(|queued| queued.hold == hold && queued.priority > 0)
            .map(|queued| queued.priority)
    };
    for instance in [kept, absorbed] {
        let mut now: Vec<(i64, i64)> = connection
            .prepare_cached(
                "SELECT id, priority FROM holds WHERE instance_id = ?1 AND found IS NULL",
            )?
            .query_map(params![instance.0], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        now.sort_unstable_by_key(|&(hold, priority)| match was(hold) {
            Some(was) => (0, was, hold),
            None => (1, priority, hold),
        });
        let now: Vec<i64> = now.into_iter().map(|(hold, _)| hold).collect();
        in_order(connection, &now)?;
    }
    Ok(())
}
