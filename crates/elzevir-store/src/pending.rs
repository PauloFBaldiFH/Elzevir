// SPDX-License-Identifier: GPL-3.0-or-later
//! The desk's pending work counted on SQLite (`docs/UI_BIBFRAME_INTERACTION_SPEC.md`,
//! §22 item 14).

use elzevir_app::holds_to_pull::PullFilter;
use elzevir_app::overdue_loans::{
    OverdueLoan, OverdueOrder, OverduePage, OverdueReader, ROWS_PER_PAGE,
};
use elzevir_app::pending::{
    CirculationPending, CirculationWork, PatronsPending, PatronsWork, PendingCounts, PendingError,
    PendingReader,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{BranchId, ItemId};
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Zoned};
use rusqlite::Connection;

use crate::{ElzevirStore, StoreError};

/// The notices the print queue (notices.rs, `pending`) has for `actor`, by its predicate and
/// joins.
fn to_print(connection: &Connection, actor: StaffId) -> Result<u64, StoreError> {
    let sight = crate::patron_sight::seen_by(connection, actor)?;
    // Only the constant goes into the text; every value is bound.
    let counted: i64 = connection
        .prepare_cached(&format!(
            "SELECT count(*) FROM notices n
             JOIN patrons p ON p.id = n.patron_id
             JOIN branches b ON b.id = n.branch_id
             WHERE n.status = 'pending' AND n.transport = 'print' AND {}
               AND (?1 IS NULL OR p.branch_id IN (SELECT value FROM json_each(?1)))",
            *crate::notices::STILL_TRUE
        ))?
        .query_row([sight], |row| row.get(0))?;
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
///
/// The loans surely past due are counted without their Items, and those of lost Items are
/// then taken off, found by the index `items_lost`: looking each Item up made the count grow
/// with the overdue loans (docs/performance/t-med-05-volume.md).
fn overdue(
    connection: &Connection,
    now: Timestamp,
    branch: Option<BranchId>,
) -> rusqlite::Result<u64> {
    Ok(Overdue::read(connection, now, branch)?.total)
}

/// The overdue loans of a branch, as the count and the list read them.
struct Overdue {
    /// A loan whose due time starts before this wall clock is overdue in any zone.
    early: String,
    /// The overdue loans due from `early` on, compared as times.
    near: Vec<i64>,
    total: u64,
}

impl Overdue {
    fn read(
        connection: &Connection,
        now: Timestamp,
        branch: Option<BranchId>,
    ) -> rusqlite::Result<Self> {
        // A clock this close to the ends of jiff's range is not a real "now"; the bound then
        // falls back to the end, which still counts every loan right, only more slowly.
        let early = wall_clock(now.checked_sub(WIDEST_OFFSET).unwrap_or(Timestamp::MIN));
        let late = wall_clock(now.checked_add(WIDEST_OFFSET).unwrap_or(Timestamp::MAX));
        let surely: i64 = connection
            .prepare_cached(
                "SELECT (SELECT count(*) FROM loans l
                         WHERE l.due < ?1 AND (?2 IS NULL OR l.branch_id = ?2))
                      - (SELECT count(*) FROM items i JOIN loans l ON l.item_id = i.id
                         WHERE i.lost <> 0 AND l.due < ?1
                           AND (?2 IS NULL OR l.branch_id = ?2))",
            )?
            .query_row(rusqlite::params![early, at(branch)], |row| row.get(0))?;
        let mut statement = connection.prepare_cached(
            "SELECT l.due, l.id FROM loans l JOIN items i ON i.id = l.item_id
         WHERE l.due >= ?1 AND l.due < ?2 AND i.lost = 0 AND (?3 IS NULL OR l.branch_id = ?3)",
        )?;
        let mut rows = statement.query(rusqlite::params![early, late, at(branch)])?;
        let mut near = Vec::new();
        while let Some(row) = rows.next()? {
            let due: String = row.get(0)?;
            let due: Zoned =
                elzevir_domain::moment::stored(&due).map_err(|error: jiff::Error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        error.into(),
                    )
                })?;
            if due.timestamp() < now {
                near.push(row.get(1)?);
            }
        }
        drop(rows);
        drop(statement);
        let total = u64::try_from(surely).unwrap_or(0) + length(&near);
        Ok(Self { early, near, total })
    }
}

