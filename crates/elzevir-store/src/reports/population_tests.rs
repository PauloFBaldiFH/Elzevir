// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::reports::catalog::InventorySource;
use elzevir_app::reports::studio::{Cell, Definition};
use rusqlite::Connection;

use super::studio;

#[test]
fn works_and_instances_preserve_empty_entities_and_match_the_catalog() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE hubs(id INTEGER PRIMARY KEY);
         INSERT INTO hubs VALUES (10),(23);
         CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, withdrawn);
         INSERT INTO works VALUES (5,NULL), (7,10), (9,NULL);
         INSERT INTO instances VALUES (10,5), (20,5), (30,5), (40,7);
         INSERT INTO items VALUES (1,10,0), (2,10,0), (3,20,1);",
    )
    .unwrap();

    let cases = [
        (InventorySource::Hubs,
         "SELECT h.id,count(w.id)>0 FROM hubs h LEFT JOIN works w ON w.hub_id=h.id GROUP BY h.id ORDER BY h.id",
         vec![23]),
        (InventorySource::Works,
         "SELECT w.id,w.hub_id,count(i.id)>0 FROM works w
          LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id GROUP BY w.id ORDER BY w.id",
         vec![7, 9]),
        (InventorySource::WorkHoldings,
         "SELECT w.id,w.hub_id,count(DISTINCT n.id),count(i.id),count(CASE WHEN i.withdrawn<>0 THEN 1 END),count(i.id)>0
          FROM works w LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id GROUP BY w.id ORDER BY w.id",
         vec![7, 9]),
        (InventorySource::InstanceHoldings,
         "SELECT n.id,n.work_id,w.hub_id,
          (SELECT count(*) FROM items WHERE instance_id=n.id),
          (SELECT count(*) FROM items WHERE instance_id=n.id AND withdrawn<>0),
          EXISTS(SELECT 1 FROM items WHERE instance_id=n.id)
          FROM instances n JOIN works w ON w.id=n.work_id ORDER BY n.id",
         vec![30, 40]),
        (InventorySource::Instances,
         "SELECT n.id,n.work_id,w.hub_id,count(i.id)>0 FROM instances n JOIN works w ON n.work_id=w.id
          LEFT JOIN items i ON i.instance_id=n.id GROUP BY n.id ORDER BY n.id",
         vec![30, 40]),
    ];
    for (source, reference, expected) in cases {
        let blocks = Definition {
            count: None,
            group_by: Vec::new(),
            version: source as u8,
            columns: source.fields().to_vec(),
            filter: None,
        };
        let sql = blocks.sql().unwrap();
        let rows = studio::sample_after(&db, source, None).unwrap();
        let projected = studio::preview(&rows, &sql, 0).unwrap();
        let mut stmt = db.prepare(reference).unwrap();
        let truth = stmt
            .query_map([], |row| {
                (0..source.fields().len())
                    .map(|i| row.get::<_, Option<i64>>(i).map(|v| v.map(Cell::Integer)))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        drop(stmt);
        assert_eq!(projected.rows, truth);
        let sql = format!(
            "SELECT {key} FROM {name} WHERE {flag}=:value ORDER BY {key}",
            flag = source.count_dimension().name(),
            key = source.key_sql(),
            name = source.name()
        );
        let filter = Definition::try_from_sql(&sql).unwrap();
        let expected = expected
            .into_iter()
            .map(|i| vec![Some(Cell::Integer(i))])
            .collect::<Vec<_>>();
        assert_eq!(studio::preview(&rows, &sql, 0).unwrap().rows, expected);
        let mut exported = Vec::new();
        studio::visit_snapshot(&mut db, &filter, 0, &mut |page, _| {
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(exported, expected);
        assert!(studio::preview(&rows, &sql, 2).unwrap().rows.is_empty());
    }
}

#[test]
fn population_sources_reject_foreign_fields_and_joins() {
    for denied in [
        "SELECT work_count FROM hubs_v1",
        "SELECT work_count FROM work_holdings_v1",
        "SELECT work_id FROM hub_holdings_v1",
        "SELECT instance_id FROM hub_holdings_v1",
        "SELECT item_id FROM hub_holdings_v1",
        "SELECT hub_id FROM hub_holdings_v1, works_v1",
        "SELECT item_count FROM instances_v1",
        "SELECT instance_count FROM instance_holdings_v1",
        "SELECT item_id FROM instance_holdings_v1",
        "SELECT withdrawn FROM instance_holdings_v1",
        "SELECT work_id FROM instance_holdings_v1 WHERE has_instance_with_identifier_kind(work_id,1)",
        "SELECT instance_count FROM works_v1",
        "SELECT item_id FROM work_holdings_v1",
        "SELECT instance_id FROM work_holdings_v1",
        "SELECT withdrawn FROM work_holdings_v1",
        "SELECT item_count FROM work_holdings_v1, inventory_v1",
        "SELECT work_id FROM hubs_v1",
        "SELECT has_works FROM works_v1",
        "SELECT item_id FROM works_v1",
        "SELECT withdrawn FROM instances_v1",
        "SELECT instance_id FROM works_v1",
        "SELECT has_items FROM inventory_v2",
        "SELECT work_id FROM works_v1,instances_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

fn holdings_fixture() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,withdrawn);
         CREATE TABLE instance_identifiers(instance_id,position,kind);
         CREATE TABLE work_subjects(work_id,subject_id);
         INSERT INTO works VALUES(5,NULL),(9,1),(11,1),(12,NULL);
         INSERT INTO instances VALUES(1,5),(2,5),(3,5),(4,9),(5,11);
         INSERT INTO items VALUES(1,1,0),(2,1,1),(3,2,2),(4,4,1);
         INSERT INTO instance_identifiers VALUES(1,0,1),(1,1,1),(2,0,6);
         INSERT INTO work_subjects VALUES(5,7),(5,7),(9,7);",
    )
    .unwrap();
    db
}

#[test]
fn instance_holdings_keep_counts_and_identifiers_on_the_same_instance() {
    let mut db = holdings_fixture();
    let sql = "SELECT instance_id,work_id,item_count,withdrawn_count FROM instance_holdings_v1
        WHERE has_any_subject(work_id,7) AND has_any_identifier_kind(instance_id,:value) ORDER BY instance_id";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 14);
    let plan = studio::query_plan(sql).unwrap();
    // Instance 1 has two ISBNs. Its sibling has a DOI and a withdrawn Item.
    for (kind, expected) in [(1, [1, 5, 2, 1]), (6, [2, 5, 1, 1])] {
        let selected = [expected.map(|n| Some(Cell::Integer(n))).to_vec()];
        let sample = plan.sample(&db, None, kind).unwrap();
        assert_eq!(
            studio::run_sample(sample, sql, kind, &plan).unwrap().rows,
            selected
        );
        studio::visit_snapshot(&mut db, &blocks, kind, &mut |page, last| {
            assert!(last);
            assert_eq!(page.rows, selected);
            Ok(())
        })
        .unwrap();
    }
    let rows = studio::sample_after(&db, InventorySource::InstanceHoldings, None).unwrap();
    let totals = studio::preview(
        &rows,
        "SELECT work_id,count(*),sum(item_count),sum(withdrawn_count)
         FROM instance_holdings_v1 GROUP BY work_id ORDER BY work_id",
        0,
    )
    .unwrap();
    let works = studio::sample_after(&db, InventorySource::WorkHoldings, None).unwrap();
    let reference = studio::preview(
        &works,
        "SELECT work_id,instance_count,item_count,withdrawn_count
         FROM work_holdings_v1 WHERE instance_count>0 ORDER BY work_id",
        0,
    )
    .unwrap();
    assert_eq!(totals.rows.len(), 3);
    assert_eq!(totals.rows, reference.rows);
}

#[test]
fn work_holdings_count_all_descendants_once_even_when_one_edition_matches() {
    let mut db = holdings_fixture();
    let sql="SELECT work_id,instance_count,item_count,withdrawn_count,has_items FROM work_holdings_v1
        WHERE has_any_subject(work_id,7) AND has_instance_with_identifier_kind(work_id,:value) ORDER BY work_id";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 13);
    let plan = studio::query_plan(sql).unwrap();
    let sample = plan.sample(&db, None, 1).unwrap();
    let row = |values: &[i64]| {
        values
            .iter()
            .map(|&n| Some(Cell::Integer(n)))
            .collect::<Vec<_>>()
    };
    let selected = [row(&[5, 3, 3, 2, 1])];
    assert_eq!(
        studio::run_sample(sample, sql, 1, &plan).unwrap().rows,
        selected
    );
    studio::visit_snapshot(&mut db, &blocks, 1, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, selected);
        Ok(())
    })
    .unwrap();
    let rows = studio::sample_after(&db, InventorySource::WorkHoldings, None).unwrap();
    let totals = studio::preview(
        &rows,
        "SELECT has_items,count(*),sum(instance_count),sum(item_count),sum(withdrawn_count)
         FROM work_holdings_v1 GROUP BY has_items ORDER BY has_items",
        0,
    )
    .unwrap();
    assert_eq!(totals.rows, [row(&[0, 2, 1, 0, 0]), row(&[1, 2, 4, 4, 3])]);
    let sql =
        "SELECT work_id FROM work_holdings_v1 WHERE withdrawn_count > :value ORDER BY work_id";
    assert_eq!(studio::preview(&rows, sql, 1).unwrap().rows, [row(&[5])]);
}

