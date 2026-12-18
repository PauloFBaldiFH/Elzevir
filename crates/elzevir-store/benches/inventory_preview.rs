// SPDX-License-Identifier: GPL-3.0-or-later
//! End-to-end store latency for the bounded aggregate preview at four catalog sizes.

use std::time::Instant;

use elzevir_app::reports::ReportReader;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

const QUERY: &str = "SELECT home_branch_id, count(*) FROM inventory_v1 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Cargo passes --bench for measurements. Discovery must not run the workload.
    if !std::env::args().any(|arg| arg == "--bench") {
        return Ok(());
    }
    let mode = benchmark_mode();
    let query = preview_query(mode.as_deref());
    println!("catalog_items,sampled,iterations,p50_us,p95_us");
    for items in [1000, 30_000, 100_000, 1_000_000] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("synthetic.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)?.shutdown()?;
        // Construct an offline synthetic institution. Release the fixture connection
        // before measurements so the product keeps exclusive ownership of its writer.
        {
            let db = Connection::open(&path)?;
            db.execute_batch(
                "PRAGMA foreign_keys=ON;
              INSERT INTO branches(name) VALUES ('East'),('West');
              INSERT INTO circulation_policies(name) VALUES ('Books');
              INSERT INTO works(title) VALUES ('Synthetic');
              INSERT INTO instances(work_id,title) VALUES (1,'Synthetic');",
            )?;
            populate_filter_works(&db, mode.as_deref(), items)?;
            if mode.as_deref() == Some("--subjects") {
                db.execute_batch(
                    "INSERT INTO subjects(kind,heading) VALUES(1,'First'),(1,'Second');
                    INSERT INTO work_subjects SELECT id,0,1 FROM works;
                    INSERT INTO work_subjects SELECT id,1,2 FROM works;",
                )?;
            }
            if mode.as_deref() == Some("--work-subjects") {
                populate_work_subjects(&db, items)?;
            }
            populate_identifiers(&db, mode.as_deref(), items)?;
            if mode.as_deref() == Some("--work-relations") {
                populate_work_relations(&db, items)?;
            }
            if mode.as_deref() == Some("--work-languages") {
                populate_work_languages(&db, items)?;
            }
            if matches!(mode.as_deref(), Some("--role-filter" | "--credit-filter")) {
                populate_work_roles(&db, items)?;
            }
            if mode.as_deref() == Some("--language-filter") {
                language_terms(&db)?;
                db.execute_batch(
                    "INSERT INTO work_languages SELECT id,0,1 FROM works;
                     INSERT INTO work_languages SELECT id,1,2 FROM works;
                     INSERT INTO work_languages SELECT id,2,1 FROM works;",
                )?;
            }
            if mode.as_deref() == Some("--catalog-subjects") {
                populate_subjects(&db, items)?;
            }
            if mode.as_deref() == Some("--hubs") {
                populate_hubs(&db, items)?;
            }
            if mode.as_deref() == Some("--agents") {
                populate_agents(&db, items)?;
            }
            if mode.as_deref() == Some("--contributions") {
                db.execute(
                    "INSERT INTO agents(kind,heading) VALUES (1,'Synthetic')",
                    [],
                )?;
                db.execute(
                    "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
                    INSERT INTO contributions(work_id,position,agent_id,is_primary)
                    SELECT 1,n,1,n=1 FROM seq",
                    [items],
                )?;
            }
            db.execute(
                "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
                INSERT INTO items(instance_id,home_branch,holding_branch,policy_id,withdrawn)
                SELECT 1,1+n%2,1+n%2,1,n%10=0 FROM seq",
                [items],
            )?;
        }
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)?;
        let warmup = store.inventory_preview(query, 0)?;
        assert_eq!(warmup.sampled, 1000);
        assert_eq!(warmup.rows.len(), 2);
        let mut times = Vec::with_capacity(51);
        for _ in 0..51 {
            let start = Instant::now();
            std::hint::black_box(store.inventory_preview(query, 0)?);
            times.push(start.elapsed().as_micros());
        }
        times.sort_unstable();
        let p50 = times.get(25).ok_or("missing median")?;
        let p95 = times.get(48).ok_or("missing percentile")?;
        println!("{items},{},51,{p50},{p95}", warmup.sampled);
        store.shutdown()?;
    }
    Ok(())
}

fn benchmark_mode() -> Option<String> {
    std::env::args().find(|arg| {
        matches!(
            arg.as_str(),
            "--bibliographic"
                | "--works"
                | "--work-holdings"
                | "--instance-holdings"
                | "--instances"
                | "--contributions"
                | "--subjects"
                | "--catalog-subjects"
                | "--work-subjects"
                | "--work-languages"
                | "--work-identifier-filter"
                | "--identifier-filter"
                | "--instance-identifiers"
                | "--work-relations"
                | "--related-work-filter"
                | "--work-link-filter"
                | "--language-filter"
                | "--role-filter"
                | "--credit-filter"
                | "--agents"
                | "--hubs"
        )
    })
}

