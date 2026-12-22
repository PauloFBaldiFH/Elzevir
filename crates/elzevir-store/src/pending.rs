// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk's pending work counted on SQLite (`docs/UI_BIBFRAME_INTERACTION_SPEC.md`,
//! §22 item 14).

use elzevir_app::holds_to_pull::PullFilter;
use elzevir_app::pending::{
    CirculationPending, CirculationWork, PatronsPending, PatronsWork, PendingCounts, PendingError,
    PendingReader,
};
use elzevir_domain::catalog::BranchId;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};
use rusqlite::Connection;

use crate::ElzevirStore;

fn count(connection: &Connection, sql: &str) -> rusqlite::Result<u64> {
    let counted: i64 = connection.query_row(sql, [], |row| row.get(0))?;
    Ok(u64::try_from(counted).unwrap_or(0))
}

/// How far a stored due time's wall clock can be from its instant: jiff bounds a zone's
/// offset below 26 hours either way.
const WIDEST_OFFSET: SignedDuration = SignedDuration::from_hours(26);

/// The wall clock of `at` in UTC, written as a stored due time starts.
fn wall_clock(at: Timestamp) -> String {
    at.to_zoned(TimeZone::UTC)
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string()
}

/// Loans past due at `now`, lost Items left out.
///
/// The due time is stored with its zone (`2026-01-19T23:59:00-03:00[America/Sao_Paulo]`),
/// so text order follows its wall clock and not its instant. A wall clock more than the
/// widest offset before `now` is past whatever its zone, and one more than that after is
/// not yet due: those are counted by the index on `due` without reading a row. Only the
/// loans due in the two days around `now` are read and compared as times.
fn overdue(
    connection: &Connection,
    now: Timestamp,
    branch: Option<BranchId>,
) -> rusqlite::Result<u64> {
    // A clock this close to the ends of jiff's range is not a real "now"; the bound then
    // falls back to the end, which still counts every loan right, only more slowly.
    let early = wall_clock(now.checked_sub(WIDEST_OFFSET).unwrap_or(Timestamp::MIN));
    let late = wall_clock(now.checked_add(WIDEST_OFFSET).unwrap_or(Timestamp::MAX));
    let surely: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM loans l JOIN items i ON i.id = l.item_id
             WHERE l.due < ?1 AND i.lost = 0 AND (?2 IS NULL OR l.branch_id = ?2)",
        )?
        .query_row(rusqlite::params![early, at(branch)], |row| row.get(0))?;
    let mut statement = connection.prepare_cached(
        "SELECT l.due FROM loans l JOIN items i ON i.id = l.item_id
         WHERE l.due >= ?1 AND l.due < ?2 AND i.lost = 0 AND (?3 IS NULL OR l.branch_id = ?3)",
    )?;
    let mut rows = statement.query(rusqlite::params![early, late, at(branch)])?;
    let mut past = u64::try_from(surely).unwrap_or(0);
    while let Some(row) = rows.next()? {
        let due: String = row.get(0)?;
        let due: Zoned = due.parse().map_err(|error: jiff::Error| {
            rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, error.into())
        })?;
        if due.timestamp() < now {
            past += 1;
        }
    }
    Ok(past)
}

/// The branch as a query parameter: `NULL` for every branch.
fn at(branch: Option<BranchId>) -> Option<i64> {
    branch.map(|branch| branch.0)
}