#[test]
fn population_export_crosses_an_empty_sample_using_its_own_row_key() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
        CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
        CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, withdrawn);
        CREATE INDEX instances_by_work ON instances(work_id);
        CREATE INDEX items_by_instance ON items(instance_id);
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1121)
        INSERT INTO works SELECT n*2,NULL FROM seq;
        INSERT INTO instances SELECT id*10,id FROM works;
        INSERT INTO items SELECT id,id,0 FROM instances WHERE work_id<=2000;
        CREATE TABLE hubs(id INTEGER PRIMARY KEY);
        INSERT INTO hubs SELECT id FROM works;
        UPDATE works SET hub_id=id WHERE id<=2000;
        CREATE INDEX works_by_hub ON works(hub_id);
        CREATE TABLE agents(id INTEGER PRIMARY KEY, kind INTEGER);
        CREATE TABLE contributions(agent_id INTEGER);
        CREATE INDEX contributions_by_agent ON contributions(agent_id);
        INSERT INTO agents SELECT id,1 FROM works;
        INSERT INTO contributions SELECT id FROM agents WHERE id<=2000;
        CREATE TABLE subjects(id INTEGER PRIMARY KEY, kind, thesaurus, uncontrolled);
        CREATE TABLE work_subjects(subject_id INTEGER);
        CREATE INDEX work_subjects_by_subject ON work_subjects(subject_id);
        INSERT INTO subjects SELECT id,1,NULL,0 FROM works;
        INSERT INTO work_subjects SELECT id FROM subjects WHERE id<=2000;",
    )
    .unwrap();
    for (name, key, column, flag, expected) in [
        (
            "hub_holdings_v1",
            "hub_id",
            "work_count",
            "has_items",
            Some(Cell::Integer(0)),
        ),
        (
            "hubs_v1",
            "hub_id",
            "has_works",
            "has_works",
            Some(Cell::Integer(0)),
        ),
        (
            "work_holdings_v1",
            "work_id",
            "instance_count",
            "item_count",
            Some(Cell::Integer(1)),
        ),
        ("works_v1", "work_id", "hub_id", "has_items", None),
        (
            "instance_holdings_v1",
            "instance_id",
            "withdrawn_count",
            "item_count",
            Some(Cell::Integer(0)),
        ),
        ("instances_v1", "instance_id", "hub_id", "has_items", None),
        (
            "subjects_v1",
            "subject_id",
            "thesaurus_id",
            "has_assignments",
            None,
        ),
        (
            "agents_v1",
            "agent_id",
            "agent_kind",
            "has_contributions",
            Some(Cell::Integer(1)),
        ),
    ] {
        let blocks = Definition::try_from_sql(&format!(
            "SELECT {column} FROM {name} WHERE {flag}=:value ORDER BY {key}"
        ))
        .unwrap();
        let mut pages = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
            assert_eq!(page.columns, [column]);
            assert!(page.rows.iter().all(|r| r.first() == Some(&expected)));
            pages.push((page.rows.len(), last));
            Ok(())
        })
        .unwrap();
        assert_eq!(pages, [(0, false), (100, false), (21, true)]);
    }
}

