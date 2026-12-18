// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::authority_search::AuthorityClass;
use elzevir_app::reports::catalog::{HeadingLookup, MembershipOperand};
use elzevir_app::reports::studio::{Cell, Definition};
use elzevir_domain::catalog::Vocabulary;
use rusqlite::Connection;

use super::studio;

#[test]
fn agent_picker_keeps_namesakes_and_subject_ids_separate() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE agents(id INTEGER PRIMARY KEY, heading TEXT NOT NULL, identity TEXT);
         CREATE INDEX agents_by_heading ON agents(heading COLLATE NOCASE);
         CREATE TABLE subjects(id INTEGER PRIMARY KEY, heading TEXT NOT NULL);
         INSERT INTO subjects VALUES (1,'Taylor County');
         WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<8)
         INSERT INTO agents SELECT i,'Taylor, Robin','private' FROM seq;
         INSERT INTO agents VALUES (9007199254740993,'Taylor, Robin','other');",
    )
    .unwrap();
    let search = |after| {
        studio::heading_choices(
            &db,
            AuthorityClass::Agent,
            HeadingLookup::Prefix {
                prefix: "taY".into(),
                after,
            },
        )
        .unwrap()
    };
    let first = search(None);
    assert!(first.more);
    assert_eq!(first.choices.len(), 8);
    assert_eq!(first.choices[7].id, "8");
    let next = search(Some(8));
    assert!(!next.more);
    assert_eq!(next.choices.len(), 1);
    assert_eq!(next.choices[0].id, "9007199254740993");
    let selected = |class| {
        studio::heading_choices(
            &db,
            class,
            HeadingLookup::Selected(MembershipOperand::parse("1, :value, 1").unwrap()),
        )
        .unwrap()
        .choices
    };
    let agents = selected(AuthorityClass::Agent);
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0].heading, "Taylor, Robin");
    assert_eq!(
        selected(AuthorityClass::Subject)[0].heading,
        "Taylor County"
    );
}

#[test]
fn subject_picker_pages_tied_headings_and_resolves_saved_ids() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE subjects(id INTEGER PRIMARY KEY, heading TEXT NOT NULL);
         CREATE INDEX subjects_by_heading ON subjects(heading COLLATE NOCASE);
         WITH RECURSIVE seq(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM seq WHERE i<9)
         INSERT INTO subjects SELECT i,'Art%_Theory' FROM seq;
         INSERT INTO subjects VALUES (10,'ArtXYZ'),(9007199254740993,'art%_Zoo');",
    )
    .unwrap();
    let search = |after| {
        studio::heading_choices(
            &db,
            AuthorityClass::Subject,
            HeadingLookup::Prefix {
                prefix: "art%_".into(),
                after,
            },
        )
        .unwrap()
    };
    let first = search(None);
    assert_eq!(first.choices.len(), 8);
    assert!(first.more);
    assert_eq!(first.choices[7].id, "8");
    let next = search(Some(8));
    assert!(!next.more);
    assert_eq!(next.choices.len(), 2);
    assert_eq!(next.choices[0].id, "9");
    assert_eq!(next.choices[1].id, "9007199254740993");
    assert!(search(Some(100)).choices.is_empty());
    let saved = studio::heading_choices(
        &db,
        AuthorityClass::Subject,
        HeadingLookup::Selected(
            MembershipOperand::parse(":value, 9007199254740993, 100, 9007199254740993").unwrap(),
        ),
    )
    .unwrap();
    assert_eq!(saved.choices.len(), 1);
    assert_eq!(saved.choices[0].heading, "art%_Zoo");
}

#[test]
fn language_choices_keep_local_ids_and_only_public_vocabulary_names() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary,code,label,UNIQUE(vocabulary,code));
         INSERT INTO terms VALUES (9007199254740993,1,'por','Private label'),(2,1,'eng','eng'),
             (3,2,'fre','Other vocabulary'),(4,1,'=xx','Invalid'),(5,1,'zzz','Unknown'),
             (6,1,zeroblob(100000),'Oversized'),(0,1,'ita','Invalid ID');",
    )
    .unwrap();
    let choices = studio::term_choices(&db, Vocabulary::Language).unwrap();
    let public = serde_json::to_value(&choices).unwrap();
    assert_eq!(
        public,
        serde_json::json!([
            {"id":"2","code":"eng","label":"English"},
            {"id":"9007199254740993","code":"por","label":"Portuguese"}
        ])
    );
    let sql = format!(
        "SELECT work_id FROM works_v1 WHERE has_any_language(work_id, {}) ORDER BY work_id",
        choices[1].id
    );
    assert!(
        Definition::try_from_sql(&sql)
            .unwrap()
            .sql()
            .unwrap()
            .contains("9007199254740993")
    );
}

