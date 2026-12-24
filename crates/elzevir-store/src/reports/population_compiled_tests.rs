// SPDX-License-Identifier: GPL-3.0-or-later
//! The questions of `population_tests`, asked of the compiled reports: the same version 1
//! blocks, over a fictional catalog larger than the old sample of 1,000 rows, against
//! statements written by hand from the tables.

use elzevir_app::reports::catalog::{Aggregation, ColumnAggregate, Field, InventorySource};
use elzevir_app::reports::compiler::{Access, Bound, Filled, Given, compile};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::studio::Definition;
use rusqlite::Connection;
use rusqlite::types::Value;

/// 1,200 Works and what surrounds them. Every kind of row has parents with none, one, and
/// several, and rows out of the order of their numbers.
fn catalog() -> (tempfile::TempDir, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::schema::open_writer(&dir.path().join("population.db")).unwrap();
    super::run::lend(&db).unwrap();
    db.execute_batch(
        "CREATE TEMP TABLE n AS
            WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<1200)
            SELECT i FROM seq;
         INSERT INTO branches (id, name) VALUES (1, 'East'), (2, 'West');
         INSERT INTO circulation_policies (id, name) VALUES (1, 'Regular');
         INSERT INTO terms (id, vocabulary, code, label) VALUES
            (901, 1, 'qaa', 'One'), (902, 1, 'qab', 'Two'), (903, 1, '=xx', 'Bad code'),
            (911, 2, 'xaa', 'First role'), (912, 2, 'xbb', 'Second role'),
            (921, 6, 'xth', 'Thesaurus');
         INSERT INTO hubs (id, title) SELECT i, 'Hub ' || i FROM n;
         INSERT INTO works (id, title, hub_id)
            SELECT i * 2, 'Work ' || i, CASE WHEN i % 3 THEN 1 + i * 7 % 900 END FROM n;
         INSERT INTO instances (id, work_id, title)
            SELECT 5000 - i * 2 - k.j, i * 2, 'Instance' FROM n, (SELECT 0 AS j UNION SELECT 1) k
            WHERE i % 4 > k.j;
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id, withdrawn)
            SELECT t.id * 3 + k.j, t.id, 1 + k.j % 2, 1, 1, (t.id + k.j) % 5 % 3
            FROM instances t, (SELECT 0 AS j UNION SELECT 1 UNION SELECT 2) k
            WHERE t.id % 4 > k.j;
         INSERT INTO agents (id, kind, heading) SELECT i, 1 + i % 3, 'Name ' || (i / 3) FROM n;
         INSERT INTO contributions (work_id, position, agent_id, role, is_primary)
            SELECT i * 2, k.j * 4, 1 + (i * 13 + k.j / 2) % 700,
                   CASE (i + k.j) % 3 WHEN 0 THEN NULL WHEN 1 THEN 911 ELSE 912 END, k.j = 1
            FROM n, (SELECT 0 AS j UNION SELECT 1 UNION SELECT 2) k WHERE i % 5 > k.j;
         INSERT INTO subjects (id, kind, heading, thesaurus, uncontrolled)
            SELECT i, 1 + i % 2, 'Subject ' || i, CASE WHEN i % 4 = 0 THEN 921 END, i % 4 = 1
            FROM n;
         INSERT INTO work_subjects (work_id, position, subject_id)
            SELECT i * 2, 1 + k.j * 3, 1 + (i * 11 + k.j / 2) % 800
            FROM n, (SELECT 0 AS j UNION SELECT 1 UNION SELECT 2) k WHERE i % 4 >= k.j;
         INSERT INTO work_languages (work_id, position, language)
            SELECT i * 2, i % 3 + k.j, 901 + (i + k.j) % 3 FROM n, (SELECT 0 AS j UNION SELECT 1) k
            WHERE i % 3 >= k.j;
         INSERT INTO work_relations (work_id, position, kind, related_work_id)
            SELECT i * 2, k.j * 5, CASE WHEN i % 6 THEN i % 6 ELSE 200 END, 2 + i * 34 % 2400
            FROM n, (SELECT 0 AS j UNION SELECT 1) k;
         INSERT INTO instance_identifiers (instance_id, position, kind, value)
            SELECT t.id, 1 + k.j, CASE WHEN (t.id + k.j) % 8 THEN (t.id + k.j) % 8 ELSE 255 END, 'x'
            FROM instances t, (SELECT 0 AS j UNION SELECT 1) k WHERE t.id % 3 >= k.j;",
    )
    .unwrap();
    (dir, db)
}