fn preview_query(mode: Option<&str>) -> &'static str {
    match mode {
        Some("--bibliographic") => {
            "SELECT home_branch_id, count(DISTINCT work_id), count(hub_id) FROM inventory_v2 WHERE withdrawn = :value GROUP BY home_branch_id ORDER BY home_branch_id"
        }
        Some("--hubs") => "SELECT has_works, count(*) FROM hubs_v1 GROUP BY has_works",
        Some("--catalog-subjects") => {
            "SELECT has_assignments, count(*) FROM subjects_v1 GROUP BY has_assignments"
        }
        Some("--instance-holdings") => {
            "SELECT has_items, count(*), sum(item_count), sum(withdrawn_count) FROM instance_holdings_v1 GROUP BY has_items"
        }
        Some("--work-holdings") => {
            "SELECT has_items, count(*), sum(instance_count), sum(item_count), sum(withdrawn_count) FROM work_holdings_v1 GROUP BY has_items"
        }
        Some("--works") => "SELECT has_items, count(*) FROM works_v1 GROUP BY has_items",
        Some("--instances") => "SELECT has_items, count(*) FROM instances_v1 GROUP BY has_items",
        Some("--contributions") => {
            "SELECT is_primary, count(DISTINCT agent_id), count(*) FROM contributions_v1 GROUP BY is_primary"
        }
        Some("--work-subjects") => {
            "SELECT is_uncontrolled, count(*) FROM work_subjects_v1 GROUP BY is_uncontrolled"
        }
        Some("--work-identifier-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_instance_with_identifier_kind(work_id,1,6) GROUP BY has_items"
        }
        Some("--identifier-filter") => {
            "SELECT has_items, count(*) FROM instances_v1 WHERE has_any_identifier_kind(instance_id,1,6) GROUP BY has_items"
        }
        Some("--instance-identifiers") => {
            "SELECT identifier_class, count(*), count(DISTINCT instance_id), sum(is_first) FROM instance_identifiers_v1 GROUP BY identifier_class"
        }
        Some("--work-relations") => {
            "SELECT relation_property, count(*), count(DISTINCT work_id), sum(related_has_items) FROM work_relations_v1 GROUP BY relation_property"
        }
        Some("--work-languages") => {
            "SELECT language_code, count(*), count(DISTINCT work_id) FROM work_languages_v1 GROUP BY language_code"
        }
        Some("--agents") => {
            "SELECT has_contributions, count(*) FROM agents_v1 GROUP BY has_contributions"
        }
        Some("--subjects") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_any_subject(work_id,1,2) GROUP BY has_items"
        }
        Some("--work-link-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_work_relation(work_id,1001,1) GROUP BY has_items"
        }
        Some("--related-work-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_any_related_work(work_id,1001,1002) GROUP BY has_items"
        }
        Some("--language-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_any_language(work_id,1,2) GROUP BY has_items"
        }
        Some("--credit-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_contribution(work_id,1,2) GROUP BY has_items"
        }
        Some("--role-filter") => {
            "SELECT has_items, count(*) FROM works_v1 WHERE has_any_role(work_id,1,2) GROUP BY has_items"
        }
        _ => QUERY,
    }
}

fn populate_agents(db: &Connection, count: i64) -> rusqlite::Result<()> {
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
        INSERT INTO agents(kind,heading) SELECT 1,printf('Agent %d',n) FROM seq",
        [count],
    )?;
    db.execute(
        "INSERT INTO contributions(work_id,position,agent_id,is_primary)
        SELECT 1,id,id,0 FROM agents WHERE id%2=0",
        [],
    )?;
    Ok(())
}

fn populate_hubs(db: &Connection, count: i64) -> rusqlite::Result<()> {
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
         INSERT INTO hubs(title) SELECT printf('Hub %d',n) FROM seq",
        [count],
    )?;
    db.execute(
        "INSERT INTO works(title,hub_id) SELECT 'Expression',id FROM hubs WHERE id%2=0",
        [],
    )?;
    Ok(())
}

fn populate_subjects(db: &Connection, count: i64) -> rusqlite::Result<()> {
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
         INSERT INTO subjects(kind,heading) SELECT 1,printf('Subject %d',n) FROM seq",
        [count],
    )?;
    db.execute(
        "INSERT INTO work_subjects(work_id,position,subject_id)
         SELECT 1,id,id FROM subjects WHERE id%2=0",
        [],
    )?;
    Ok(())
}

