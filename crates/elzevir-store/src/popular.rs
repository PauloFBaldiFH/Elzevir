// SPDX-License-Identifier: GPL-3.0-or-later
//! Counts the most borrowed and the most held titles (docs/specs/opac/showcases-of-use.md).

use elzevir_app::popular::{FEWEST_PATRONS, MOST_TITLES, Use, UseAsked, UseCountError, UseCounts};
use elzevir_domain::catalog::InstanceId;
use jiff::civil::Date;
use rusqlite::{Connection, params};

use crate::{ElzevirStore, StoreError};

/// A loan that ended keeps its patron only when they keep a reading history, so a loan
/// without one counts as a patron of its own, and a known patron counts once, however many
/// times they took the title (item 3). Ties go to the title catalogued last.
const BORROWED: &str = "
SELECT i.instance_id
FROM (SELECT item_id, patron_id, branch_id, 'c' || id AS loan FROM loans
      WHERE substr(issued_at, 1, 10) >= ?1
      UNION ALL
      SELECT item_id, patron_id, branch_id, 'r' || id FROM returned_loans
      WHERE substr(issued_at, 1, 10) >= ?1) l
JOIN items i ON i.id = l.item_id
WHERE ?2 IS NULL OR l.branch_id = ?2
GROUP BY i.instance_id
HAVING count(DISTINCT coalesce('p' || l.patron_id, l.loan)) >= ?3
ORDER BY count(*) DESC, i.instance_id DESC
LIMIT ?4";

/// The holds that wait, are set aside or were filled; one given up says less of what people
/// want, and may have been a mistake (item 1).
const HELD: &str = "
SELECT h.instance_id
FROM (SELECT instance_id, patron_id, pickup_id, 'w' || id AS hold FROM holds
      WHERE placed_on >= ?1
      UNION ALL
      SELECT instance_id, patron_id, pickup_id, 'e' || id FROM ended_holds
      WHERE placed_on >= ?1 AND outcome = 'FILLED') h
WHERE ?2 IS NULL OR h.pickup_id = ?2
GROUP BY h.instance_id
HAVING count(DISTINCT coalesce('p' || h.patron_id, h.hold)) >= ?3
ORDER BY count(*) DESC, h.instance_id DESC
LIMIT ?4";

fn most_used(c: &Connection, asked: UseAsked, since: Date) -> rusqlite::Result<Vec<InstanceId>> {
    let mut query = c.prepare_cached(match asked.what {
        Use::Borrowed => BORROWED,
        Use::Held => HELD,
    })?;
    query
        .query_map(
            params![
                since.to_string(),
                asked.branch.map(|branch| branch.0),
                FEWEST_PATRONS,
                MOST_TITLES
            ],
            |row| row.get(0).map(InstanceId),
        )?
        .collect()
}

/// Adds the choice of having the page, off as in a new Koha (item 5).
pub(crate) fn add_choice(connection: &Connection) -> Result<(), StoreError> {
    let present: bool = connection.query_row(
        "SELECT EXISTS (SELECT 1 FROM pragma_table_info('catalog_settings')
                        WHERE name = 'popular_titles')",
        [],
        |row| row.get(0),
    )?;
    if !present {
        connection.execute_batch(
            "ALTER TABLE catalog_settings ADD COLUMN popular_titles INTEGER NOT NULL
                 DEFAULT 0 CHECK (popular_titles IN (0, 1));",
        )?;
    }
    Ok(())
}

impl UseCounts for ElzevirStore {
    fn most_used(&self, asked: UseAsked, since: Date) -> Result<Vec<InstanceId>, UseCountError> {
        self.readers()
            .read(|c| most_used(c, asked, since))
            .map_err(|error| UseCountError(Box::new(error)))
    }
}

