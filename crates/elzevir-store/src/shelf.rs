// SPDX-License-Identifier: GPL-3.0-or-later
//! Advisory shelf checks on one read snapshot.

use elzevir_app::call_number::{
    ClassEntry, Neighbors, ShelfItem, ShelfKind, ShelfMatch, ShelfPlace, ShelfProbe, ShelfQuery,
};
use elzevir_domain::catalog::{InstanceId, ItemId};
use rusqlite::{Connection, OptionalExtension as _, params};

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

/// Whether another book has the number of `probe`, for the writer: it stops at the first one,
/// so a number of thousands of books does not hold the desk.
pub(crate) fn taken(
    c: &Connection,
    instance: InstanceId,
    probe: &ShelfProbe,
) -> rusqlite::Result<bool> {
    c.prepare_cached(
        "SELECT EXISTS (
             SELECT 1 FROM items
             WHERE withdrawn = 0 AND call_number IS NOT NULL
               AND upper(trim(call_number)) = upper(trim(?2))
               AND instance_id <> ?1
               AND (?3 IS NULL OR home_branch = ?3)
               AND (NOT ?4 OR collection_id IS ?5))",
    )?
    .query_row(
        params![
            instance.0,
            probe.number,
            probe.branch,
            probe.within_collection,
            probe.collection
        ],
        |row| row.get(0),
    )
}

/// Every call number of an area. The order is a rule of the domain, not of the database,
/// so the area is read whole and ordered in memory: nothing is stored, so nothing can be
/// out of date (docs/specs/catalog/call-number.md, section 22).
const SHELF: &str = "
SELECT id, call_number FROM items
WHERE withdrawn = 0 AND call_number IS NOT NULL
  AND id IS NOT ?1
  AND (?2 IS NULL OR home_branch = ?2)
  AND (NOT ?3 OR collection_id IS ?4)";

/// The neighbors of the call number of `query`, on one read snapshot.
pub(crate) fn place(c: &Connection, query: &ShelfQuery) -> rusqlite::Result<ShelfPlace> {
    let Some(mut neighbors) = Neighbors::of(&query.area.number, query.scheme) else {
        return Ok(ShelfPlace::Unknown);
    };
    let snapshot = c.unchecked_transaction()?;
    let mut shelf = snapshot.prepare_cached(SHELF)?;
    let mut rows = shelf.query(params![
        query.item.map(|item| item.0),
        query.area.branch,
        query.area.within_collection,
        query.area.collection
    ])?;
    while let Some(row) = rows.next()? {
        neighbors.offer(ItemId(row.get(0)?), row.get_ref(1)?.as_str()?);
    }
    let (before, after, unread) = neighbors.found();
    Ok(ShelfPlace::Between {
        before: shelf_item(&snapshot, before)?,
        after: shelf_item(&snapshot, after)?,
        unread,
    })
}

/// The call numbers of the Works that share the primary agent, this Work included.
const AUTHOR: &str = "
WITH current AS (SELECT work_id FROM instances WHERE id = ?1), works AS (
    SELECT b.work_id FROM current
    JOIN contributions a ON a.work_id = current.work_id AND a.is_primary = 1
    JOIN contributions b ON b.agent_id = a.agent_id AND b.is_primary = 1
)
SELECT i.call_number FROM items i JOIN instances n ON n.id = i.instance_id
WHERE n.work_id IN (SELECT work_id FROM works)
  AND i.withdrawn = 0 AND i.call_number IS NOT NULL
  AND (?2 IS NULL OR i.home_branch = ?2)
  AND (NOT ?3 OR i.collection_id IS ?4)
ORDER BY i.id";

pub(crate) fn author_numbers(
    c: &Connection,
    instance: InstanceId,
    area: &ShelfProbe,
) -> rusqlite::Result<Vec<String>> {
    c.prepare_cached(AUTHOR)?
        .query_map(
            params![
                instance.0,
                area.branch,
                area.within_collection,
                area.collection
            ],
            |row| row.get(0),
        )?
        .collect()
}