#[test]
fn role_choices_only_show_current_public_relators() {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary,code,label,UNIQUE(vocabulary,code));
        INSERT INTO terms VALUES (9007199254740993,2,'trl','Local name'),(1,1,'aut','Wrong vocabulary'),
        (2,2,'aft','Deprecated'),(3,2,'local','Free term'),(4,2,'=xx','Invalid');").unwrap();
    let choices = studio::term_choices(&db, Vocabulary::Relator).unwrap();
    assert_eq!(
        serde_json::to_value(choices).unwrap(),
        serde_json::json!([
            {"id":"9007199254740993","code":"trl","label":"translator"}
        ])
    );
}

#[test]
fn matching_two_subjects_keeps_each_work_instance_and_item_once() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
         CREATE TABLE work_subjects(work_id,position,subject_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE INDEX by_subject ON work_subjects(subject_id);
         INSERT INTO works VALUES (1,NULL),(2,NULL),(3,NULL),(4,NULL);
         INSERT INTO instances VALUES (10,1),(11,1),(20,3);
         INSERT INTO items VALUES (100,10,1,1,0),(101,10,1,1,1),(102,20,2,2,0);
         INSERT INTO work_subjects VALUES (1,0,17),(1,1,23),(1,2,17),(1,3,99),(2,0,23),(3,0,99);",
    ).unwrap();
    for (source, key, table, work, expected) in [
        ("works_v1", "work_id", "works e", "e.id", vec![1, 2]),
        (
            "instances_v1",
            "instance_id",
            "instances e",
            "e.work_id",
            vec![10, 11],
        ),
        (
            "inventory_v2",
            "item_id",
            "items e JOIN instances n ON n.id=e.instance_id",
            "n.work_id",
            vec![100, 101],
        ),
    ] {
        let sql = format!(
            "SELECT {key} FROM {source} WHERE has_any_subject(work_id, :value, 23) ORDER BY {key}"
        );
        let plan = studio::query_plan(&sql).unwrap();
        let blocks = Definition::try_from_sql(&sql).unwrap();
        assert!(
            blocks
                .sql()
                .unwrap()
                .contains("has_any_subject(work_id, :value, 23)")
        );
        let reference: Vec<i64> = db.prepare(&format!("SELECT DISTINCT e.id FROM {table}
            JOIN work_subjects ws ON ws.work_id={work} WHERE ws.subject_id IN (17,23) ORDER BY e.id"))
            .unwrap().query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap();
        assert_eq!(reference, expected);
        let truth = reference
            .into_iter()
            .map(|id| vec![Some(Cell::Integer(id))])
            .collect::<Vec<_>>();
        let preview =
            studio::run_sample(plan.sample(&db, None, 17).unwrap(), &sql, 17, &plan).unwrap();
        assert_eq!(preview.rows, truth);
        let mut exported = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 17, &mut |page, _| {
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(exported, truth);
    }
    for (sql, expected) in [
        (
            "SELECT count(*) FROM works_v1 WHERE NOT has_any_subject(work_id,17,23)",
            2,
        ),
        (
            "SELECT count(*) FROM works_v1 WHERE has_any_subject(work_id,17) AND has_any_subject(work_id,23)",
            1,
        ),
        (
            "SELECT count(*) FROM works_v1 WHERE has_any_subject(work_id,1000)",
            0,
        ),
    ] {
        let plan = studio::query_plan(sql).unwrap();
        assert_eq!(
            studio::run_sample(plan.sample(&db, None, 0).unwrap(), sql, 0, &plan)
                .unwrap()
                .rows,
            [vec![Some(Cell::Integer(expected))]]
        );
    }
}

#[test]
fn subject_filter_crosses_an_empty_parent_sample() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
        CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
        CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id);
        CREATE TABLE work_subjects(work_id,subject_id);
        CREATE INDEX by_subject ON work_subjects(subject_id,work_id);
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1120)
        INSERT INTO works SELECT n,NULL FROM seq;
        INSERT INTO work_subjects SELECT id,4 FROM works WHERE id>1000;",
    )
    .unwrap();
    let blocks = Definition::try_from_sql(
        "SELECT hub_id FROM works_v1 WHERE has_any_subject(work_id,4) ORDER BY work_id",
    )
    .unwrap();
    let mut pages = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
        assert_eq!(page.columns, ["hub_id"]);
        pages.push((page.rows.len(), last));
        Ok(())
    })
    .unwrap();
    assert_eq!(pages, [(0, false), (100, false), (20, true)]);
}

#[test]
fn both_editors_refuse_unavailable_sources_and_invalid_subject_lists() {
    for (source, args, key) in [
        ("inventory_v1", "work_id,1", "item_id"),
        ("instances_v1", "instance_id,1", "instance_id"),
        (
            "contributions_v1",
            "work_id,1",
            "work_id,contribution_position",
        ),
        ("works_v1", "work_id", "work_id"),
        ("works_v1", "work_id,0", "work_id"),
        ("works_v1", "work_id,agent_id", "work_id"),
        ("works_v1", "work_id,1.5", "work_id"),
        ("works_v1", "work_id,:VALUE", "work_id"),
        ("works_v1", "hub_id,1", "work_id"),
        (
            "works_v1",
            "work_id,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17",
            "work_id",
        ),
    ] {
        let sql =
            format!("SELECT {key} FROM {source} WHERE has_any_subject({args}) ORDER BY {key}");
        assert!(!studio::accepts_sql(&sql), "{sql}");
        assert!(Definition::try_from_sql(&sql).is_err(), "{sql}");
    }
}