/// Holds waiting for pickup at `branch`, or at every branch: the predicate of the list
/// (`waiting_holds.rs`).
fn waiting(connection: &Connection, branch: Option<BranchId>) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM holds WHERE found = 'W' AND (?1 IS NULL OR pickup_id = ?1)",
        )?
        .query_row([at(branch)], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

/// The waiting holds at `branch`, or at every branch, whose patrons asked to cancel them:
/// the fourth group of the list.
fn asked_to_cancel(connection: &Connection, branch: Option<BranchId>) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM hold_cancellation_requests r JOIN holds h ON h.id = r.hold_id
             WHERE h.found = 'W' AND (?1 IS NULL OR h.pickup_id = ?1)",
        )?
        .query_row([at(branch)], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

impl PendingReader for ElzevirStore {
    fn pending(
        &self,
        now: Timestamp,
        branch: Option<BranchId>,
    ) -> Result<PendingCounts, PendingError> {
        self.readers()
            .read(|c| {
                Ok(PendingCounts {
                    overdue: overdue(c, now, branch)?,
                    waiting_holds: waiting(c, branch)?,
                    cancellation_requests: asked_to_cancel(c, branch)?,
                    notices_to_print: count(
                        c,
                        "SELECT count(*) FROM notices
                         WHERE status = 'pending' AND transport = 'print'",
                    )?,
                })
            })
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

fn length<T>(rows: &[T]) -> u64 {
    u64::try_from(rows.len()).unwrap_or(u64::MAX)
}

/// Each count reads the rows of the list it opens, through the list's own reading where
/// one is cheap enough, so the two cannot drift apart (interface §22 item 19).
impl CirculationPending for ElzevirStore {
    fn circulation_work(
        &self,
        today: Date,
        branch: Option<BranchId>,
    ) -> Result<CirculationWork, PendingError> {
        self.readers()
            .read(|c| {
                let policy = crate::policy::circulation_policy(c, &self.circulation)?;
                Ok(CirculationWork {
                    holds_to_pull: u64::try_from(crate::holds_to_pull::pull_count(
                        c,
                        PullFilter {
                            branch,
                            ..PullFilter::opening(today, policy.holds_counted_until(today))
                        },
                        &policy,
                    )?)
                    .unwrap_or(u64::MAX),
                    waiting_holds: waiting(c, branch)?,
                    // The predicate and joins of the print queue (notices.rs, `pending`).
                    notices_to_print: count(
                        c,
                        "SELECT count(*) FROM notices n
                         JOIN patrons p ON p.id = n.patron_id
                         JOIN branches b ON b.id = n.branch_id
                         WHERE n.status = 'pending' AND n.transport = 'print'",
                    )?,
                })
            })
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

impl PatronsPending for ElzevirStore {
    fn patrons_work(&self) -> Result<PatronsWork, PendingError> {
        self.readers()
            .read(|c| {
                Ok(PatronsWork {
                    detail_requests: length(&crate::patron_details::requests(c, None)?),
                })
            })
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::{Offset, TimeZone};
    use jiff::{SignedDuration, Timestamp};
    use rusqlite::Connection;

    use super::overdue;

    /// Every loan's due time compared as a time: the count the bounds must keep.
    fn each_one(connection: &Connection, now: Timestamp) -> u64 {
        let mut statement = connection
            .prepare("SELECT l.due FROM loans l JOIN items i ON i.id = l.item_id WHERE i.lost = 0")
            .unwrap();
        let dues = statement
            .query_map([], |row| row.get::<_, String>(0))
            .unwrap()
            .map(|due| due.unwrap().parse::<jiff::Zoned>().unwrap());
        dues.filter(|due| due.timestamp() < now)
            .count()
            .try_into()
            .unwrap()
    }

    #[test]
    fn the_bounds_count_what_reading_every_loan_counts() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE items (id INTEGER PRIMARY KEY, lost INTEGER NOT NULL);
                 CREATE TABLE loans (id INTEGER PRIMARY KEY, item_id INTEGER NOT NULL, due TEXT, branch_id INTEGER);
                 CREATE INDEX loans_by_due ON loans (due);",
            )
            .unwrap();
        let now: Timestamp = "2026-03-08T06:30:00Z".parse().unwrap();
        let zones = [
            TimeZone::get("America/Sao_Paulo").unwrap(),
            TimeZone::get("Pacific/Kiritimati").unwrap(),
            TimeZone::get("Pacific/Pago_Pago").unwrap(),
            TimeZone::get("America/New_York").unwrap(),
            TimeZone::UTC,
            TimeZone::fixed(Offset::from_seconds(25 * 3600 + 59 * 60).unwrap()),
            TimeZone::fixed(Offset::from_seconds(-(25 * 3600 + 59 * 60)).unwrap()),
        ];
        let mut item = 0;
        for zone in &zones {
            // Every quarter hour from three days before `now` to three days after, with a
            // second on either side of `now` itself, and a lost Item now and then.
            let quarters = (-288..=288).map(|quarter| SignedDuration::from_mins(15 * quarter));
            let seconds = [-1, 0, 1].map(SignedDuration::from_secs);
            for shift in quarters.chain(seconds) {
                item += 1;
                let due = (now + shift).to_zoned(zone.clone());
                connection
                    .execute(
                        "INSERT INTO items (id, lost) VALUES (?1, ?2)",
                        rusqlite::params![item, i64::from(item % 7 == 0)],
                    )
                    .unwrap();
                connection
                    .execute(
                        "INSERT INTO loans (item_id, due) VALUES (?1, ?2)",
                        rusqlite::params![item, due.to_string()],
                    )
                    .unwrap();
            }
        }
        for probe in [
            now,
            now - SignedDuration::from_hours(30),
            now + SignedDuration::from_hours(30),
        ] {
            assert_eq!(
                overdue(&connection, probe, None).unwrap(),
                each_one(&connection, probe),
                "{probe}"
            );
        }
        assert!(overdue(&connection, now, None).unwrap() > 0);
    }
}
