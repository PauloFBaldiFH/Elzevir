// SPDX-License-Identifier: GPL-3.0-or-later
//! Assigned-desk totals for Studio. Only fixed statements run on this reader.

use std::time::{Duration, Instant};

use elzevir_app::reports::catalog::{
    BlockSource, BranchSource, CirculationGroup, CirculationGrouping, CirculationRow,
};
use elzevir_app::reports::{BranchScope, CirculationLine, PatronsLine, Period};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::BranchId;
use jiff::civil::Date;
use rusqlite::{Connection, Result, params};

/// The branches assigned to `operator`, while the operator may open the branch totals
/// (lgpd.md, item 31; both branch sources declare the same permissions).
pub(super) fn branches(db: &Connection, operator: StaffId) -> Result<Vec<(BranchId, String)>> {
    let projection = BlockSource::Assigned(BranchSource::Circulation).projection();
    if !super::permitted(db, operator, &projection)? {
        return Ok(Vec::new());
    }
    assigned_to(db, operator)
}

/// The branches assigned to `operator`, whatever they may read of them: each entity of the
/// report engine asks for its own permission.
pub(super) fn assigned_to(db: &Connection, operator: StaffId) -> Result<Vec<(BranchId, String)>> {
    let mut query = db.prepare_cached(
        "SELECT b.id,b.name FROM report_branch_grants g
         JOIN branches b ON b.id=g.branch_id WHERE g.staff_id=?1
         ORDER BY b.name COLLATE NAMES,b.id",
    )?;
    query
        .query_map([operator.0], |r| Ok((BranchId(r.get(0)?), r.get(1)?)))?
        .collect()
}

/// The caller owns this dedicated reader. Its deadline cannot affect pooled reads.
fn at_scope<T>(
    db: &mut Connection,
    operator: StaffId,
    scope: BranchScope,
    read: impl FnOnce(&Connection) -> Result<T>,
) -> Result<Option<T>> {
    let deadline = Instant::now() + Duration::from_secs(5);
    db.progress_handler(4096, Some(move || Instant::now() >= deadline))?;
    let tx = db.transaction()?;
    let assigned = branches(&tx, operator)?;
    let allowed = match scope {
        BranchScope::One(branch) => assigned.iter().any(|(id, _)| *id == branch),
        BranchScope::Assigned => !assigned.is_empty(),
    };
    if !allowed {
        return Ok(None);
    }
    read(&tx).map(Some)
}

pub(super) fn patron_totals(
    db: &mut Connection,
    operator: StaffId,
    scope: BranchScope,
    since: Date,
) -> Result<Option<Vec<PatronsLine>>> {
    at_scope(db, operator, scope, |tx| {
        super::patron_lines(tx, since, Some((operator, scope)))
    })
}

pub(super) fn comparison(
    db: &mut Connection,
    operator: StaffId,
    period: Period,
) -> Result<Option<Vec<CirculationLine>>> {
    if !period.fits_studio_circulation() {
        return Ok(None);
    }
    at_scope(db, operator, BranchScope::Assigned, |tx| {
        super::circulation_lines(tx, period, Some((operator, BranchScope::Assigned)))
    })
}

pub(super) fn totals(
    db: &mut Connection,
    operator: StaffId,
    branch: BranchId,
    period: Period,
    grouping: CirculationGrouping,
) -> Result<Option<Vec<CirculationRow>>> {
    if !period.fits_studio_circulation() {
        return Ok(None);
    }
    at_scope(
        db,
        operator,
        BranchScope::One(branch),
        |tx| match grouping {
            CirculationGrouping::Day => daily(tx, branch, period),
            CirculationGrouping::Category => Ok(super::circulation_lines(
                tx,
                period,
                Some((operator, BranchScope::One(branch))),
            )?
            .into_iter()
            .map(|line| CirculationRow {
                group: CirculationGroup::Category(line.category),
                checkouts: line.checkouts,
                returns: line.returns,
            })
            .collect()),
        },
    )
}

