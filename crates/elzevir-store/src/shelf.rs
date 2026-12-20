// SPDX-License-Identifier: GPL-3.0-or-later
//! Advisory shelf checks on one read snapshot.

use elzevir_app::call_number::{ShelfKind, ShelfMatch, ShelfProbe};
use elzevir_domain::catalog::InstanceId;
use rusqlite::{Connection, params};

// Group copies first. Resolve agents only for other Works, then take one
// deterministic example per category so a popular mark cannot flood the grid.
const CHECK: &str = "
WITH candidates AS (
    SELECT DISTINCT instance_id
    FROM items
    WHERE withdrawn = 0 AND call_number IS NOT NULL
      AND upper(trim(call_number)) = upper(trim(?2))
      AND instance_id <> ?1
      AND (?3 IS NULL OR home_branch = ?3)
      AND (NOT ?4 OR collection_id IS ?5)
), related AS (
    SELECT other.id, CASE
        WHEN other.work_id = current.work_id THEN 1
        WHEN EXISTS (
            SELECT 1 FROM contributions a JOIN contributions b ON a.agent_id = b.agent_id
            WHERE a.work_id = current.work_id AND b.work_id = other.work_id
              AND a.is_primary = 1 AND b.is_primary = 1
        ) THEN 2 ELSE 3 END AS kind
    FROM candidates JOIN instances other ON other.id = candidates.instance_id
    JOIN instances current ON current.id = ?1
), examples AS (
    SELECT kind, count(*) AS total, min(id) AS example FROM related GROUP BY kind
)
SELECT kind, total, example, i.title, i.edition
FROM examples JOIN instances i ON i.id = example ORDER BY kind";

pub(crate) fn matches(
    c: &Connection,
    instance: InstanceId,
    probes: &[ShelfProbe],
) -> rusqlite::Result<Vec<Vec<ShelfMatch>>> {
    let snapshot = c.unchecked_transaction()?;
    let mut query = snapshot.prepare_cached(CHECK)?;
    probes
        .iter()
        .map(|probe| {
            query
                .query_map(
                    params![
                        instance.0,
                        probe.number,
                        probe.branch,
                        probe.within_collection,
                        probe.collection
                    ],
                    |row| {
                        Ok(ShelfMatch {
                            kind: match row.get::<_, i64>(0)? {
                                1 => ShelfKind::Instance,
                                2 => ShelfKind::Agent,
                                _ => ShelfKind::Work,
                            },
                            count: row.get(1)?,
                            instance: row.get(2)?,
                            title: row.get(3)?,
                            edition: row.get(4)?,
                        })
                    },
                )?
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_relationship_without_counting_copies_or_withdrawn_items() -> rusqlite::Result<()>
    {
        let db = Connection::open_in_memory()?;
        db.execute_batch("
            CREATE TABLE items(instance_id,call_number,home_branch,collection_id,withdrawn);
            CREATE INDEX items_by_shelf_mark ON items(upper(trim(call_number)),home_branch,instance_id)
                WHERE withdrawn = 0 AND call_number IS NOT NULL;
            CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id,title,edition);
            CREATE TABLE contributions(work_id,agent_id,is_primary);
            INSERT INTO instances VALUES (1,10,'A',NULL),(2,10,'A','2'),(3,20,'B',NULL),
                (4,30,'C',NULL),(5,40,'D',NULL),(6,50,'E',NULL);
            INSERT INTO contributions VALUES (10,11,1),(20,11,1),(30,11,0);
            INSERT INTO items VALUES (1,'A012',1,8,0),(2,' a012 ',1,8,0),(2,'A012',1,8,0),
                (3,'A012',1,8,0),(4,'A012',1,NULL,0),(5,'A012',2,NULL,0),
                (6,'A012',1,8,1),(6,'A12',1,8,0);
        ")?;
        let probe = ShelfProbe {
            number: "A012".into(),
            branch: Some(1),
            within_collection: true,
            collection: Some(8),
        };
        let rows = matches(
            &db,
            InstanceId(1),
            &[
                probe.clone(),
                ShelfProbe {
                    collection: None,
                    ..probe.clone()
                },
                ShelfProbe {
                    within_collection: false,
                    ..probe.clone()
                },
                ShelfProbe {
                    branch: None,
                    within_collection: false,
                    ..probe
                },
            ],
        )?;
        let [assigned, unassigned, branch, library] = rows.as_slice() else {
            return Err(rusqlite::Error::QueryReturnedNoRows);
        };
        assert!(matches!(
            assigned.as_slice(),
            [
                ShelfMatch {
                    kind: ShelfKind::Instance,
                    count: 1,
                    ..
                },
                ShelfMatch {
                    kind: ShelfKind::Agent,
                    count: 1,
                    ..
                }
            ]
        ));
        assert!(matches!(
            unassigned.as_slice(),
            [ShelfMatch { instance: 4, .. }]
        ));
        assert_eq!(branch.last().map(|hit| hit.count), Some(1));
        assert_eq!(library.last().map(|hit| hit.count), Some(2));
        let mut plan = db.prepare(&format!("EXPLAIN QUERY PLAN {CHECK}"))?;
        assert!(
            plan.query_map(params![1, "A012", 1, true, 8], |row| row
                .get::<_, String>(3))?
                .any(|s| s.is_ok_and(
                    |line| line.contains("SEARCH items USING INDEX items_by_shelf_mark")
                ))
        );
        Ok(())
    }
}