#[test]
fn agent_membership_preserves_parent_grain_and_keeps_subject_ids_separate() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
         CREATE TABLE contributions(work_id,position,agent_id,is_primary,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE TABLE work_subjects(work_id,position,subject_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO works VALUES (1,NULL),(2,NULL),(3,NULL),(4,NULL);
         INSERT INTO instances VALUES (11,1),(12,1),(13,2);
         INSERT INTO items VALUES (101,11,1,1,0),(102,12,1,1,2),(103,13,2,2,0);
         INSERT INTO contributions VALUES (1,0,7,1),(1,1,7,1),(1,2,8,0),(2,0,7,0),(2,1,9,1),(3,0,9,0);
         INSERT INTO work_subjects VALUES (1,0,7),(1,1,7),(3,0,7);",
    ).unwrap();
    for source in ["inventory_v1", "inventory_v2"] {
        let sql = format!("SELECT item_id FROM {source} WHERE withdrawn = :value ORDER BY item_id");
        let plan = studio::query_plan(&sql).unwrap();
        let preview =
            studio::run_sample(plan.sample(&db, None, 1).unwrap(), &sql, 1, &plan).unwrap();
        assert_eq!(preview.rows, [vec![Some(Cell::Integer(102))]]);
    }
    for (source, key, filter, ids) in [
        (
            "instances_v1",
            "instance_id",
            "has_any_primary_agent(work_id, :value) AND has_any_subject(work_id, 7)",
            vec![11, 12],
        ),
        (
            "works_v1",
            "work_id",
            "has_any_primary_agent(work_id, :value)",
            vec![1],
        ),
        (
            "inventory_v2",
            "item_id",
            "has_any_primary_agent(work_id, :value, 8) AND has_any_subject(work_id, 7)",
            vec![101, 102],
        ),
        (
            "works_v1",
            "work_id",
            "has_any_agent(work_id, :value) AND NOT (has_any_primary_agent(work_id, :value))",
            vec![2],
        ),
        (
            "works_v1",
            "work_id",
            "has_any_primary_agent(work_id, 8, 9)",
            vec![2],
        ),
        (
            "works_v1",
            "work_id",
            "has_any_agent(work_id, :value, 8)",
            vec![1, 2],
        ),
        (
            "inventory_v2",
            "item_id",
            "has_any_agent(work_id, :value, 8) AND has_any_subject(work_id, :value)",
            vec![101, 102],
        ),
        (
            "works_v1",
            "work_id",
            "NOT (has_any_agent(work_id, 7))",
            vec![3, 4],
        ),
        (
            "works_v1",
            "work_id",
            "has_any_subject(work_id, 7) AND NOT (has_any_agent(work_id, 7))",
            vec![3],
        ),
    ] {
        let sql = format!("SELECT {key} FROM {source} WHERE {filter} ORDER BY {key}");
        let blocks = Definition::try_from_sql(&sql).unwrap();
        let plan = studio::query_plan(&sql).unwrap();
        let preview =
            studio::run_sample(plan.sample(&db, None, 7).unwrap(), &sql, 7, &plan).unwrap();
        let expected: Vec<_> = ids
            .into_iter()
            .map(|id| vec![Some(Cell::Integer(id))])
            .collect();
        assert_eq!(preview.rows, expected, "{sql}");
        let mut exported = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 7, &mut |page, _| {
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(exported, expected, "{sql}");
    }
}

#[test]
fn instance_export_pages_by_instance_when_only_work_ids_are_visible() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id);
         CREATE TABLE contributions(work_id,position,agent_id,is_primary,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO works VALUES (7,NULL),(8,NULL);
         INSERT INTO contributions VALUES (7,0,31,1),(8,0,31,0),(8,1,31,0);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1120)
         INSERT INTO instances SELECT n,CASE WHEN n<=1000 THEN 7 ELSE 8 END FROM seq;",
    ).unwrap();
    let blocks = Definition::try_from_sql(
        "SELECT work_id FROM instances_v1 WHERE has_any_agent(work_id, :value)
         AND NOT (has_any_primary_agent(work_id, :value)) ORDER BY instance_id",
    )
    .unwrap();
    let mut pages = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 31, &mut |page, last| {
        assert_eq!(page.columns, ["work_id"]);
        assert!(
            page.rows
                .iter()
                .all(|row| row.as_slice() == [Some(Cell::Integer(8))])
        );
        pages.push((page.rows.len(), last));
        Ok(())
    })
    .unwrap();
    assert_eq!(pages, [(0, false), (100, false), (20, true)]);
}