fn daily(tx: &Connection, branch: BranchId, period: Period) -> Result<Vec<CirculationRow>> {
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
            Ok(CirculationRow {
                group: CirculationGroup::Day(day),
                checkouts: super::count(r.get(1)?),
                returns: super::count(r.get(2)?),
            })
        },
    )?;
    rows.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use elzevir_app::reports::PatronGroup;
    use jiff::civil::date;

    fn fixture() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        crate::names::teach_order(&db).unwrap();
        db.execute_batch(
            "CREATE TABLE branches(id INTEGER PRIMARY KEY,name);
             CREATE TABLE staff_permissions(staff_id,permission);
             CREATE TABLE disabled_staff(staff_id);
             CREATE TABLE report_branch_grants(staff_id,branch_id);
             CREATE TABLE loans(branch_id,issued_at,patron_id);
             CREATE TABLE returned_loans(branch_id,issued_at,return_branch_id,returned_at,category_id);
             CREATE TABLE patrons(id,category_id,branch_id,last_issued_on,anonymized_at);
             CREATE TABLE patron_categories(id,name);
             CREATE TABLE local_uses(branch_id,used_at);
             INSERT INTO branches VALUES (1,'East'),(2,'West');
             INSERT INTO staff_permissions VALUES (7,'staff_interface'),(7,'report_studio'),(7,'operate_desk');
             INSERT INTO report_branch_grants VALUES (7,1),(8,2);
             INSERT INTO patrons VALUES (4,6,1,'2024-03-02',NULL);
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
        let run = |db: &mut Connection, branch| {
            totals(
                db,
                StaffId(7),
                BranchId(branch),
                period,
                CirculationGrouping::Day,
            )
            .unwrap()
        };
        let east = run(&mut db, 1).unwrap();
        assert_eq!(
            east,
            [
                CirculationRow {
                    group: CirculationGroup::Day(period.from),
                    checkouts: 2,
                    returns: 0
                },
                CirculationRow {
                    group: CirculationGroup::Day(period.to),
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
            [CirculationRow {
                group: CirculationGroup::Day(period.to),
                checkouts: 0,
                returns: 1
            }]
        );
        let fixed = super::super::circulation_lines(&db, period, None).unwrap();
        let daily = east.iter().chain(&west);
        assert_eq!(
            daily.clone().map(|d| d.checkouts).sum::<u64>(),
            fixed.iter().map(|d| d.checkouts).sum::<u64>()
        );
        assert_eq!(
            daily.map(|d| d.returns).sum::<u64>(),
            fixed.iter().map(|d| d.returns).sum::<u64>()
        );
        assert_eq!(fixed.iter().map(|d| d.local_uses).sum::<u64>(), 1);
    }

    #[test]
    fn comparison_counts_events_at_their_assigned_desks_including_repeated_local_uses() {
        let mut db = fixture();
        let period = Period::new(date(2024, 2, 29), date(2024, 3, 1)).unwrap();
        let run = |db: &mut Connection| comparison(db, StaffId(7), period).unwrap();
        db.execute_batch(
            "INSERT INTO branches VALUES (3,'Empty'),(4,'Hidden');
             INSERT INTO report_branch_grants VALUES (7,3);
             INSERT INTO returned_loans VALUES
               (4,'2024-02-29',1,'2024-03-01',NULL),
               (1,'2024-03-01',4,'2024-03-01',6);
             INSERT INTO local_uses VALUES
               (1,'2024-02-29T12:00:00Z'),(2,'2024-03-01T23:59:00-03:00'),
               (2,'2024-03-02T00:00:00+03:00'),(4,'2024-03-01');",
        )
        .unwrap();
        let row = |id, name: &str, checkouts, returns, local_uses| CirculationLine {
            branch_id: BranchId(id),
            branch: name.into(),
            category: None,
            checkouts,
            returns,
            local_uses,
        };
        let east = row(1, "East", 3, 2, 2);
        let empty = row(3, "Empty", 0, 0, 0);
        assert_eq!(run(&mut db).unwrap(), [east.clone(), empty.clone()]);
        db.execute("INSERT INTO report_branch_grants VALUES (7,2)", [])
            .unwrap();
        let rows = run(&mut db).unwrap();
        assert_eq!(rows, [east, empty, row(2, "West", 0, 1, 1)]);
        let fixed = super::super::circulation_lines(&db, period, None).unwrap();
        for line in rows {
            let detail = fixed
                .iter()
                .filter(|other| other.branch_id == line.branch_id);
            assert_eq!(
                line.checkouts,
                detail.clone().map(|d| d.checkouts).sum::<u64>()
            );
            assert_eq!(line.returns, detail.clone().map(|d| d.returns).sum::<u64>());
            assert_eq!(line.local_uses, detail.map(|d| d.local_uses).sum::<u64>());
        }
        let long = Period::new(date(2024, 1, 1), date(2025, 1, 1)).unwrap();
        assert!(comparison(&mut db, StaffId(7), long).unwrap().is_none());
        db.execute("DELETE FROM report_branch_grants WHERE staff_id=7", [])
            .unwrap();
        assert!(run(&mut db).is_none());
    }

    #[test]
    fn categories_use_the_current_open_and_stored_closed_categories() {
        let mut db = fixture();
        let period = Period::new(date(2024, 2, 29), date(2024, 3, 1)).unwrap();
        let run = |db: &mut Connection, branch| {
            totals(
                db,
                StaffId(7),
                BranchId(branch),
                period,
                CirculationGrouping::Category,
            )
            .unwrap()
        };
        let row = |name: Option<&str>, checkouts, returns| CirculationRow {
            group: CirculationGroup::Category(name.map(str::to_owned)),
            checkouts,
            returns,
        };
        // The first closed loan has no patron link. Its two events belong to different desks.
        db.execute_batch(
            "UPDATE returned_loans SET category_id=6 WHERE branch_id=1;
             INSERT INTO patron_categories VALUES (7,'Student');
             UPDATE patrons SET category_id=7;
             INSERT INTO loans VALUES (1,'2024-03-01',4);",
        )
        .unwrap();
        assert!(run(&mut db, 2).is_none());
        assert_eq!(
            run(&mut db, 1).unwrap(),
            [row(Some("Adult"), 1, 1), row(Some("Student"), 2, 0)]
        );
        db.execute("INSERT INTO report_branch_grants VALUES (7,2)", [])
            .unwrap();
        assert_eq!(run(&mut db, 2).unwrap(), [row(Some("Adult"), 0, 1)]);
        db.execute_batch(
            "UPDATE returned_loans SET category_id=NULL;
             DELETE FROM patron_categories WHERE id=6;",
        )
        .unwrap();
        assert_eq!(
            run(&mut db, 1).unwrap(),
            [row(Some("Student"), 2, 0), row(None, 1, 1)]
        );
        assert_eq!(run(&mut db, 2).unwrap(), [row(None, 0, 1)]);
    }

    #[test]
    fn patron_counts_follow_current_home_and_exclude_anonymized_registrations() {
        let mut db = fixture();
        let mut other = fixture();
        let since = date(2024, 3, 2);
        let run = |db: &mut Connection, branch, day| {
            patron_totals(db, StaffId(7), BranchScope::One(BranchId(branch)), day).unwrap()
        };
        db.execute_batch(
            "INSERT INTO patron_categories VALUES (7,'Student');
             INSERT INTO patrons VALUES
              (5,6,1,NULL,NULL),
              (6,7,1,'2024-03-01',NULL),
              (7,7,1,'2024-03-02','2024-03-03'),
              (8,6,2,'2024-03-03',NULL);",
        )
        .unwrap();
        // Two open loans for patron 4 still contribute just one active registration.
        let rows = run(&mut db, 1, since).unwrap();
        let row = |category: &str, patrons, active| PatronsLine {
            branch: "East".into(),
            group: PatronGroup::Category(category.into()),
            patrons,
            active,
        };
        assert_eq!(rows, [row("Adult", 2, 1), row("Student", 1, 0)]);
        let fixed = super::super::patron_lines(&db, since, None).unwrap();
        assert_eq!(fixed.len(), 3);
        assert_eq!(rows, fixed[..2]);
        assert!(run(&mut db, 2, since).is_none());
        assert_eq!(run(&mut other, 1, since).unwrap(), [row("Adult", 1, 1)]);
        db.execute_batch(
            "UPDATE patrons SET branch_id=2 WHERE id=4;
             UPDATE patrons SET category_id=7 WHERE id=5;",
        )
        .unwrap();
        assert_eq!(
            run(&mut db, 1, date(2024, 3, 1)).unwrap(),
            [row("Student", 2, 1)]
        );
        db.execute("INSERT INTO disabled_staff VALUES (7)", [])
            .unwrap();
        assert!(run(&mut db, 1, since).is_none());
    }

    #[test]
    fn comparison_includes_empty_assigned_homes_and_reconciles_with_categories() {
        let mut db = fixture();
        let since = date(2024, 3, 2);
        let compare = |db: &mut Connection| {
            patron_totals(db, StaffId(7), BranchScope::Assigned, since).unwrap()
        };
        db.execute_batch(
            "INSERT INTO branches VALUES (3,'Hidden');
             INSERT INTO report_branch_grants VALUES (7,2);
             INSERT INTO patron_categories VALUES (7,'Student');
             INSERT INTO patrons VALUES
               (5,7,1,NULL,NULL),
               (6,7,1,'2024-03-02',NULL),
               (7,7,2,'2024-03-02','2024-03-03'),
               (8,6,3,'2024-03-03',NULL);",
        )
        .unwrap();
        let row = |id, name: &str, patrons, active| PatronsLine {
            branch: name.to_owned(),
            group: PatronGroup::Home(BranchId(id)),
            patrons,
            active,
        };
        let rows = compare(&mut db).unwrap();
        assert_eq!(rows, [row(1, "East", 3, 2), row(2, "West", 0, 0)]);
        for line in rows {
            let PatronGroup::Home(id) = line.group else {
                panic!("expected a home branch")
            };
            let detail = patron_totals(&mut db, StaffId(7), BranchScope::One(id), since)
                .unwrap()
                .unwrap();
            assert_eq!(line.patrons, detail.iter().map(|r| r.patrons).sum::<u64>());
            assert_eq!(line.active, detail.iter().map(|r| r.active).sum::<u64>());
        }
        db.execute("UPDATE patrons SET branch_id=2 WHERE id=4", [])
            .unwrap();
        assert_eq!(
            compare(&mut db).unwrap(),
            [row(1, "East", 2, 1), row(2, "West", 1, 1)]
        );
        db.execute("DELETE FROM report_branch_grants WHERE branch_id=1", [])
            .unwrap();
        assert_eq!(compare(&mut db).unwrap(), [row(2, "West", 1, 1)]);
        db.execute("DELETE FROM report_branch_grants WHERE staff_id=7", [])
            .unwrap();
        assert!(compare(&mut db).is_none());
    }

    #[test]
    fn assignments_and_permissions_are_current_and_institution_local() {
        let mut db = fixture();
        let mut other = fixture();
        let day = date(2024, 3, 2);
        let run = |db: &mut Connection| {
            totals(
                db,
                StaffId(7),
                BranchId(1),
                Period::new(day, day).unwrap(),
                CirculationGrouping::Day,
            )
            .unwrap()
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
