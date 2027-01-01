// SPDX-License-Identifier: GPL-3.0-or-later
//! The headings Works use that no authority record names
//! (docs/specs/catalog/authority-merge.md, items 51 to 55).

use elzevir_app::authority_unlink::LinkedAuthority;
use elzevir_app::authority_unrecorded::{ROWS_PER_PAGE, UnrecordedCount, UnrecordedHeading};
use elzevir_domain::catalog::{AgentId, SubjectId};
use rusqlite::{Connection, params};

/// The records, and the used headings of both classes without one.
const COUNT: &str = "SELECT
    (SELECT count(*) FROM authority_nodes),
    (SELECT count(*) FROM agents a
     WHERE EXISTS (SELECT 1 FROM authority_uses c WHERE c.agent_id = a.id)
       AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id))
    + (SELECT count(*) FROM subjects s
       WHERE s.uncontrolled = 0
         AND EXISTS (SELECT 1 FROM work_subjects w WHERE w.subject_id = s.id)
         AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id))";

/// One page: class (0 agent, 1 subject), id, kind, heading, vocabulary, Works. The most used
/// first, since recording one of them settles the most records.
const PAGE: &str =
    "SELECT 0 AS class, a.id, a.kind, a.heading, NULL, count(DISTINCT c.work_id) AS works
     FROM authority_uses c JOIN agents a ON a.id = c.agent_id
     WHERE NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.agent_id = a.id)
     GROUP BY a.id
     UNION ALL
     SELECT 1, s.id, s.kind, s.heading, t.code, count(DISTINCT w.work_id)
     FROM work_subjects w JOIN subjects s ON s.id = w.subject_id
     LEFT JOIN terms t ON t.id = s.thesaurus
     WHERE s.uncontrolled = 0
       AND NOT EXISTS (SELECT 1 FROM authority_nodes n WHERE n.subject_id = s.id)
     GROUP BY s.id
     ORDER BY 6 DESC, 4 COLLATE NOCASE, 1, 2
     LIMIT ?1 OFFSET ?2";

/// How many records the library has and how many used headings have none (item 50).
pub(crate) fn count(connection: &Connection) -> Result<UnrecordedCount, rusqlite::Error> {
    connection.prepare_cached(COUNT)?.query_row([], |row| {
        let records: i64 = row.get(0)?;
        let headings: i64 = row.get(1)?;
        let number = |count: i64| u64::try_from(count).unwrap_or_default();
        Ok(UnrecordedCount {
            records: number(records),
            headings: if records == 0 { 0 } else { number(headings) },
        })
    })
}

/// The headings of page `page`, from 1 (item 51).
pub(crate) fn page(
    connection: &Connection,
    page: usize,
) -> Result<Vec<UnrecordedHeading>, rusqlite::Error> {
    let start = page.saturating_sub(1).saturating_mul(ROWS_PER_PAGE);
    let number = |count: usize| i64::try_from(count).unwrap_or(i64::MAX);
    let mut statement = connection.prepare_cached(PAGE)?;
    let rows = statement.query_map(params![number(ROWS_PER_PAGE), number(start)], |row| {
        let subject: bool = row.get(0)?;
        let id: i64 = row.get(1)?;
        let works: i64 = row.get(5)?;
        Ok(UnrecordedHeading {
            authority: if subject {
                LinkedAuthority::Subject(SubjectId(id))
            } else {
                LinkedAuthority::Agent(AgentId(id))
            },
            kind: row.get(2)?,
            heading: row.get(3)?,
            source: row.get(4)?,
            works: u64::try_from(works).unwrap_or_default(),
        })
    })?;
    rows.collect()
}