impl OverdueReader for ElzevirStore {
    fn overdue_loans(
        &self,
        now: Timestamp,
        branch: Option<BranchId>,
        order: OverdueOrder,
        page: usize,
    ) -> Result<OverduePage, PendingError> {
        self.readers()
            .read(|c| overdue_page(c, now, branch, (order, page)))
            .map_err(|error: rusqlite::Error| PendingError(error.to_string()))
    }
}

fn overdue_page(
    connection: &Connection,
    now: Timestamp,
    branch: Option<BranchId>,
    (order, page): (OverdueOrder, usize),
) -> rusqlite::Result<OverduePage> {
    let overdue = Overdue::read(connection, now, branch)?;
    let sorted = match order {
        OverdueOrder::Due => "l.due, l.id",
        OverdueOrder::Title => "n.title COLLATE NAMES, l.due, l.id",
    };
    let near = overdue.near.iter().map(i64::to_string).collect::<Vec<_>>();
    let mut statement = connection.prepare_cached(&format!(
        "SELECT i.id, i.barcode, n.title, l.due
         FROM loans l JOIN items i ON i.id = l.item_id JOIN instances n ON n.id = i.instance_id
         WHERE i.lost = 0 AND (?1 IS NULL OR l.branch_id = ?1)
           AND (l.due < ?2 OR l.id IN (SELECT value FROM json_each(?3)))
         ORDER BY {sorted} LIMIT ?4 OFFSET ?5"
    ))?;
    let whole = |number: usize| i64::try_from(number).unwrap_or(i64::MAX);
    let rows = statement
        .query_map(
            rusqlite::params![
                at(branch),
                overdue.early,
                format!("[{}]", near.join(",")),
                whole(ROWS_PER_PAGE),
                whole(page.saturating_sub(1).saturating_mul(ROWS_PER_PAGE)),
            ],
            |row| {
                Ok(OverdueLoan {
                    item: ItemId(row.get(0)?),
                    barcode: row
                        .get::<_, Option<String>>(1)?
                        .filter(|barcode| !barcode.is_empty()),
                    title: row.get(2)?,
                    due: civil(&row.get::<_, String>(3)?, 3)?,
                })
            },
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(OverduePage {
        total: overdue.total,
        rows,
    })
}

/// The wall clock a stored moment was written with, in its own zone; a date alone is its
/// midnight.
pub(crate) fn civil(stored: &str, column: usize) -> rusqlite::Result<DateTime> {
    stored.parse().map_err(|error: jiff::Error| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Text, error.into())
    })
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

/// The holds still in the queue at `branch`, or at every branch, whose patrons asked to
/// cancel them: the predicate of their part of the list (`waiting_holds.rs`).
fn asked_in_queue(connection: &Connection, branch: Option<BranchId>) -> rusqlite::Result<u64> {
    let found: i64 = connection
        .prepare_cached(
            "SELECT count(*) FROM hold_cancellation_requests r JOIN holds h ON h.id = r.hold_id
             WHERE h.found IS NULL AND (?1 IS NULL OR h.pickup_id = ?1)",
        )?
        .query_row([at(branch)], |row| row.get(0))?;
    Ok(u64::try_from(found).unwrap_or(0))
}