#[test]
fn language_membership_matches_distinct_parents_at_each_grain() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
         CREATE TABLE terms(id INTEGER PRIMARY KEY, vocabulary, code);
         CREATE TABLE work_languages(work_id,position,language,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE TABLE work_subjects(work_id,subject_id);
         INSERT INTO works VALUES (1,NULL),(2,NULL),(3,NULL),(4,NULL),(5,NULL);
         INSERT INTO instances VALUES (10,1),(11,1),(20,3),(30,4);
         INSERT INTO items VALUES (100,10,1,1,0),(101,10,1,1,1),(102,20,2,2,0);
         INSERT INTO terms VALUES (7,1,'por'),(8,1,'eng'),(9,2,'aut'),(10,1,'=xx');
         INSERT INTO work_languages VALUES (1,0,7),(1,1,7),(1,2,8),(2,0,8),(3,0,9),(5,0,10);
         INSERT INTO work_subjects VALUES (2,7),(3,7);",
    ).unwrap();
    check_parent_keys(
        &mut db,
        "has_any_language(work_id, :value, 8, 8)",
        "work_languages",
        "l.language IN (7,8)",
    );
    for (filter, count) in [
        (
            "has_any_language(work_id,7) AND has_any_language(work_id,8)",
            1,
        ),
        (
            "has_any_language(work_id,7) AND has_any_subject(work_id,7)",
            0,
        ),
        ("has_any_language(work_id,9,99)", 0),
        ("has_any_language(work_id,10)", 1),
        ("NOT (has_any_language(work_id,7,8))", 3),
    ] {
        let sql = format!("SELECT count(*) FROM works_v1 WHERE {filter}");
        let plan = studio::query_plan(&sql).unwrap();
        let result =
            studio::run_sample(plan.sample(&db, None, 0).unwrap(), &sql, 0, &plan).unwrap();
        assert_eq!(result.rows, [vec![Some(Cell::Integer(count))]], "{filter}");
    }
}

#[test]
fn related_work_filter_keeps_distinct_parents_and_only_direct_outgoing_links() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
         CREATE TABLE work_relations(work_id,position,kind,related_work_id,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         CREATE INDEX work_relations_by_related ON work_relations(related_work_id);
         CREATE TABLE work_subjects(work_id,subject_id);
         INSERT INTO works VALUES (1,5),(2,NULL),(3,5),(7,5),(8,NULL);
         INSERT INTO instances VALUES (10,1),(11,1),(20,3),(30,7);
         INSERT INTO items VALUES (100,10,1,1,0),(101,10,1,1,1),(102,20,2,2,0);
         INSERT INTO work_relations VALUES (1,0,1,7),(1,1,1,7),(1,2,3,8),(2,0,257,8),(3,0,1,1);
         INSERT INTO work_subjects VALUES (2,7),(3,7);",
    ).unwrap();
    check_parent_keys(
        &mut db,
        "has_any_relation_kind(work_id, :value, 3, 257, 3)",
        "work_relations",
        "l.kind IN (7,3,257)",
    );
    check_parent_keys(
        &mut db,
        "has_any_related_work(work_id, :value, 8, 8)",
        "work_relations",
        "l.related_work_id IN (7,8)",
    );
    check_parent_keys(
        &mut db,
        "has_work_relation(work_id, :value, 1) OR has_work_relation(work_id, 8, 257)",
        "work_relations",
        "(l.related_work_id=7 AND l.kind=1) OR (l.related_work_id=8 AND l.kind=257)",
    );
    for (filter, count) in [
        (
            "has_any_related_work(work_id,7) AND has_any_related_work(work_id,8)",
            1,
        ),
        (
            "has_any_related_work(work_id,7) AND has_any_subject(work_id,7)",
            0,
        ),
        ("has_any_relation_kind(work_id,1)", 2),
        ("has_any_relation_kind(work_id,1,3)", 2),
        ("has_any_relation_kind(work_id,257)", 1),
        ("NOT (has_any_relation_kind(work_id,1,3,257))", 2),
        (
            "has_any_related_work(work_id,7) AND has_any_relation_kind(work_id,3)",
            1,
        ),
        ("has_work_relation(work_id,7,3)", 0),
        ("has_work_relation(work_id,8,1)", 0),
        (
            "has_work_relation(work_id,7,1) AND has_work_relation(work_id,8,3)",
            1,
        ),
        (
            "has_any_related_work(work_id,7) AND has_work_relation(work_id,7,3)",
            0,
        ),
        ("NOT (has_work_relation(work_id,7,1))", 4),
        ("has_any_related_work(work_id,1)", 1),
        ("has_any_related_work(work_id,3,99)", 0),
        ("NOT (has_any_related_work(work_id,7,8))", 3),
    ] {
        let sql = format!("SELECT count(*) FROM works_v1 WHERE {filter}");
        let plan = studio::query_plan(&sql).unwrap();
        let result =
            studio::run_sample(plan.sample(&db, None, 0).unwrap(), &sql, 0, &plan).unwrap();
        assert_eq!(result.rows, [vec![Some(Cell::Integer(count))]], "{filter}");
    }
}