fn rows(db: &Connection, sql: &str, values: Vec<Value>) -> Vec<Vec<Value>> {
    let mut read = db.prepare(sql).unwrap();
    let width = read.column_count();
    read.query_map(rusqlite::params_from_iter(values), |row| {
        (0..width).map(|at| row.get(at)).collect()
    })
    .unwrap()
    .collect::<rusqlite::Result<_>>()
    .unwrap()
}

/// The blocks an operator saved, opened and compiled as the Studio does now.
fn compiled(db: &Connection, blocks: &Definition, asked: i64) -> Vec<Vec<Value>> {
    let report = open(&serde_json::to_string(blocks).unwrap()).unwrap();
    let answers = vec![vec![Given::Number(asked)]; report.questions().count()];
    let filled = Filled {
        report: &report,
        answers: &answers,
        today: jiff::civil::date(2026, 3, 15),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let access = Access {
        branches: &[],
        permissions: &std::collections::BTreeSet::new(),
        funds: &[],
    };
    let query = compile(filled, access).unwrap();
    let read = |statement: &elzevir_app::reports::compiler::Statement| {
        let values = (statement.values.iter()).map(|value| match value {
            Bound::Integer(number) => Value::Integer(*number),
            Bound::Text(text) => Value::Text(text.clone()),
        });
        rows(db, &statement.sql, values.collect())
    };
    let mut lines = read(&query.lines(0, u64::MAX));
    for line in &mut lines {
        line.truncate(query.width());
    }
    let total = i64::try_from(lines.len()).unwrap();
    assert_eq!(read(query.total()), [[Value::Integer(total)]]);
    lines
}

/// Runs each pair of blocks and statement by hand, `?1` being the number asked.
fn agree(cases: &[(&str, i64, &str)], least: usize) {
    let (_dir, db) = catalog();
    for (blocks, asked, by_hand) in cases {
        let expected = rows(&db, &by_hand.replace("?1", &asked.to_string()), Vec::new());
        assert!(expected.len() >= least, "{} {blocks}", expected.len());
        let written = Definition::try_from_sql(blocks).unwrap();
        assert_eq!(compiled(&db, &written, *asked), expected, "{blocks}");
    }
}

#[test]
fn every_population_is_whole_and_counts_each_level_once() {
    agree(
        &[
            (
                "SELECT hub_id,has_works FROM hubs_v1 ORDER BY hub_id",
                0,
                "SELECT h.id, count(w.id)>0 FROM hubs h
                 LEFT JOIN works w ON w.hub_id=h.id GROUP BY h.id ORDER BY h.id",
            ),
            (
                "SELECT hub_id,work_count,instance_count,item_count,withdrawn_count,has_items
                 FROM hub_holdings_v1 ORDER BY hub_id",
                0,
                "SELECT h.id, count(DISTINCT w.id), count(DISTINCT n.id), count(i.id),
                        count(CASE WHEN i.withdrawn<>0 THEN 1 END), count(i.id)>0 FROM hubs h
                 LEFT JOIN works w ON w.hub_id=h.id LEFT JOIN instances n ON n.work_id=w.id
                 LEFT JOIN items i ON i.instance_id=n.id GROUP BY h.id ORDER BY h.id",
            ),
            (
                "SELECT work_id,hub_id,has_items FROM works_v1 ORDER BY work_id",
                0,
                "SELECT w.id, w.hub_id, count(i.id)>0 FROM works w
                 LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id
                 GROUP BY w.id ORDER BY w.id",
            ),
            (
                "SELECT work_id,hub_id,instance_count,item_count,withdrawn_count,has_items
                 FROM work_holdings_v1 ORDER BY work_id",
                0,
                "SELECT w.id, w.hub_id, count(DISTINCT n.id), count(i.id),
                        count(CASE WHEN i.withdrawn<>0 THEN 1 END), count(i.id)>0 FROM works w
                 LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id
                 GROUP BY w.id ORDER BY w.id",
            ),
            (
                "SELECT instance_id,work_id,hub_id,has_items FROM instances_v1 ORDER BY instance_id",
                0,
                "SELECT n.id, n.work_id, w.hub_id, count(i.id)>0 FROM instances n
                 JOIN works w ON w.id=n.work_id LEFT JOIN items i ON i.instance_id=n.id
                 GROUP BY n.id ORDER BY n.id",
            ),
            (
                "SELECT instance_id,work_id,hub_id,item_count,withdrawn_count,has_items
                 FROM instance_holdings_v1 ORDER BY instance_id",
                0,
                "SELECT n.id, n.work_id, w.hub_id, count(i.id),
                        count(CASE WHEN i.withdrawn<>0 THEN 1 END), count(i.id)>0 FROM instances n
                 JOIN works w ON w.id=n.work_id LEFT JOIN items i ON i.instance_id=n.id
                 GROUP BY n.id ORDER BY n.id",
            ),
            (
                "SELECT agent_id,agent_kind,has_contributions FROM agents_v1 ORDER BY agent_id",
                0,
                "SELECT a.id, a.kind, count(c.work_id)>0 FROM agents a
                 LEFT JOIN contributions c ON c.agent_id=a.id GROUP BY a.id ORDER BY a.id",
            ),
            (
                "SELECT subject_id,subject_kind,thesaurus_id,is_uncontrolled,has_assignments
                 FROM subjects_v1 ORDER BY subject_id",
                0,
                "SELECT s.id, s.kind, t.label, s.uncontrolled, count(a.work_id)>0 FROM subjects s
                 LEFT JOIN terms t ON t.id=s.thesaurus LEFT JOIN work_subjects a ON a.subject_id=s.id
                 GROUP BY s.id ORDER BY s.id",
            ),
        ],
        1_100,
    );
}

#[test]
fn every_list_keeps_its_entries_in_the_order_of_the_record() {
    agree(
        &[
            (
                "SELECT work_id,contribution_position,agent_id,role_id,is_primary
                 FROM contributions_v1 ORDER BY work_id,contribution_position",
                0,
                "SELECT c.work_id, c.position, c.agent_id, t.label, c.is_primary
                 FROM contributions c LEFT JOIN terms t ON t.id=c.role
                 ORDER BY c.work_id, c.position",
            ),
            (
                "SELECT work_id,subject_position,subject_id,is_uncontrolled
                 FROM work_subjects_v1 ORDER BY work_id,subject_position",
                0,
                "SELECT a.work_id, a.position, a.subject_id, s.uncontrolled
                 FROM work_subjects a JOIN subjects s ON s.id=a.subject_id
                 ORDER BY a.work_id, a.position",
            ),
            (
                "SELECT work_id,language_position,language_code,is_first
                 FROM work_languages_v1 ORDER BY work_id,language_position",
                0,
                "SELECT l.work_id, l.position, CASE WHEN t.code<>'=xx' THEN t.code END,
                        l.position=(SELECT min(position) FROM work_languages WHERE work_id=l.work_id)
                 FROM work_languages l JOIN terms t ON t.id=l.language
                 ORDER BY l.work_id, l.position",
            ),
            (
                "SELECT work_id,relation_position,relation_kind,related_work_id,related_has_items
                 FROM work_relations_v1 ORDER BY work_id,relation_position",
                0,
                "SELECT r.work_id, r.position, r.kind, r.related_work_id,
                        r.related_work_id IN (SELECT n.work_id FROM instances n
                                              JOIN items i ON i.instance_id=n.id)
                 FROM work_relations r ORDER BY r.work_id, r.position",
            ),
            (
                "SELECT instance_id,identifier_position,work_id,identifier_kind,is_first
                 FROM instance_identifiers_v1 ORDER BY instance_id,identifier_position",
                0,
                "SELECT d.instance_id, d.position, n.work_id, d.kind, d.position=1
                 FROM instance_identifiers d JOIN instances n ON n.id=d.instance_id
                 ORDER BY d.instance_id, d.position",
            ),
        ],
        1_700,
    );
}

#[test]
fn a_filter_reads_past_the_first_thousand_rows() {
    agree(
        &[
            (
                "SELECT work_id FROM work_holdings_v1 WHERE withdrawn_count > :value ORDER BY work_id",
                1,
                "SELECT n.work_id FROM instances n JOIN items i ON i.instance_id=n.id
                 WHERE i.withdrawn<>0 GROUP BY n.work_id HAVING count(*)>?1 ORDER BY n.work_id",
            ),
            (
                "SELECT instance_id FROM instances_v1 WHERE has_items=:value ORDER BY instance_id",
                0,
                "SELECT id FROM instances WHERE id NOT IN (SELECT instance_id FROM items) ORDER BY id",
            ),
            (
                "SELECT agent_id FROM contributions_v1 WHERE is_primary=:value
                 ORDER BY work_id,contribution_position",
                1,
                "SELECT agent_id FROM contributions WHERE is_primary=?1 ORDER BY work_id, position",
            ),
            (
                "SELECT related_work_id FROM work_relations_v1 WHERE relation_kind=:value
                 ORDER BY work_id,relation_position",
                2,
                "SELECT related_work_id FROM work_relations WHERE kind=?1 ORDER BY work_id, position",
            ),
            (
                "SELECT work_id,is_first FROM instance_identifiers_v1 WHERE identifier_kind=:value
                 ORDER BY instance_id,identifier_position",
                2,
                "SELECT n.work_id, d.position=1 FROM instance_identifiers d
                 JOIN instances n ON n.id=d.instance_id WHERE d.kind=?1
                 ORDER BY d.instance_id, d.position",
            ),
            (
                "SELECT subject_id FROM subjects_v1
                 WHERE thesaurus_id IS NULL AND has_assignments=:value ORDER BY subject_id",
                0,
                "SELECT id FROM subjects WHERE thesaurus IS NULL
                 AND id NOT IN (SELECT subject_id FROM work_subjects) ORDER BY id",
            ),
            (
                "SELECT work_id,instance_count,item_count FROM work_holdings_v1
                 WHERE has_any_subject(work_id,7,30,120)
                   AND has_instance_with_identifier_kind(work_id,:value) ORDER BY work_id",
                1,
                "SELECT w.id, count(DISTINCT n.id), count(i.id) FROM works w
                 JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id
                 WHERE w.id IN (SELECT work_id FROM work_subjects WHERE subject_id IN (7,30,120))
                   AND w.id IN (SELECT n.work_id FROM instance_identifiers d
                                JOIN instances n ON n.id=d.instance_id WHERE d.kind=?1)
                 GROUP BY w.id ORDER BY w.id",
            ),
        ],
        1,
    );
}

#[test]
fn the_totals_are_those_of_the_whole_collection() {
    use ColumnAggregate::{Distinct, Present, Sum};
    use Field::{
        AgentId, HasItems, InstanceCount, ItemCount, LanguageCode, RelatedWorkId, RelationKind,
        RoleId, SubjectId, WithdrawnCount, WorkCount, WorkId,
    };
    let (_dir, db) = catalog();
    let same = |source, groups: &[Field], measures: &[(ColumnAggregate, Field)], by_hand: &str| {
        let blocks = Definition {
            version: source as u8,
            count: Some(Aggregation::ByColumn(
                measures.iter().map(|(measure, _)| *measure).collect(),
            )),
            group_by: groups.to_vec(),
            columns: measures.iter().map(|(_, field)| *field).collect(),
            filter: None,
        };
        let expected = rows(&db, by_hand, Vec::new());
        assert!(!expected.is_empty());
        assert_eq!(compiled(&db, &blocks, 0), expected, "{by_hand}");
    };
    same(
        InventorySource::WorkHoldings,
        &[HasItems],
        &[
            (Present, WorkId),
            (Sum, InstanceCount),
            (Sum, ItemCount),
            (Sum, WithdrawnCount),
        ],
        "SELECT has, count(*), sum(instances), sum(items), sum(withdrawn) FROM (
            SELECT count(DISTINCT n.id) AS instances, count(i.id) AS items,
                   count(CASE WHEN i.withdrawn<>0 THEN 1 END) AS withdrawn, count(i.id)>0 AS has
            FROM works w LEFT JOIN instances n ON n.work_id=w.id
            LEFT JOIN items i ON i.instance_id=n.id GROUP BY w.id)
         GROUP BY has ORDER BY has",
    );
    same(
        InventorySource::HubHoldings,
        &[],
        &[
            (Sum, WorkCount),
            (Sum, InstanceCount),
            (Sum, ItemCount),
            (Sum, WithdrawnCount),
        ],
        "SELECT count(DISTINCT w.id), count(DISTINCT n.id), count(i.id),
                count(CASE WHEN i.withdrawn<>0 THEN 1 END)
         FROM works w LEFT JOIN instances n ON n.work_id=w.id
         LEFT JOIN items i ON i.instance_id=n.id WHERE w.hub_id IS NOT NULL",
    );
    same(
        InventorySource::Contributions,
        &[],
        &[
            (Distinct, WorkId),
            (Distinct, AgentId),
            (Present, AgentId),
            (Distinct, RoleId),
        ],
        "SELECT count(DISTINCT work_id), count(DISTINCT agent_id), count(*), count(DISTINCT role)
         FROM contributions",
    );
    same(
        InventorySource::WorkSubjects,
        &[SubjectId],
        &[(Present, WorkId), (Distinct, WorkId)],
        "SELECT subject_id, count(*), count(DISTINCT work_id) FROM work_subjects
         GROUP BY subject_id ORDER BY subject_id",
    );
    same(
        InventorySource::WorkLanguages,
        &[LanguageCode],
        &[(Present, WorkId), (Distinct, WorkId)],
        "SELECT CASE WHEN t.code<>'=xx' THEN t.code END AS code, count(*),
                count(DISTINCT l.work_id)
         FROM work_languages l JOIN terms t ON t.id=l.language GROUP BY code ORDER BY code",
    );
    same(
        InventorySource::WorkRelations,
        &[RelationKind],
        &[
            (Present, WorkId),
            (Distinct, WorkId),
            (Distinct, RelatedWorkId),
        ],
        "SELECT kind, count(*), count(DISTINCT work_id), count(DISTINCT related_work_id)
         FROM work_relations GROUP BY kind ORDER BY kind",
    );
}
