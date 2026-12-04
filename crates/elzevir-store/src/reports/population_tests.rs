// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_app::reports::catalog::InventorySource;
use elzevir_app::reports::studio::{Cell, Definition};
use rusqlite::Connection;

use super::studio;

#[test]
fn works_and_instances_preserve_empty_entities_and_match_the_catalog() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
         CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
         CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, withdrawn);
         INSERT INTO works VALUES (5,NULL), (7,10), (9,NULL);
         INSERT INTO instances VALUES (10,5), (20,5), (30,5), (40,7);
         INSERT INTO items VALUES (1,10,0), (2,10,0), (3,20,1);",
    )
    .unwrap();

    let cases = [
        (InventorySource::Works,
         "SELECT w.id,w.hub_id,count(i.id)>0 FROM works w
          LEFT JOIN instances n ON n.work_id=w.id LEFT JOIN items i ON i.instance_id=n.id GROUP BY w.id ORDER BY w.id",
         vec![7, 9]),
        (InventorySource::Instances,
         "SELECT n.id,n.work_id,w.hub_id,count(i.id)>0 FROM instances n JOIN works w ON n.work_id=w.id
          LEFT JOIN items i ON i.instance_id=n.id GROUP BY n.id ORDER BY n.id",
         vec![30, 40]),
    ];
    for (source, reference, expected) in cases {
        let blocks = Definition {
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
            "SELECT {key} FROM {name} WHERE has_items=:value ORDER BY {key}",
            key = source.row_key().name(),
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
    for denied in [
        "SELECT item_id FROM works_v1",
        "SELECT withdrawn FROM instances_v1",
        "SELECT instance_id FROM works_v1",
        "SELECT has_items FROM inventory_v2",
        "SELECT work_id FROM works_v1,instances_v1",
    ] {
        assert!(!studio::accepts_sql(denied), "{denied}");
    }
}

#[test]
fn population_export_crosses_an_empty_sample_using_its_own_row_key() {
    let mut db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE works(id INTEGER PRIMARY KEY, hub_id);
        CREATE TABLE instances(id INTEGER PRIMARY KEY, work_id);
        CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id);
        CREATE INDEX instances_by_work ON instances(work_id);
        CREATE INDEX items_by_instance ON items(instance_id);
        WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1121)
        INSERT INTO works SELECT n*2,NULL FROM seq;
        INSERT INTO instances SELECT id*10,id FROM works;
        INSERT INTO items SELECT id,id FROM instances WHERE work_id<=2000;",
    )
    .unwrap();
    for (name, key) in [("works_v1", "work_id"), ("instances_v1", "instance_id")] {
        let blocks = Definition::try_from_sql(&format!(
            "SELECT hub_id FROM {name} WHERE has_items=:value ORDER BY {key}"
        ))
        .unwrap();
        let mut pages = Vec::new();
        studio::visit_snapshot(&mut db, &blocks, 0, &mut |page, last| {
            assert_eq!(page.columns, ["hub_id"]);
            assert!(page.rows.iter().all(|r| r == &[None]));
            pages.push((page.rows.len(), last));
            Ok(())
        })
        .unwrap();
        assert_eq!(pages, [(0, false), (100, false), (21, true)]);
    }
}
