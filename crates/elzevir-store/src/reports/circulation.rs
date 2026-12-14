// SPDX-License-Identifier: GPL-3.0-or-later
//! Assigned-desk totals for Studio. Only fixed statements run on this reader.

use std::time::{Duration, Instant};

use elzevir_app::reports::Period;
use elzevir_app::reports::catalog::CirculationDay;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use rusqlite::{Connection, Result, params};

pub(super) fn branches(db: &Connection, operator: StaffId) -> Result<Vec<(BranchId, String)>> {
    let mut query = db.prepare_cached(
        "SELECT b.id,b.name FROM report_branch_grants g
         JOIN branches b ON b.id=g.branch_id WHERE g.staff_id=?1
         AND NOT EXISTS (SELECT 1 FROM disabled_staff WHERE staff_id=?1)
         AND (SELECT count(*) FROM staff_permissions WHERE staff_id=?1
              AND permission IN ('staff_interface','circulation','report_studio'))=3
         ORDER BY b.name,b.id",
    )?;
    query
        .query_map([operator.0], |r| Ok((BranchId(r.get(0)?), r.get(1)?)))?
        .collect()
}

/// The caller owns this dedicated reader. Its deadline cannot affect pooled reads.
pub(super) fn days(
    db: &mut Connection,
    operator: StaffId,
    branch: BranchId,
    period: Period,
) -> Result<Option<Vec<CirculationDay>>> {
    if !period.fits_daily_table() {
        return Ok(None);
    }
    let deadline = Instant::now() + Duration::from_secs(5);
    db.progress_handler(4096, Some(move || Instant::now() >= deadline))?;
    let tx = db.transaction()?;
    if !branches(&tx, operator)?.iter().any(|(id, _)| *id == branch) {
        return Ok(None);
    }
    // Read open and completed loans together so a concurrent check-in cannot
    // count the same issue twice. Returns belong to the receiving branch.
    let mut query = tx.prepare(
        "WITH events(day, issued, received) AS (
           SELECT substr(issued_at,1,10),1,0 FROM loans
           WHERE branch_id=?1 AND substr(issued_at,1,10) BETWEEN ?2 AND ?3
           UNION ALL
           SELECT substr(issued_at,1,10),1,0 FROM returned_loans
           WHERE branch_id=?1 AND substr(issued_at,1,10) BETWEEN ?2 AND ?3
           UNION ALL
           SELECT substr(returned_at,1,10),0,1 FROM returned_loans
           WHERE return_branch_id=?1 AND substr(returned_at,1,10) BETWEEN ?2 AND ?3)
         SELECT day,sum(issued),sum(received) FROM events GROUP BY day ORDER BY day",
    )?;
    let rows = query.query_map(
        params![branch.0, period.from.to_string(), period.to.to_string()],
        |r| {
            let day = r
                .get::<_, String>(0)?
                .parse()
                .map_err(|_| rusqlite::Error::InvalidQuery)?;
            Ok(CirculationDay {
                day,
                checkouts: super::count(r.get(1)?),
                returns: super::count(r.get(2)?),
            })
        },
    )?;
    rows.collect::<Result<Vec<_>>>().map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE branches(id INTEGER PRIMARY KEY,name);
             CREATE TABLE staff_permissions(staff_id,permission);
             CREATE TABLE disabled_staff(staff_id);
             CREATE TABLE report_branch_grants(staff_id,branch_id);
             CREATE TABLE loans(branch_id,issued_at,patron_id);
             CREATE TABLE returned_loans(branch_id,issued_at,return_branch_id,returned_at,category_id);
             CREATE TABLE patrons(id,category_id);
             CREATE TABLE patron_categories(id,name);
             CREATE TABLE local_uses(branch_id,used_at);
             INSERT INTO branches VALUES (1,'East'),(2,'West');
             INSERT INTO staff_permissions VALUES (7,'staff_interface'),(7,'report_studio'),(7,'circulation');
             INSERT INTO report_branch_grants VALUES (7,1),(8,2);
             INSERT INTO patrons VALUES (4,6);
             INSERT INTO patron_categories VALUES (6,'Adult');
             INSERT INTO loans VALUES (1,'2024-02-29T23:10:00-03:00',4),(1,'2024-03-02T01:00:00+03:00',4);
             INSERT INTO returned_loans VALUES
                (1,'2024-02-29T23:10:00-03:00',2,'2024-03-01T00:30:00+03:00',NULL),
                (2,'2024-02-28T10:00:00Z',1,'2024-03-01T12:00:00Z',6);
             INSERT INTO local_uses VALUES (1,'2024-02-29T12:00:00Z');",
        ).unwrap();
        db
    }

    #[test]
    fn both_events_follow_their_own_branch_and_local_day() {
        let mut db = fixture();
        let period = Period::new(date(2024, 2, 29), date(2024, 3, 1)).unwrap();
        let run =
            |db: &mut Connection, branch| days(db, StaffId(7), BranchId(branch), period).unwrap();
        let east = run(&mut db, 1).unwrap();
        assert_eq!(
            east,
            [
                CirculationDay {
                    day: period.from,
                    checkouts: 2,
                    returns: 0
                },
                CirculationDay {
                    day: period.to,
                    checkouts: 0,
                    returns: 1
                },
            ]
        );
        assert!(run(&mut db, 2).is_none());
        db.execute("INSERT INTO report_branch_grants VALUES (7,2)", [])
            .unwrap();
        let west = run(&mut db, 2).unwrap();
        assert_eq!(
            west,
            [CirculationDay {
                day: period.to,
                checkouts: 0,
                returns: 1
            }]
        );
        let mut fixed = db.prepare(super::super::CIRCULATION).unwrap();
        let totals: (i64, i64) = fixed
            .query_map(["2024-02-29", "2024-03-01"], |r| {
                Ok((r.get::<_, i64>(2)?, r.get::<_, i64>(3)?))
            })
            .unwrap()
            .map(Result::unwrap)
            .fold((0, 0), |(a, b), (x, y)| (a + x, b + y));
        let daily = east.iter().chain(&west);
        assert_eq!(
            daily.clone().map(|d| d.checkouts).sum::<u64>(),
            super::super::count(totals.0)
        );
        assert_eq!(
            daily.map(|d| d.returns).sum::<u64>(),
            super::super::count(totals.1)
        );
    }

    #[test]
    fn assignments_and_permissions_are_current_and_institution_local() {
        let mut db = fixture();
        let mut other = fixture();
        let day = date(2024, 3, 2);
        let run = |db: &mut Connection| {
            days(db, StaffId(7), BranchId(1), Period::new(day, day).unwrap()).unwrap()
        };
        assert_eq!(
            branches(&db, StaffId(7)).unwrap(),
            [(BranchId(1), "East".into())]
        );
        other.execute("DELETE FROM loans", []).unwrap();
        assert!(run(&mut other).unwrap().is_empty());
        assert_eq!(run(&mut db).unwrap()[0].checkouts, 1);
        db.execute("DELETE FROM report_branch_grants", []).unwrap();
        assert!(run(&mut db).is_none());
        other
            .execute(
                "DELETE FROM staff_permissions WHERE permission='report_studio'",
                [],
            )
            .unwrap();
        assert!(run(&mut other).is_none());
    }
}