// Both fixtures have repeated links on Work 1 and a match on Work 2 without Instances.
fn check_parent_keys(db: &mut Connection, predicate: &str, links: &str, condition: &str) {
    for (source, key, table, work, ids) in [
        ("works_v1", "work_id", "works e", "e.id", vec![1, 2]),
        (
            "instances_v1",
            "instance_id",
            "instances e",
            "e.work_id",
            vec![10, 11],
        ),
        (
            "inventory_v2",
            "item_id",
            "items e JOIN instances n ON n.id=e.instance_id",
            "n.work_id",
            vec![100, 101],
        ),
    ] {
        let sql = format!("SELECT {key} FROM {source} WHERE {predicate} ORDER BY {key}");
        let blocks = Definition::try_from_sql(&sql).unwrap();
        let plan = studio::query_plan(&sql).unwrap();
        let reference: Vec<i64> = db
            .prepare(&format!(
                "SELECT DISTINCT e.id FROM {table} JOIN {links} l ON l.work_id={work}
             WHERE {condition} ORDER BY e.id"
            ))
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(reference, ids);
        let expected: Vec<_> = reference
            .into_iter()
            .map(|id| vec![Some(Cell::Integer(id))])
            .collect();
        let preview =
            studio::run_sample(plan.sample(db, None, 7).unwrap(), &sql, 7, &plan).unwrap();
        assert_eq!(preview.rows, expected);
        let mut exported = Vec::new();
        studio::visit_snapshot(db, &blocks, 7, &mut |page, _| {
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(exported, expected);
    }
}

#[test]
fn work_identifier_filters_count_each_work_once_across_its_instances() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id);
         CREATE TABLE instance_identifiers(instance_id,position,kind,PRIMARY KEY(instance_id,position)) WITHOUT ROWID;
         INSERT INTO works VALUES(1,NULL),(2,NULL),(3,NULL),(4,NULL),(5,NULL);
         INSERT INTO instances VALUES(10,1),(11,1),(12,1),(13,2),(14,3),(15,4);
         INSERT INTO items VALUES(1,10),(2,10),(3,15);
         INSERT INTO instance_identifiers VALUES(10,0,1),(10,2,1),(11,0,6),(12,1,1),(13,0,6),(15,0,2);",
    ).unwrap();
    let reference = db.prepare(
        "SELECT DISTINCT n.work_id FROM instances n JOIN instance_identifiers i ON i.instance_id=n.id
         WHERE i.kind IN (1,6) ORDER BY n.work_id",
    ).unwrap().query_map([], |row| row.get::<_,i64>(0)).unwrap()
        .collect::<rusqlite::Result<Vec<_>>>().unwrap();
    assert_eq!(reference, [1, 2]);
    let any = "has_instance_with_identifier_kind(work_id, 1, :value)";
    let isbn = "has_instance_with_identifier_kind(work_id, 1)";
    let doi = "has_instance_with_identifier_kind(work_id, :value)";
    for (condition, ids) in [
        (any.to_owned(), reference),
        (format!("NOT ({any})"), vec![3, 4, 5]),
        (format!("{isbn} AND {doi}"), vec![1]),
    ] {
        let sql = format!("SELECT work_id FROM works_v1 WHERE {condition} ORDER BY work_id");
        let blocks = Definition::try_from_sql(&sql).unwrap();
        let canonical = blocks.sql().unwrap();
        assert_eq!(
            Definition::try_from_sql(&canonical).unwrap().sql().unwrap(),
            canonical
        );
        let plan = studio::query_plan(&sql).unwrap();
        let preview =
            studio::run_sample(plan.sample(&db, None, 6).unwrap(), &sql, 6, &plan).unwrap();
        let expected: Vec<_> = ids
            .into_iter()
            .map(|id| vec![Some(Cell::Integer(id))])
            .collect();
        assert_eq!(preview.rows, expected);
        let mut exported = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 6, &mut |page, _| {
            exported.extend_from_slice(&page.rows);
            Ok(())
        })
        .unwrap();
        assert_eq!(exported, expected);
    }
}

#[test]
fn work_identifier_export_continues_after_a_page_without_matching_works() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id);
         CREATE TABLE instance_identifiers(instance_id,position,kind);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1002)
         INSERT INTO works SELECT n,2000-n FROM seq;
         INSERT INTO instances VALUES(1,1001),(2,1001),(3,1002);
         INSERT INTO instance_identifiers VALUES(1,0,8),(2,0,8),(3,0,8);",
    )
    .unwrap();
    let blocks=Definition::try_from_sql(
        "SELECT hub_id FROM works_v1 WHERE has_instance_with_identifier_kind(work_id,:value) ORDER BY work_id"
    ).unwrap();
    let mut pages = Vec::new();
    studio::visit_snapshot(&mut db, &blocks, 8, &mut |page, last| {
        assert_eq!(page.columns, ["hub_id"]);
        pages.push((page.rows.clone(), last));
        Ok(())
    })
    .unwrap();
    let row = |id| vec![Some(Cell::Integer(id))];
    assert_eq!(pages, [(vec![], false), (vec![row(999), row(998)], true)]);
}