/// The books of a class with the entry and the language they file by. The domain reads the
/// class in each number again: `instr` only narrows the area.
const CLASS: &str = "
SELECT DISTINCT i.call_number, (
        SELECT g.heading FROM contributions b JOIN agents g ON g.id = b.agent_id
        WHERE b.work_id = n.work_id AND b.is_primary = 1 ORDER BY b.position LIMIT 1
    ), n.title, (
        SELECT t.code FROM work_languages l JOIN terms t ON t.id = l.language
        WHERE l.work_id = n.work_id ORDER BY l.position LIMIT 1
    )
FROM items i JOIN instances n ON n.id = i.instance_id
WHERE i.withdrawn = 0 AND instr(i.call_number, ?5) > 0
  AND n.work_id IS NOT (SELECT work_id FROM instances WHERE id = ?1)
  AND (?2 IS NULL OR i.home_branch = ?2)
  AND (NOT ?3 OR i.collection_id IS ?4)";

pub(crate) fn class_entries(
    c: &Connection,
    instance: InstanceId,
    area: &ShelfProbe,
    class: &str,
) -> rusqlite::Result<Vec<ClassEntry>> {
    c.prepare_cached(CLASS)?
        .query_map(
            params![
                instance.0,
                area.branch,
                area.within_collection,
                area.collection,
                class
            ],
            |row| {
                Ok(ClassEntry {
                    number: row.get(0)?,
                    heading: row.get(1)?,
                    title: row.get(2)?,
                    language: row.get(3)?,
                })
            },
        )?
        .collect()
}

fn shelf_item(c: &Connection, item: Option<ItemId>) -> rusqlite::Result<Option<ShelfItem>> {
    let Some(item) = item else {
        return Ok(None);
    };
    c.query_row(
        "SELECT i.instance_id, i.call_number, n.title
         FROM items i JOIN instances n ON n.id = i.instance_id WHERE i.id = ?1",
        [item.0],
        |row| {
            Ok(ShelfItem {
                item,
                instance: InstanceId(row.get(0)?),
                number: row.get(1)?,
                title: row.get(2)?,
            })
        },
    )
    .optional()
}

#[cfg(test)]
mod tests {
    use elzevir_domain::shelf_order::ShelfScheme;

    use super::*;