impl PendingReader for ElzevirStore {
    fn pending(
        &self,
        actor: StaffId,
        now: Timestamp,
        branch: Option<BranchId>,
    ) -> Result<PendingCounts, PendingError> {
        self.readers()
            .read(|c| {
                Ok(PendingCounts {
                    overdue: overdue(c, now, branch)?,
                    waiting_holds: waiting(c, branch)?,
                    cancellation_requests: asked_to_cancel(c, branch)?,
                    queued_requests: asked_in_queue(c, branch)?,
                    notices_to_print: to_print(c, actor)?,
                })
            })
            .map_err(|error: StoreError| PendingError(error.to_string()))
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
        actor: StaffId,
        now: &Zoned,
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
                            ..PullFilter::opening(
                                now.date(),
                                policy.holds_counted_until(now.date()),
                                crate::holds_to_pull::opens_since(c, &policy)?,
                            )
                        },
                        (now.date(), &policy),
                    )?)
                    .unwrap_or(u64::MAX),
                    overdue: overdue(c, now.timestamp(), branch)?,
                    waiting_holds: waiting(c, branch)?,
                    left_on_hold_shelf: length(&crate::waiting_holds::left_on_shelf(c, branch)?),
                    notices_to_print: to_print(c, actor)?,
                    loan_notes: crate::loan_notes::unseen(c, branch)?,
                    claimed_items: crate::return_claims::looked_for_count(c, branch)?,
                })
            })
            .map_err(|error: StoreError| PendingError(error.to_string()))
    }
}

impl PatronsPending for ElzevirStore {
    fn patrons_work(&self, actor: StaffId) -> Result<PatronsWork, PendingError> {
        self.readers()
            .read(|c| {
                let sight = crate::patron_sight::seen_by(c, actor)?;
                let sight = sight.as_deref();
                let asked = crate::patron_sight::detail_requests(c, actor.0)?;
                let asked = crate::patron_sight::branches(&asked);
                Ok(PatronsWork {
                    detail_requests: length(&crate::patron_details::requests(
                        c,
                        None,
                        asked.as_deref(),
                    )?),
                    erasure_requests: length(&crate::patron_erasure::requests(c, sight)?),
                    discharge_requests: u64::try_from(crate::discharges::waiting_count(c, sight)?)
                        .unwrap_or(u64::MAX),
                })
            })
            .map_err(|error: StoreError| PendingError(error.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use jiff::tz::{Offset, TimeZone};
    use jiff::{SignedDuration, Timestamp};
    use rusqlite::Connection;

    use super::{OverdueOrder, overdue, overdue_page};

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
        crate::names::teach_order(&connection).unwrap();
        connection
            .execute_batch(
                "CREATE TABLE instances (id INTEGER PRIMARY KEY, title TEXT NOT NULL);
                 INSERT INTO instances VALUES (1, 'Dom Casmurro');
                 CREATE TABLE items (id INTEGER PRIMARY KEY, lost INTEGER NOT NULL,
                                     barcode TEXT, instance_id INTEGER NOT NULL DEFAULT 1);
                 CREATE TABLE loans (id INTEGER PRIMARY KEY, item_id INTEGER NOT NULL, due TEXT, branch_id INTEGER);
                 CREATE INDEX loans_by_due ON loans (due);
                 CREATE INDEX items_lost ON items (id) WHERE lost <> 0;",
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
            // The pages of the list hold each loan counted once, in either order.
            for order in [OverdueOrder::Due, OverdueOrder::Title] {
                let mut listed = std::collections::BTreeSet::new();
                for page in 1.. {
                    let shown = overdue_page(&connection, probe, None, (order, page)).unwrap();
                    assert_eq!(shown.total, each_one(&connection, probe), "{probe}");
                    if shown.rows.is_empty() {
                        break;
                    }
                    listed.extend(shown.rows.iter().map(|loan| loan.item.0));
                }
                assert_eq!(
                    u64::try_from(listed.len()).unwrap(),
                    each_one(&connection, probe),
                    "{probe}"
                );
            }
        }
        assert!(overdue(&connection, now, None).unwrap() > 0);
    }
}