#[test]
fn identifier_membership_keeps_editions_separate_and_combines_with_work_filters() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,home_branch,holding_branch,withdrawn);
         CREATE TABLE instance_identifiers(instance_id,position,kind,PRIMARY KEY(instance_id,position)) WITHOUT ROWID;
         CREATE TABLE work_subjects(work_id,subject_id);
         INSERT INTO works VALUES(10,NULL),(20,NULL);
         INSERT INTO instances VALUES(20,10),(21,10),(22,10),(23,10),(10,20);
         INSERT INTO items VALUES(1,20,1,1,0),(2,20,1,1,1),(3,21,1,1,0),(4,22,1,1,0),(5,10,1,1,0);
         INSERT INTO instance_identifiers VALUES(20,0,1),(20,2,1),(20,3,6),(21,0,2),(23,0,6),(10,0,1);
         INSERT INTO work_subjects VALUES(10,1),(10,1);",
    ).unwrap();
    for (source, key, positive, negative) in [
        ("instances_v1", "instance_id", vec![20, 23], vec![21, 22]),
        ("inventory_v2", "item_id", vec![1, 2], vec![3, 4]),
    ] {
        for (negate, ids) in [("", positive), ("NOT ", negative)] {
            let sql = format!(
                "SELECT {key} FROM {source} WHERE has_any_subject(work_id, 1) AND {negate}(has_any_identifier_kind(instance_id, 1, :value)) ORDER BY {key}"
            );
            let blocks = Definition::try_from_sql(&sql).unwrap();
            let canonical = blocks.sql().unwrap();
            assert!(canonical.contains("has_any_identifier_kind(instance_id, 1, :value)"));
            let plan = studio::query_plan(&sql).unwrap();
            let preview =
                studio::run_sample(plan.sample(&db, None, 6).unwrap(), &sql, 6, &plan).unwrap();
            let expected: Vec<_> = ids
                .into_iter()
                .map(|id| vec![Some(Cell::Integer(id))])
                .collect();
            assert_eq!(preview.rows, expected);
            let mut exported = Vec::new();
            studio::visit_snapshot(&mut db, &blocks, 6, &mut |page, _| {
                exported.extend_from_slice(&page.rows);
                Ok(())
            })
            .unwrap();
            assert_eq!(exported, expected);
        }
    }
}

#[test]
fn membership_filters_page_items_by_hidden_key_after_an_empty_sample() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,home_branch,holding_branch,withdrawn);
         CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary);
         CREATE TABLE work_languages(work_id,position,language,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO works VALUES (1,NULL),(2,NULL);
         INSERT INTO instances VALUES (10,1),(20,2);
         INSERT INTO terms VALUES (7,1);
         INSERT INTO work_languages VALUES (2,0,7),(2,1,7);
         CREATE TABLE work_relations(work_id,position,kind,related_work_id);
         INSERT INTO work_relations VALUES (2,0,1,1),(2,1,3,1);
         CREATE TABLE instance_identifiers(instance_id,position,kind);
         INSERT INTO instance_identifiers VALUES(20,0,1),(20,1,1);
         WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1121)
         INSERT INTO items SELECT n,CASE WHEN n<=1000 THEN 10 ELSE 20 END,1,1,0 FROM seq;",
    ).unwrap();
    for filter in [
        "has_any_language(work_id,7)",
        "has_any_related_work(work_id,1)",
        "has_work_relation(work_id,1,3)",
        "has_any_identifier_kind(instance_id,1)",
        "has_any_relation_kind(work_id,1,3)",
    ] {
        let blocks = Definition::try_from_sql(&format!(
            "SELECT work_id FROM inventory_v2 WHERE {filter} ORDER BY item_id"
        ))
        .unwrap();
        let mut pages = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
            assert_eq!(page.columns, ["work_id"]);
            assert!(
                page.rows
                    .iter()
                    .all(|row| row.as_slice() == [Some(Cell::Integer(2))])
            );
            pages.push((page.rows.len(), last));
            Ok(())
        })
        .unwrap();
        assert_eq!(pages, [(0, false), (100, false), (21, true)]);
    }
}