#[test]
fn agent_counts_and_role_counts_use_the_contribution_grain() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE contributions(work_id,position,agent_id,role,is_primary,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
        CREATE TABLE work_subjects(work_id, subject_id);
        CREATE TABLE instances(id,work_id);
        CREATE TABLE items(id,instance_id);
        INSERT INTO contributions VALUES (17,0,5,70,1),(17,4,5,90,0),(19,0,5,NULL,0);
        INSERT INTO work_subjects VALUES (17,1),(17,2),(17,3);
        INSERT INTO instances VALUES (1,17);
        INSERT INTO items VALUES (1,1),(2,1);").unwrap();
    let rows = studio::sample_after(&db, InventorySource::Contributions, None).unwrap();
    let result = studio::preview(&rows,
        "SELECT count(DISTINCT work_id),count(DISTINCT agent_id),count(*),count(DISTINCT role_id) FROM contributions_v1 WHERE work_id=:value",17).unwrap();
    let cell = |n| Some(Cell::Integer(n));
    let reference = db.query_row("SELECT (SELECT count(*) FROM (SELECT work_id FROM contributions WHERE work_id=17 GROUP BY work_id)),
        (SELECT count(*) FROM (SELECT agent_id FROM contributions WHERE work_id=17 GROUP BY agent_id)),
        (SELECT count(position) FROM contributions WHERE work_id=17),
        (SELECT count(*) FROM (SELECT role FROM contributions WHERE work_id=17 GROUP BY role))",[],
        |r| Ok([r.get::<_,i64>(0)?,r.get(1)?,r.get(2)?,r.get(3)?])).unwrap();
    assert_eq!(reference, [1, 1, 2, 2]);
    assert_eq!(result.rows, [reference.map(cell).to_vec()]);
    let sql = "SELECT role_id, agent_id FROM contributions_v1 WHERE work_id=:value ORDER BY work_id ASC, contribution_position ASC";
    let blocks = Definition::try_from_sql(sql).unwrap();
    for (id, expected) in [
        (17, vec![vec![cell(70), cell(5)], vec![cell(90), cell(5)]]),
        (19, vec![vec![None, cell(5)]]),
        (20, vec![]),
    ] {
        assert_eq!(studio::preview(&rows, sql, id).unwrap().rows, expected);
        assert_eq!(
            studio::block_page(&rows, blocks.clone(), id)
                .unwrap()
                .0
                .rows,
            expected
        );
    }
    assert!(
        Definition::try_from_sql("SELECT agent_id FROM contributions_v1 ORDER BY work_id").is_err()
    );
    for denied in [
        "SELECT role_id FROM works_v1",
        "SELECT item_id FROM contributions_v1",
        "SELECT role_term FROM contributions_v1",
        "SELECT agent_id FROM contributions_v1, works_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn contribution_cursor_resumes_inside_one_work_and_crosses_to_the_next() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE contributions(work_id,position,agent_id,role,is_primary,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1102)
        INSERT INTO contributions SELECT 7,n*2,61,NULL,n>1000 FROM seq;
        INSERT INTO contributions VALUES (9,0,61,NULL,1);").unwrap();
    for columns in [
        "agent_id",
        "contribution_position,agent_id",
        "agent_id,work_id",
        "contribution_position,work_id",
    ] {
        let blocks = Definition::try_from_sql(&format!(
            "SELECT {columns} FROM contributions_v1 WHERE is_primary=:value ORDER BY work_id,contribution_position")).unwrap();
        let mut pages = Vec::new();
        let mut exported = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 1, &mut |page, last| {
            assert_eq!(page.columns, columns.split(',').collect::<Vec<_>>());
            pages.push((page.rows.len(), last));
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(pages, [(0, false), (100, false), (3, true)]);
        for (i, row) in exported.iter().enumerate() {
            let (work, position) = if i == 102 {
                (9, 0)
            } else {
                (7, 2002 + 2 * i64::try_from(i).unwrap())
            };
            let expected = columns
                .split(',')
                .map(|field| {
                    Some(Cell::Integer(match field {
                        "work_id" => work,
                        "contribution_position" => position,
                        _ => 61,
                    }))
                })
                .collect::<Vec<_>>();
            assert_eq!(row, &expected);
        }
    }
}

#[test]
fn agents_remain_distinct_across_roles_and_works_and_include_unused_agents() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE agents(id INTEGER PRIMARY KEY, kind INTEGER, heading TEXT);
         CREATE TABLE contributions(work_id INTEGER, position INTEGER, agent_id INTEGER);
         CREATE INDEX contributions_by_agent ON contributions(agent_id);
         INSERT INTO agents VALUES (4,1,'Same name'), (9,1,'Same name'), (12,2,'Society');
         INSERT INTO contributions VALUES (17,0,4), (17,1,4), (20,0,4), (20,1,12);",
    )
    .unwrap();
    let sql = "SELECT agent_id, agent_kind, has_contributions FROM agents_v1 ORDER BY agent_id";
    let blocks = Definition::try_from_sql(sql).unwrap();
    let source = InventorySource::for_version(blocks.version).unwrap();
    let rows = studio::sample_after(&db, source, None).unwrap();
    let truth = db
        .prepare(
            "SELECT a.id, a.kind, count(c.work_id)>0 FROM agents a
         LEFT JOIN contributions c ON c.agent_id=a.id GROUP BY a.id ORDER BY a.id",
        )
        .unwrap()
        .query_map([], |r| Ok([r.get(0)?, r.get(1)?, r.get(2)?]))
        .unwrap()
        .collect::<rusqlite::Result<Vec<[i64; 3]>>>()
        .unwrap();
    assert_eq!(truth, [[4, 1, 1], [9, 1, 0], [12, 2, 1]]);
    let expected: Vec<_> = truth
        .into_iter()
        .map(|row| row.map(|v| Some(Cell::Integer(v))).to_vec())
        .collect();
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, expected);
    let mut exported = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, _| {
        exported.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(exported, expected);
    for denied in [
        "SELECT heading FROM agents_v1",
        "SELECT role_id FROM agents_v1",
        "SELECT agent_kind FROM contributions_v1",
        "SELECT agent_id FROM agents",
        "SELECT agent_id FROM agents_v1, contributions_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn subjects_include_unused_ids_and_count_repeated_assignments_once() {
    let sql = "SELECT subject_id, subject_kind, thesaurus_id, is_uncontrolled, has_assignments
        FROM subjects_v1 ORDER BY subject_id";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 9);
    let source = InventorySource::for_version(blocks.version).unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE subjects(id INTEGER PRIMARY KEY, kind, heading, thesaurus, uncontrolled);
         CREATE TABLE work_subjects(work_id, position, subject_id);
         INSERT INTO subjects VALUES (4,2,'East',7,0),(9,1,'Travel',NULL,0),(12,1,'Travel',NULL,1);
         INSERT INTO work_subjects VALUES (17,0,4),(17,1,4),(20,0,4),(20,1,12);",
    )
    .unwrap();
    let rows = studio::sample_after(&db, source, None).unwrap();
    let reference = db
        .prepare(
            "SELECT s.id,s.kind,s.thesaurus,s.uncontrolled,count(w.work_id)>0
         FROM subjects s LEFT JOIN work_subjects w ON w.subject_id=s.id
         GROUP BY s.id ORDER BY s.id",
        )
        .unwrap()
        .query_map([], |row| {
            (0..5)
                .map(|i| row.get::<_, Option<i64>>(i).map(|v| v.map(Cell::Integer)))
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(reference.len(), 3);
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, reference);
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, reference);
        Ok(())
    })
    .unwrap();
    let unused = "SELECT subject_id FROM subjects_v1
        WHERE thesaurus_id IS NULL AND has_assignments=:value ORDER BY subject_id";
    assert_eq!(
        studio::preview(&rows, unused, 0).unwrap().rows,
        [vec![Some(Cell::Integer(9))]]
    );
    for denied in [
        "SELECT heading FROM subjects_v1",
        "SELECT work_id FROM subjects_v1",
        "SELECT subject_kind FROM work_subjects_v1",
        "SELECT subject_id FROM subjects",
        "SELECT subject_id FROM subjects_v1,work_subjects_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn subject_detail_keeps_repeated_assignments_and_optional_vocabularies() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE subjects(id INTEGER PRIMARY KEY, thesaurus, uncontrolled);
         CREATE TABLE work_subjects(work_id,position,subject_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO subjects VALUES (15,9,0),(18,NULL,1),(20,NULL,0);
         INSERT INTO work_subjects VALUES (6,0,15),(6,2,15),(6,7,18),(8,0,15),(8,1,20);",
    ).unwrap();
    let rows = studio::sample_after(&db, InventorySource::WorkSubjects, None).unwrap();
    let aggregate = studio::preview(&rows,
        "SELECT subject_id,count(*),count(DISTINCT work_id) FROM work_subjects_v1 GROUP BY subject_id ORDER BY subject_id",0).unwrap();
    let cell = |n| Some(Cell::Integer(n));
    assert_eq!(
        aggregate.rows,
        [[15, 3, 2], [18, 1, 1], [20, 1, 1]].map(|r| r.map(cell).to_vec())
    );
    let sql = "SELECT thesaurus_id,is_uncontrolled FROM work_subjects_v1 ORDER BY work_id,subject_position";
    let blocks = Definition::try_from_sql(sql).unwrap();
    let reference = db.prepare(
        "SELECT s.thesaurus,s.uncontrolled FROM subjects s JOIN work_subjects w ON w.subject_id=s.id
         ORDER BY w.work_id,w.position"
    ).unwrap().query_map([], |r| Ok(vec![r.get::<_,Option<i64>>(0)?.map(Cell::Integer),cell(r.get(1)?)]))
        .unwrap().collect::<rusqlite::Result<Vec<_>>>().unwrap();
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, reference);
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, reference);
        Ok(())
    })
    .unwrap();
    for denied in [
        "SELECT heading FROM work_subjects_v1",
        "SELECT subject_id FROM works_v1",
        "SELECT agent_id FROM work_subjects_v1",
        "SELECT work_id FROM work_subjects_v1,works_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn languages_keep_positions_and_group_valid_codes_without_repeating_works() {
    let sql = "SELECT work_id,language_position,language_id,language_code,is_first
        FROM work_languages_v1 ORDER BY work_id,language_position";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 10);
    let source = InventorySource::for_version(blocks.version).unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary,code);
         CREATE TABLE work_languages(work_id,position,language,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO terms VALUES (3,1,'por'),(4,1,'eng'),(5,1,'=xx'),(6,2,'aut'),(7,1,zeroblob(100000));
         INSERT INTO work_languages VALUES (7,0,3),(7,1,3),(7,2,4),(9,5,3),(9,7,5),(9,9,6),(9,11,7);"
    ).unwrap();
    let rows = studio::sample_after(&db, source, None).unwrap();
    let n = |i| Some(Cell::Integer(i));
    let code = |s: &str| Some(Cell::Text(s.into()));
    let expected = [
        vec![n(7), n(0), n(3), code("por"), n(1)],
        vec![n(7), n(1), n(3), code("por"), n(0)],
        vec![n(7), n(2), n(4), code("eng"), n(0)],
        vec![n(9), n(5), n(3), code("por"), n(1)],
        vec![n(9), n(7), n(5), None, n(0)],
        vec![n(9), n(9), n(6), None, n(0)],
        vec![n(9), n(11), n(7), None, n(0)],
    ];
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, expected);
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, expected);
        Ok(())
    })
    .unwrap();
    let totals = studio::preview(
        &rows,
        "SELECT language_code,count(*),count(DISTINCT work_id) FROM work_languages_v1
         GROUP BY language_code ORDER BY language_code",
        0,
    )
    .unwrap();
    assert_eq!(
        totals.rows,
        [
            vec![None, n(3), n(1)],
            vec![code("eng"), n(1), n(1)],
            vec![code("por"), n(3), n(2)]
        ]
    );
    let filtered = studio::preview(
        &rows,
        "SELECT language_code,count(*) FROM work_languages_v1 WHERE work_id=:value
         GROUP BY language_code ORDER BY language_code",
        7,
    )
    .unwrap();
    assert_eq!(
        filtered.rows,
        [vec![code("eng"), n(1)], vec![code("por"), n(2)]]
    );
    let first = studio::preview(
        &rows,
        "SELECT language_code,sum(is_first) FROM work_languages_v1
         WHERE language_code IS NOT NULL GROUP BY language_code ORDER BY language_code",
        0,
    )
    .unwrap();
    assert_eq!(
        first.rows,
        [vec![code("eng"), n(0)], vec![code("por"), n(2)]]
    );
    for denied in [
        "SELECT code FROM terms",
        "SELECT language_code FROM works_v1",
        "SELECT language_id FROM work_languages_v1, works_v1",
        "SELECT sum(language_code) FROM work_languages_v1",
        "SELECT AVG(coalesce(language_code,0)) FROM work_languages_v1",
        "SELECT language_code*2 FROM work_languages_v1",
        "SELECT language_code FROM work_languages_v1 WHERE language_code IS 0",
        "SELECT work_id FROM work_languages_v1 WHERE language_code BETWEEN 1 AND 3",
        "SELECT work_id FROM work_languages_v1 WHERE language_code=:value ORDER BY work_id,language_position",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
        assert!(Definition::try_from_sql(denied).is_err(), "{denied}");
    }
}