#[cfg(test)]
mod tests {
    use elzevir_app::popular::UsePeriod;
    use elzevir_domain::catalog::BranchId;
    use jiff::civil::date;

    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE items (id INTEGER PRIMARY KEY, instance_id INTEGER);
             CREATE TABLE loans (id INTEGER PRIMARY KEY, item_id, patron_id, branch_id, issued_at);
             CREATE TABLE returned_loans (id INTEGER PRIMARY KEY, item_id, patron_id, branch_id,
                 issued_at);
             CREATE TABLE holds (id INTEGER PRIMARY KEY, instance_id, patron_id, pickup_id,
                 placed_on);
             CREATE TABLE ended_holds (id INTEGER PRIMARY KEY, instance_id, patron_id, pickup_id,
                 placed_on, outcome);
             INSERT INTO items VALUES (1, 1), (2, 1), (3, 2), (4, 3);",
        )
        .unwrap();
        db
    }

    fn titles(db: &Connection, what: Use, branch: Option<i64>) -> Vec<i64> {
        let asked = UseAsked {
            what,
            period: UsePeriod::Month,
            branch: branch.map(BranchId),
        };
        most_used(db, asked, date(2026, 11, 24))
            .unwrap()
            .into_iter()
            .map(|title| title.0)
            .collect()
    }

    #[test]
    fn a_title_needs_three_patrons_and_a_known_one_counts_once() {
        let db = database();
        db.execute_batch(
            // Title 1: two loans now and one ended with no name. Title 2: one patron, four
            // times. Title 3: three, one of them before the period.
            "INSERT INTO loans (item_id, patron_id, branch_id, issued_at) VALUES
                 (1, 10, 1, '2026-12-01T10:00:00-03:00[America/Sao_Paulo]'),
                 (2, 11, 2, '2026-11-24T08:00:00-03:00[America/Sao_Paulo]'),
                 (3, 10, 1, '2026-12-20T10:00:00-03:00[America/Sao_Paulo]');
             INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at) VALUES
                 (1, NULL, 1, '2026-12-02T10:00:00-03:00[America/Sao_Paulo]'),
                 (3, 10, 1, '2026-12-03T10:00:00-03:00[America/Sao_Paulo]'),
                 (3, 10, 1, '2026-12-04T10:00:00-03:00[America/Sao_Paulo]'),
                 (3, 10, 1, '2026-12-05T10:00:00-03:00[America/Sao_Paulo]'),
                 (4, NULL, 1, '2026-12-05T10:00:00-03:00[America/Sao_Paulo]'),
                 (4, NULL, 1, '2026-12-06T10:00:00-03:00[America/Sao_Paulo]'),
                 (4, NULL, 1, '2026-11-23T23:59:00-03:00[America/Sao_Paulo]');",
        )
        .unwrap();
        assert_eq!(titles(&db, Use::Borrowed, None), [1]);
        assert_eq!(titles(&db, Use::Borrowed, Some(1)), [0_i64; 0]);
        // One loan more of each: title 3 has three patrons and title 1 has more loans.
        db.execute_batch(
            "INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at) VALUES
                 (4, 12, 1, '2026-12-07T10:00:00-03:00[America/Sao_Paulo]'),
                 (1, 12, 1, '2026-12-07T10:00:00-03:00[America/Sao_Paulo]');",
        )
        .unwrap();
        assert_eq!(titles(&db, Use::Borrowed, None), [1, 3]);
        // Equal, the title catalogued last comes first.
        assert_eq!(titles(&db, Use::Borrowed, Some(1)), [3, 1]);
    }

    #[test]
    fn a_hold_given_up_does_not_count() {
        let db = database();
        db.execute_batch(
            "INSERT INTO holds (instance_id, patron_id, pickup_id, placed_on) VALUES
                 (1, 10, 1, '2026-12-01'), (1, 11, 1, '2026-12-01'), (2, 10, 1, '2026-12-01'),
                 (2, 11, 1, '2026-12-01');
             INSERT INTO ended_holds (instance_id, patron_id, pickup_id, placed_on, outcome) VALUES
                 (1, NULL, 1, '2026-12-01', 'FILLED'), (2, 12, 1, '2026-12-01', 'CANCELLED');",
        )
        .unwrap();
        assert_eq!(titles(&db, Use::Held, None), [1]);
        assert_eq!(titles(&db, Use::Held, Some(2)), [0_i64; 0]);
    }
}