    #[test]
    fn neighbors_stay_in_the_area_and_leave_out_the_item_and_the_withdrawn() -> rusqlite::Result<()>
    {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,call_number,home_branch,
                collection_id,withdrawn);
            CREATE TABLE instances(id INTEGER PRIMARY KEY, title);
            INSERT INTO instances VALUES (1,'A'),(2,'B'),(3,'C');
            INSERT INTO items VALUES (1,1,'100 A1',1,NULL,0),(2,2,'100 B1',1,8,0),
                (3,3,'100 C1',2,NULL,0),(4,1,'100 B9',1,NULL,1),(5,2,NULL,1,NULL,0),
                (6,3,'sem 9',1,NULL,0),(7,3,'100 B4',1,NULL,0);",
        )?;
        let numbers = |branch, within_collection, item| {
            let query = ShelfQuery {
                area: ShelfProbe {
                    number: "100 B5".into(),
                    branch,
                    within_collection,
                    collection: None,
                },
                scheme: ShelfScheme::Dewey,
                item,
            };
            place(&db, &query).map(|place| match place {
                ShelfPlace::Between {
                    before,
                    after,
                    unread,
                } => {
                    let text = |item: Option<ShelfItem>| {
                        item.map(|item| {
                            format!("{} {} {}", item.instance.0, item.number, item.title)
                        })
                    };
                    (text(before), text(after), unread)
                }
                ShelfPlace::Unknown => (None, None, u64::MAX),
            })
        };
        let some = |text: &str| Some(text.to_owned());
        assert_eq!(
            numbers(None, false, None)?,
            (some("3 100 B4 C"), some("3 100 C1 C"), 1)
        );
        assert_eq!(
            numbers(Some(1), false, None)?,
            (some("3 100 B4 C"), None, 1)
        );
        // The Item being edited is not its own neighbor.
        let edited = Some(ItemId(7));
        assert_eq!(
            numbers(Some(1), false, edited)?,
            (some("2 100 B1 B"), None, 1)
        );
        assert_eq!(
            numbers(Some(1), true, edited)?,
            (some("1 100 A1 A"), None, 1)
        );
        assert_eq!(numbers(Some(9), false, None)?, (None, None, 0));
        Ok(())
    }

    #[test]
    fn the_numbers_of_the_main_author_come_from_the_area() -> rusqlite::Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,call_number,home_branch,
                collection_id,withdrawn);
            CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
            CREATE TABLE contributions(work_id,agent_id,is_primary);
            INSERT INTO instances VALUES (1,1),(2,2),(3,3),(4,1);
            INSERT INTO contributions VALUES (1,7,1),(2,7,1),(3,7,0),(3,8,1);
            INSERT INTO items VALUES (1,1,'own',1,NULL,0),(2,2,'other work',1,8,0),
                (3,3,'as editor',1,NULL,0),(4,4,'edition',2,NULL,0),(5,2,'gone',1,NULL,1),
                (6,2,NULL,1,NULL,0);",
        )?;
        let numbers = |branch, within_collection, collection| {
            let area = ShelfProbe {
                number: String::new(),
                branch,
                within_collection,
                collection,
            };
            author_numbers(&db, InstanceId(1), &area)
        };
        assert_eq!(
            numbers(None, false, None)?,
            ["own", "other work", "edition"]
        );
        assert_eq!(numbers(Some(1), false, None)?, ["own", "other work"]);
        assert_eq!(numbers(Some(1), true, Some(8))?, ["other work"]);
        assert!(
            author_numbers(
                &db,
                InstanceId(9),
                &ShelfProbe {
                    number: String::new(),
                    branch: None,
                    within_collection: false,
                    collection: None,
                }
            )?
            .is_empty()
        );
        Ok(())
    }

    #[test]
    fn the_books_of_a_class_come_with_what_they_file_by() -> rusqlite::Result<()> {
        let db = Connection::open_in_memory()?;
        db.execute_batch(
            "CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,call_number,home_branch,
                collection_id,withdrawn);
            CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id, title);
            CREATE TABLE contributions(work_id,position,agent_id,is_primary);
            CREATE TABLE agents(id INTEGER PRIMARY KEY, heading);
            CREATE TABLE work_languages(work_id,position,language);
            CREATE TABLE terms(id INTEGER PRIMARY KEY, code);
            INSERT INTO instances VALUES (1,1,'Own'),(2,2,'Bola'),(3,3,'O barco'),(4,1,'Own');
            INSERT INTO agents VALUES (7,'Silva, Ana'),(8,'Editor');
            INSERT INTO contributions VALUES (1,0,7,1),(2,0,8,0),(2,1,7,1),(3,0,8,0);
            INSERT INTO terms VALUES (1,'por'),(2,'eng');
            INSERT INTO work_languages VALUES (3,1,2),(3,0,1);
            INSERT INTO items VALUES (1,1,'QA76 .S5',1,NULL,0),(2,2,'QA76 .S6',1,8,0),
                (3,2,'QA76 .S6',1,NULL,0),(4,3,'QA76 .B3',2,NULL,0),(5,4,'QA76 .S7',1,NULL,0),
                (6,3,'QA76 .B4',1,NULL,1),(7,3,'QA9 .B4',1,NULL,0),(8,3,NULL,1,NULL,0);",
        )?;
        let books = |branch| {
            let area = ShelfProbe {
                number: String::new(),
                branch,
                within_collection: false,
                collection: None,
            };
            class_entries(&db, InstanceId(1), &area, "QA76")
        };
        let bola = ClassEntry {
            number: "QA76 .S6".into(),
            heading: Some("Silva, Ana".into()),
            title: "Bola".into(),
            language: None,
        };
        assert_eq!(books(Some(1))?, [bola]);
        let all = books(None)?;
        assert_eq!(all.len(), 2);
        assert!(all.contains(&ClassEntry {
            number: "QA76 .B3".into(),
            heading: None,
            title: "O barco".into(),
            language: Some("por".into()),
        }));
        Ok(())
    }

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