#[test]
fn language_export_keeps_the_first_position_when_the_first_sample_does_not_match() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary,code);
         CREATE TABLE work_languages(work_id,position,language,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO terms VALUES (3,1,'por'),(4,1,'eng');
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1101)
         INSERT INTO work_languages SELECT 7,n*2,3+(n>1000) FROM seq;
         INSERT INTO work_languages VALUES (9,0,4);"
    ).unwrap();
    let blocks = Definition::try_from_sql(
        "SELECT language_code,is_first FROM work_languages_v1
        WHERE language_id=:value AND language_code IS NOT NULL ORDER BY work_id,language_position",
    )
    .unwrap();
    let mut pages = Vec::new();
    let mut entries = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 4, &mut |page, last| {
        assert_eq!(page.columns, ["language_code", "is_first"]);
        pages.push((page.rows.len(), last));
        entries.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(pages, [(0, false), (100, false), (2, true)]);
    let entry = |first| vec![Some(Cell::Text("eng".into())), Some(Cell::Integer(first))];
    assert_eq!(entries[..101], vec![entry(0); 101]);
    assert_eq!(entries[101], entry(1));
}

#[test]
fn subject_detail_resumes_inside_a_work_after_an_empty_sample() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE subjects(id INTEGER PRIMARY KEY, thesaurus, uncontrolled);
         CREATE TABLE work_subjects(work_id,position,subject_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO subjects VALUES(1,12,0),(2,NULL,1),(3,NULL,1);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1101)
         INSERT INTO work_subjects SELECT 7,n*2,1+(n>1000) FROM seq;
         INSERT INTO work_subjects VALUES (9,0,3);"
    ).unwrap();
    let blocks = Definition::try_from_sql("SELECT subject_id FROM work_subjects_v1 WHERE is_uncontrolled=:value ORDER BY work_id,subject_position").unwrap();
    let mut counts = Vec::new();
    let mut subjects = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 1, &mut |page, last| {
        assert_eq!(page.columns, ["subject_id"]);
        counts.push((page.rows.len(), last));
        subjects.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(counts, [(0, false), (100, false), (2, true)]);
    assert_eq!(subjects[..101], vec![vec![Some(Cell::Integer(2))]; 101]);
    assert_eq!(subjects[101], [Some(Cell::Integer(3))]);
}