#[test]
fn membership_budget_counts_each_relationship_separately() {
    for sql in [
        "SELECT instance_id FROM instances_v1 WHERE has_instance_with_identifier_kind(work_id,1) ORDER BY instance_id",
        "SELECT item_id FROM inventory_v2 WHERE has_instance_with_identifier_kind(work_id,1) ORDER BY item_id",
        "SELECT work_id FROM works_v1 WHERE has_instance_with_identifier_kind(instance_id,1) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_instance_with_identifier_kind(work_id,0) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_instance_with_identifier_kind(work_id,1,2,3,4,5,6,7,8) AND has_any_subject(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_identifier_kind(work_id,1) ORDER BY instance_id",
        "SELECT item_id FROM inventory_v2 WHERE has_any_identifier_kind(item_id,1) ORDER BY item_id",
        "SELECT item_id FROM inventory_v1 WHERE has_any_identifier_kind(instance_id,1) ORDER BY item_id",
        "SELECT work_id FROM works_v1 WHERE has_any_identifier_kind(work_id,1) ORDER BY work_id",
        "SELECT instance_id FROM instance_identifiers_v1 WHERE has_any_identifier_kind(instance_id,1) ORDER BY instance_id,identifier_position",
        "SELECT instance_id FROM instances_v1 WHERE has_any_identifier_kind(instance_id,1,2,3,4,5,6,7,8) AND has_any_subject(work_id,1,2,3,4,5,6,7,8,9) ORDER BY instance_id",
        "SELECT work_id FROM works_v1 WHERE has_any_related_work(work_id,1,2,3,4,5,6,7,8) AND has_any_language(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_relation_kind(work_id,1,2,3,4,5,6,7,8) AND has_any_related_work(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_relation_kind(work_id,0) ORDER BY work_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_relation_kind(instance_id,1) ORDER BY instance_id",
        "SELECT work_id FROM work_relations_v1 WHERE has_any_relation_kind(work_id,1) ORDER BY work_id,relation_position",
        "SELECT work_id FROM works_v1 WHERE has_any_related_work(work_id,0) ORDER BY work_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_related_work(instance_id,1) ORDER BY instance_id",
        "SELECT work_id FROM work_relations_v1 WHERE has_work_relation(work_id,1,2) ORDER BY work_id,relation_position",
        "SELECT work_id FROM work_relations_v1 WHERE has_any_related_work(work_id,1) ORDER BY work_id,relation_position",
        "SELECT work_id FROM works_v1 WHERE has_any_role(work_id,1,2,3,4,5,6,7,8,9) AND has_any_agent(work_id,1,2,3,4,5,6,7,8) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_role(work_id,trl) ORDER BY work_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_role(instance_id,1) ORDER BY instance_id",
        "SELECT work_id FROM contributions_v1 WHERE has_any_role(work_id,1) ORDER BY work_id,contribution_position",
        "SELECT work_id FROM works_v1 WHERE has_any_language(work_id,1,2,3,4,5,6,7,8) AND has_any_subject(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_language(work_id,por) ORDER BY work_id",
        "SELECT item_id FROM inventory_v1 WHERE has_any_language(work_id,1) ORDER BY item_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_language(instance_id,1) ORDER BY instance_id",
        "SELECT work_id FROM work_languages_v1 WHERE has_any_language(work_id,1) ORDER BY work_id,language_position",
        "SELECT work_id FROM works_v1 WHERE has_any_agent(work_id,1,2,3,4,5,6,7,8) AND has_any_primary_agent(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_primary_agent(work_id,-1) ORDER BY work_id",
        "SELECT instance_id FROM instances_v1 WHERE has_any_primary_agent(instance_id,1) ORDER BY instance_id",
        "SELECT work_id FROM work_subjects_v1 WHERE has_any_primary_agent(work_id,1) ORDER BY work_id,subject_position",
        "SELECT work_id FROM works_v1 WHERE has_any_agent(work_id,1,2,3,4,5,6,7,8) AND has_any_subject(work_id,1,2,3,4,5,6,7,8,9) ORDER BY work_id",
        "SELECT work_id FROM works_v1 WHERE has_any_agent(hub_id,1) ORDER BY work_id",
        "SELECT agent_id FROM agents_v1 WHERE has_any_agent(work_id,1) ORDER BY agent_id",
        "SELECT work_id FROM works_v1 WHERE has_any_agent(work_id,0) ORDER BY work_id",
    ] {
        assert!(!studio::accepts_sql(sql), "{sql}");
        assert!(Definition::try_from_sql(sql).is_err(), "{sql}");
    }
}