fn populate_work_roles(db: &Connection, count: i64) -> rusqlite::Result<()> {
    // The first Work already exists. Both roles match the list, only the second matches the pair.
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
         INSERT INTO works(title) SELECT 'Synthetic' FROM seq",
        [count],
    )?;
    db.execute_batch(
        "INSERT INTO agents(kind,heading) VALUES(1,'Synthetic');
         INSERT INTO terms(id,vocabulary,code,label) VALUES
         (1,2,'aut','Author'),(2,2,'trl','Translator');
         INSERT INTO contributions(work_id,position,agent_id,role,is_primary)
         SELECT id,0,1,1,1 FROM works UNION ALL SELECT id,1,1,2,0 FROM works;",
    )
}

fn language_terms(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "INSERT INTO terms(id,vocabulary,code,label) VALUES
        (1,1,'por','Portuguese'),(2,1,'eng','English');",
    )
}

fn populate_filter_works(db: &Connection, mode: Option<&str>, items: i64) -> rusqlite::Result<()> {
    if matches!(
        mode,
        Some(
            "--works"
                | "--work-holdings"
                | "--instance-holdings"
                | "--instances"
                | "--subjects"
                | "--language-filter"
                | "--related-work-filter"
                | "--work-link-filter"
        )
    ) {
        // The first parent carries all Items. The other parents are empty.
        db.execute_batch(
            "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<1001)
                     INSERT INTO works(title) SELECT 'Empty' FROM seq;
                     INSERT INTO instances(work_id,title) SELECT id,'Empty' FROM works WHERE id>1;",
        )?;
    }
    if matches!(mode, Some("--related-work-filter" | "--work-link-filter")) {
        // Every sampled Work points to the same target, with up to 1,000 repeated links.
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n+1<?1)
                     INSERT INTO work_relations(work_id,position,kind,related_work_id)
                     SELECT 1+n%1000,n/1000,1,1001 FROM seq",
            [items],
        )?;
    }
    Ok(())
}

fn populate_identifiers(db: &Connection, mode: Option<&str>, count: i64) -> rusqlite::Result<()> {
    if mode == Some("--instance-identifiers") {
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
             INSERT INTO instance_identifiers(instance_id,position,kind,value)
             SELECT 1,n,1+n%2,'Synthetic' FROM seq",
            [count],
        )?;
    } else if mode == Some("--work-identifier-filter") {
        // Two Instances per sampled Work. Half miss both requested types.
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
             INSERT INTO works(id,title) SELECT n,'Synthetic' FROM seq",
            [count],
        )?;
        db.execute_batch(
            "INSERT INTO instances(work_id,title) SELECT id,'First' FROM works WHERE id>1;
             INSERT INTO instances(work_id,title) SELECT id,'Second' FROM works WHERE id<=1000;
             INSERT INTO instance_identifiers(instance_id,position,kind,value)
             SELECT id,0,CASE WHEN work_id<=1000 AND work_id%2=0 THEN 2 ELSE 1 END,'Synthetic' FROM instances;",
        )?;
    } else if mode == Some("--identifier-filter") {
        // Half of the sampled Instances miss both types, even when later Instances have many ISBNs.
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(2) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
             INSERT INTO instances(id,work_id,title) SELECT n,1,'Edition' FROM seq",
            [count],
        )?;
        db.execute_batch(
            "INSERT INTO instance_identifiers(instance_id,position,kind,value)
             SELECT id,0,CASE WHEN id<=1000 AND id%2=0 THEN 2 ELSE 1 END,'Synthetic' FROM instances;",
        )?;
    }
    Ok(())
}

fn populate_work_relations(db: &Connection, count: i64) -> rusqlite::Result<()> {
    // One source has many links. The first target has all Items, the other has none.
    db.execute(
        "INSERT INTO works(title) VALUES ('Source'),('Other target')",
        [],
    )?;
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n+1<?1)
         INSERT INTO work_relations(work_id,position,kind,related_work_id)
         SELECT 2,n,1+n%2,1+2*(n%2) FROM seq",
        [count],
    )?;
    Ok(())
}

fn populate_work_languages(db: &Connection, count: i64) -> rusqlite::Result<()> {
    language_terms(db)?;
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n+1<?1)
         INSERT INTO work_languages(work_id,position,language) SELECT 1,n,1+n%2 FROM seq",
        [count],
    )?;
    Ok(())
}

fn populate_work_subjects(db: &Connection, count: i64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO subjects(kind,heading,uncontrolled)
        VALUES(1,'Heading',0),(1,'Term',1)",
        [],
    )?;
    db.execute(
        "WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<?1)
        INSERT INTO work_subjects(work_id,position,subject_id) SELECT 1,n,1+n%2 FROM seq",
        [count],
    )?;
    Ok(())
}