#[test]
fn work_relationships_keep_direction_positions_and_target_item_presence() {
    let sql = "SELECT work_id,relation_position,relation_kind,related_work_id,relation_property,related_has_items
        FROM work_relations_v1 ORDER BY work_id,relation_position";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 11);
    let source = InventorySource::for_version(blocks.version).unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE work_relations(work_id,position,kind,related_work_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,withdrawn);
         INSERT INTO instances VALUES (1,20),(2,20),(3,30),(4,40);
         INSERT INTO items VALUES (1,1,0),(2,1,1),(3,2,0),(4,4,1);
         INSERT INTO work_relations VALUES (10,2,1,20),(10,9,1,20),(10,12,2,30),(20,0,3,10),
           (30,1,4,40),(40,1,5,10),(50,0,257,10);"
    ).unwrap();
    let rows = studio::sample_after(&db, source, None).unwrap();
    let n = |i| Some(Cell::Integer(i));
    let text = |s: &str| Some(Cell::Text(s.into()));
    let expected = [
        vec![n(10), n(2), n(1), n(20), text("translationOf"), n(1)],
        vec![n(10), n(9), n(1), n(20), text("translationOf"), n(1)],
        vec![n(10), n(12), n(2), n(30), text("derivativeOf"), n(0)],
        vec![n(20), n(0), n(3), n(10), text("partOf"), n(0)],
        vec![n(30), n(1), n(4), n(40), text("supplementTo"), n(1)],
        vec![n(40), n(1), n(5), n(10), text("continues"), n(0)],
        vec![n(50), n(0), n(257), n(10), None, n(0)],
    ];
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, expected);
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, expected);
        Ok(())
    })
    .unwrap();
    let totals = studio::preview(
        &rows,
        "SELECT relation_property,count(*),count(DISTINCT work_id),count(DISTINCT related_work_id)
         FROM work_relations_v1 WHERE relation_kind=:value GROUP BY relation_property",
        1,
    )
    .unwrap();
    assert_eq!(totals.rows, [vec![text("translationOf"), n(2), n(1), n(1)]]);
    for denied in [
        "SELECT sum(relation_property) FROM work_relations_v1",
        "SELECT work_id FROM work_relations_v1 WHERE relation_property=:value",
        "SELECT title FROM work_relations_v1",
        "SELECT related_work_id FROM works_v1",
        "SELECT work_id FROM work_relations_v1,works_v1",
        "SELECT work_id FROM work_relations_v1 WHERE has_any_role(work_id,1)",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn relationship_export_pages_with_hidden_keys_after_an_empty_sample() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE work_relations(work_id,position,kind,related_work_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(instance_id);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1101)
         INSERT INTO work_relations SELECT 1,n*2,1+(n>1000),n+10 FROM seq;
         INSERT INTO work_relations VALUES (2,0,2,1);"
    ).unwrap();
    let blocks = Definition::try_from_sql(
        "SELECT related_work_id FROM work_relations_v1 WHERE relation_kind=:value
         ORDER BY work_id,relation_position",
    )
    .unwrap();
    let mut pages = Vec::new();
    let mut actual = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 2, &mut |page, last| {
        assert_eq!(page.columns, ["related_work_id"]);
        pages.push((page.rows.len(), last));
        actual.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(pages, [(0, false), (100, false), (2, true)]);
    let reference = db
        .prepare(
            "SELECT related_work_id FROM work_relations WHERE kind=2 ORDER BY work_id,position",
        )
        .unwrap()
        .query_map([], |row| Ok(vec![Some(Cell::Integer(row.get(0)?))]))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(actual, reference);
}