#[test]
fn role_membership_preserves_parent_grain_and_checks_the_term_vocabulary() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY,hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY,work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY,instance_id,home_branch,holding_branch,withdrawn);
         CREATE TABLE terms(id INTEGER PRIMARY KEY,vocabulary,code);
         CREATE TABLE contributions(work_id,position,agent_id,role,is_primary,PRIMARY KEY(work_id,position)) WITHOUT ROWID;
         INSERT INTO works VALUES(1,NULL),(2,NULL),(3,NULL),(4,NULL),(5,NULL);
         INSERT INTO instances VALUES(10,1),(11,1),(20,2),(30,3),(40,4),(50,5);
         INSERT INTO items VALUES(100,10,1,1,0),(101,10,1,1,1),(200,20,1,1,0),(300,30,1,1,0);
         INSERT INTO terms VALUES(7,2,'aut'),(8,2,'trl'),(9,1,'eng'),(10,2,'local');
         INSERT INTO contributions VALUES(1,0,7,7,1),(1,1,7,8,0),(1,2,11,8,0),(1,3,7,8,0),
         (2,0,12,8,0),(3,0,8,9,1),(4,0,7,NULL,0),(4,1,12,10,0);"
    ).unwrap();
    for (source, key, table, work) in [
        ("works_v1", "work_id", "works e", "e.id"),
        ("instances_v1", "instance_id", "instances e", "e.work_id"),
        (
            "inventory_v2",
            "item_id",
            "items e JOIN instances i ON i.id=e.instance_id",
            "i.work_id",
        ),
    ] {
        for (condition, reference) in [
            (
                "has_any_role(work_id, :value, 8, 8, 9)",
                "c.role IN (7,8,9)",
            ),
            (
                "has_contribution(work_id, :value, 8)",
                "c.agent_id=7 AND c.role=8",
            ),
            (
                "has_contribution(work_id, 11, :value)",
                "c.agent_id=11 AND c.role=7",
            ),
        ] {
            let sql = format!("SELECT {key} FROM {source} WHERE {condition} ORDER BY {key}");
            let blocks = Definition::try_from_sql(&sql).unwrap();
            let plan = studio::query_plan(&sql).unwrap();
            let expected: Vec<_> = db
                .prepare(&format!(
                    "SELECT DISTINCT e.id FROM {table} JOIN contributions c ON c.work_id={work}
             JOIN terms t ON t.id=c.role WHERE t.vocabulary=2 AND {reference} ORDER BY e.id"
                ))
                .unwrap()
                .query_map([], |r| Ok(vec![Some(Cell::Integer(r.get(0)?))]))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            let preview =
                studio::run_sample(plan.sample(&db, None, 7).unwrap(), &sql, 7, &plan).unwrap();
            assert_eq!(preview.rows, expected);
            let mut exported = Vec::new();
            studio::visit_snapshot(&mut db, &blocks, 7, &mut |page, _| {
                exported.extend_from_slice(&page.rows);
                Ok(())
            })
            .unwrap();
            assert_eq!(exported, expected);
        }
    }
    for (filter, count) in [
        ("has_any_role(work_id,7) AND has_any_role(work_id,8)", 1),
        ("has_any_agent(work_id,7) AND has_any_role(work_id,10)", 1),
        ("has_contribution(work_id,7,10)", 0),
        ("has_contribution(work_id,8,9)", 0),
        ("has_contribution(work_id,12,10)", 1),
        (
            "has_contribution(work_id,7,8) AND has_contribution(work_id,12,7)",
            0,
        ),
        (
            "has_contribution(work_id,7,8) OR has_contribution(work_id,12,8)",
            2,
        ),
        ("NOT (has_contribution(work_id,7,8))", 4),
        ("has_any_role(work_id,9,999)", 0),
        ("NOT (has_any_role(work_id,7,8))", 3),
    ] {
        let sql = format!("SELECT count(*) FROM works_v1 WHERE {filter}");
        let plan = studio::query_plan(&sql).unwrap();
        let result =
            studio::run_sample(plan.sample(&db, None, 0).unwrap(), &sql, 0, &plan).unwrap();
        assert_eq!(result.rows, [vec![Some(Cell::Integer(count))]], "{filter}");
    }
}

#[test]
fn paired_filters_check_arity_source_and_shared_budget() {
    let ids = "has_any_agent(work_id,1,2,3,4,5,6,7,8,9,10,11,12,13,14)";
    let pair = "has_contribution(work_id,1,2)";
    let sql = format!(
        "SELECT work_id FROM works_v1 WHERE {ids} AND ({pair} AND {pair}) ORDER BY work_id"
    );
    assert!(Definition::try_from_sql(&sql).is_ok());
    assert!(studio::accepts_sql(&sql));
    for filter in [
        "has_work_relation(work_id,1)",
        "has_work_relation(work_id,1,2,3)",
        "has_work_relation(work_id,:value,:value)",
        "has_work_relation(work_id,0,1)",
        "has_work_relation(work_id,1,-1)",
        "has_work_relation(work_id,1,relation_kind)",
        "has_work_relation(hub_id,1,2)",
        &format!("{ids} AND ({pair} AND has_work_relation(work_id,1,2))"),
        "has_contribution(work_id,1)",
        "has_contribution(work_id,1,2,3)",
        "has_contribution(work_id,:value,:value)",
        "has_contribution(work_id,0,2)",
        "has_contribution(work_id,1,role_id)",
        "has_contribution(hub_id,1,2)",
        &format!("{ids} AND ({pair} AND has_contribution(work_id,2,1))"),
    ] {
        let sql = format!("SELECT work_id FROM works_v1 WHERE {filter} ORDER BY work_id");
        assert!(Definition::try_from_sql(&sql).is_err(), "{sql}");
        assert!(studio::query_plan(&sql).is_none(), "{sql}");
    }
    let sql = "SELECT work_id FROM contributions_v1 WHERE has_contribution(work_id,1,2) ORDER BY work_id,contribution_position";
    assert!(Definition::try_from_sql(sql).is_err());
    assert!(studio::query_plan(sql).is_none());
}
