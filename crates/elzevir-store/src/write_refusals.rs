// SPDX-License-Identifier: GPL-3.0-or-later
//! The changes refused because the write queue was full, by day
//! (docs/specs/operations/system-health.md, item 14).

use elzevir_app::system_health::Refusals;
use jiff::civil::Date;
use rusqlite::{Connection, OptionalExtension as _, params};

use crate::cached::CachedStatements;

/// The days kept: enough to see whether it is getting worse.
const KEPT: &str = "-90 days";

/// Adds `refused` to today's count. Koha has no such count.
pub(crate) fn add(connection: &Connection, refused: u64) -> rusqlite::Result<()> {
    connection.execute_cached(
        "INSERT INTO write_refusals (day, refused, last_at)
         VALUES (date('now'), ?1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
         ON CONFLICT (day) DO UPDATE SET refused = refused + excluded.refused,
                                         last_at = excluded.last_at",
        [i64::try_from(refused).unwrap_or(i64::MAX)],
    )?;
    connection.execute_cached(
        "DELETE FROM write_refusals WHERE day < date('now', ?1)",
        params![KEPT],
    )?;
    Ok(())
}

/// The refusals written down from the day `since`, and when the last one was.
pub(crate) fn since(connection: &Connection, since: Date) -> rusqlite::Result<Refusals> {
    let found: Option<(i64, String)> = connection
        .prepare_cached(
            "SELECT sum(refused), max(last_at) FROM write_refusals
             WHERE day >= ?1 HAVING count(*) > 0",
        )?
        .query_row([since.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))
        .optional()?;
    Ok(
        found.map_or_else(Refusals::default, |(refused, last)| Refusals {
            refused: u64::try_from(refused).unwrap_or(0),
            last: last.parse().ok(),
        }),
    )
}