#[test]
fn instance_identifiers_count_entries_and_distinct_parents_without_values() {
    let sql =
        "SELECT instance_id,identifier_position,work_id,identifier_kind,identifier_class,is_first
        FROM instance_identifiers_v1 ORDER BY instance_id,identifier_position";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 12);
    let source = InventorySource::for_version(blocks.version).unwrap();
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id);
         CREATE TABLE instance_identifiers(instance_id,position,kind,value,qualifier,
            PRIMARY KEY(instance_id,position)) WITHOUT ROWID;
         INSERT INTO instances VALUES (10,7),(11,7),(20,3),(30,9);
         INSERT INTO items VALUES (1,10),(2,10),(3,30);
         INSERT INTO instance_identifiers VALUES (10,2,1,'duplicate','note'),(10,7,1,'duplicate',NULL),
            (11,3,1,'other',NULL),(20,0,2,'',NULL),(20,2,3,'',NULL),(20,3,4,'',NULL),
            (20,4,5,'',NULL),(20,5,6,'',NULL),(20,6,7,'',NULL),(20,7,255,'unknown',NULL);",
    )
    .unwrap();
    let rows = studio::sample_after(&db, source, None).unwrap();
    let n = |i| Some(Cell::Integer(i));
    let text = |s: &str| Some(Cell::Text(s.into()));
    let expected = [
        vec![n(10), n(2), n(7), n(1), text("Isbn"), n(1)],
        vec![n(10), n(7), n(7), n(1), text("Isbn"), n(0)],
        vec![n(11), n(3), n(7), n(1), text("Isbn"), n(1)],
        vec![n(20), n(0), n(3), n(2), text("Issn"), n(1)],
        vec![n(20), n(2), n(3), n(3), text("Lccn"), n(0)],
        vec![n(20), n(3), n(3), n(4), text("Ean"), n(0)],
        vec![n(20), n(4), n(3), n(5), text("Local"), n(0)],
        vec![n(20), n(5), n(3), n(6), text("Doi"), n(0)],
        vec![n(20), n(6), n(3), n(7), text("Ismn"), n(0)],
        vec![n(20), n(7), n(3), n(255), None, n(0)],
    ];
    assert_eq!(studio::preview(&rows, sql, 0).unwrap().rows, expected);
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert!(last);
        assert_eq!(page.rows, expected);
        Ok(())
    })
    .unwrap();
    let totals = studio::preview(
        &rows,
        "SELECT identifier_class,count(*),count(DISTINCT instance_id),count(DISTINCT work_id)
         FROM instance_identifiers_v1 WHERE identifier_kind=:value GROUP BY identifier_class",
        1,
    )
    .unwrap();
    assert_eq!(totals.rows, [vec![text("Isbn"), n(3), n(2), n(1)]]);
    for denied in [
        "SELECT value FROM instance_identifiers_v1",
        "SELECT qualifier FROM instance_identifiers_v1",
        "SELECT kind FROM instance_identifiers",
        "SELECT sum(identifier_class) FROM instance_identifiers_v1",
        "SELECT instance_id FROM instance_identifiers_v1 WHERE identifier_class=:value",
        "SELECT work_id FROM instance_identifiers_v1 WHERE has_any_agent(work_id,1)",
        "SELECT identifier_kind FROM instances_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn identifier_export_resumes_inside_an_instance_with_both_keys_hidden() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE instance_identifiers(instance_id,position,kind,PRIMARY KEY(instance_id,position)) WITHOUT ROWID;
         INSERT INTO instances VALUES (2,17),(5,1);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1101)
         INSERT INTO instance_identifiers SELECT 2,n*2,1+(n>1000) FROM seq;
         INSERT INTO instance_identifiers VALUES (5,0,2);"
    ).unwrap();
    let blocks = Definition::try_from_sql(
        "SELECT work_id,is_first FROM instance_identifiers_v1 WHERE identifier_kind=:value
         ORDER BY instance_id,identifier_position",
    )
    .unwrap();
    let mut pages = Vec::new();
    let mut actual = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 2, &mut |page, last| {
        assert_eq!(page.columns, ["work_id", "is_first"]);
        pages.push((page.rows.len(), last));
        actual.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    assert_eq!(pages, [(0, false), (100, false), (2, true)]);
    let reference = db
        .prepare(
            "SELECT i.work_id, d.position=(SELECT min(position) FROM instance_identifiers WHERE instance_id=i.id)
             FROM instances i JOIN instance_identifiers d ON i.id=d.instance_id
             WHERE d.kind=2 ORDER BY d.instance_id,d.position",
        )
        .unwrap()
        .query_map([], |row| Ok(vec![Some(Cell::Integer(row.get(0)?)), Some(Cell::Integer(row.get(1)?))]))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap();
    assert_eq!(actual, reference);
}

#[test]
fn hub_holdings_count_each_level_once_including_empty_parents() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE hubs(id INTEGER PRIMARY KEY);
         CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, withdrawn);
         INSERT INTO hubs VALUES (2),(4),(6);
         INSERT INTO works VALUES (1,2),(2,2),(3,2),(4,4),(5,NULL);
         INSERT INTO instances VALUES (10,1),(11,1),(12,2),(13,4),(14,5),(15,2);
         INSERT INTO items VALUES (1,10,0),(2,10,1),(3,12,1),(4,14,1),(5,15,0),(6,15,0);",
    )
    .unwrap();
    let sql = "SELECT hub_id,work_count,instance_count,item_count,withdrawn_count,has_items FROM hub_holdings_v1 ORDER BY hub_id";
    let blocks = Definition::try_from_sql(sql).unwrap();
    assert_eq!(blocks.version, 15);
    let mut rows = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, _| {
        rows.extend_from_slice(&page.rows);
        Ok(())
    })
    .unwrap();
    let row = |values: &[i64]| {
        values
            .iter()
            .map(|&n| Some(Cell::Integer(n)))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rows,
        [
            row(&[2, 3, 4, 5, 2, 1]),
            row(&[4, 1, 1, 0, 0, 0]),
            row(&[6, 0, 0, 0, 0, 0]),
        ]
    );
    let sample = studio::sample_after(&db, InventorySource::HubHoldings, None).unwrap();
    assert_eq!(studio::preview(&sample, sql, 0).unwrap().rows, rows);
    let totals = "SELECT SUM(work_count), SUM(instance_count), SUM(item_count), SUM(withdrawn_count) FROM hub_holdings_v1";
    let summary = Definition::try_from_sql(totals).unwrap();
    assert_eq!(
        studio::preview(&sample, &summary.sql().unwrap(), 0)
            .unwrap()
            .rows,
        [row(&[4, 5, 5, 2])]
    );
    let filter = "SELECT hub_id FROM hub_holdings_v1 WHERE work_count > :value ORDER BY hub_id";
    let filtered = Definition::try_from_sql(filter).unwrap();
    assert_eq!(
        studio::preview(&sample, &filtered.sql().unwrap(), 1)
            .unwrap()
            .rows,
        [row(&[2])]
    );
}
