// SPDX-License-Identifier: GPL-3.0-or-later
//! Measurement behind ADR 0027, recorded in `docs/performance/report-engine-cost.md`.
//!
//! It times the reads a block report would compile to (typed columns, joins along
//! to-one relations, grouping, ordering by a measure, a limit) directly on a read-only
//! connection, next to today's Studio paths over the same fictional library: the sampled
//! preview and the full scan in pages of 1,000 rows. It also shows that a deadline
//! interrupts a read, what a long read costs a concurrent writer, and what an index by
//! the day of issue changes. Run it with
//! `cargo test --release -p elzevir-store --test report_engine_cost -- --ignored --nocapture`.
//! What SQL mode would pay to read whole relations is in [`publish`].
//! What a schedule costs the desk, and the memory of the largest files, are in [`desk`].
//! `ELZEVIR_MEASURE_ITEMS` takes a comma-separated list of collection sizes.
#![expect(
    clippy::unwrap_used,
    reason = "measurement helpers fail the test on error"
)]

use std::io::Write;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use elzevir_app::reports::ReportReader;
use elzevir_app::reports::compiler::{Filled, Given};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::run::{Asked, Piece};
use elzevir_app::staff::StaffId;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags};

#[path = "../src/reports/corpus.rs"]
mod corpus;
#[path = "report_engine_cost/desk.rs"]
mod desk;
#[path = "report_engine_cost/publish.rs"]
mod publish;

use corpus::ready;

/// Branches of the fictional network.
const BRANCHES: i64 = 20;
/// Items per Instance, as in the T-MED-05 volume.
const ITEMS_PER_INSTANCE: i64 = 10;
/// The day the reports run, after every seeded date.
const TODAY: &str = "2026-12-21";

/// One compiled read: a name, the statement and its bound values.
struct Read {
    name: &'static str,
    sql: &'static str,
    values: Vec<Value>,
}

fn text(value: &str) -> Value {
    Value::Text(value.to_owned())
}

/// The reads of the acceptance corpus, as the compiler of ADR 0027 would write them.
fn reads() -> Vec<Read> {
    vec![
        Read {
            name: "call number range, page of 50",
            sql: CALL_NUMBER_PAGE,
            values: vec![text("869.3 M10000"), text("869.3 M10999")],
        },
        Read {
            name: "call number range, total",
            sql: "SELECT count(*) FROM items i
                  WHERE i.withdrawn = 0 AND i.call_number IS NOT NULL
                    AND upper(trim(i.call_number)) BETWEEN ?1 AND ?2",
            values: vec![text("869.3 M10000"), text("869.3 M10999")],
        },
        Read {
            name: "title contains, page of 50 with Item counts",
            sql: "SELECT n.id, n.title, n.publisher, n.date,
                    (SELECT count(*) FROM items i WHERE i.instance_id = n.id)
                  FROM instances n WHERE n.title LIKE ?1
                  ORDER BY n.title, n.id LIMIT 50",
            values: vec![text("%0123%")],
        },
        Read {
            name: "Items not seen since a date, page of 50",
            sql: "SELECT i.barcode, n.title, i.call_number, i.last_seen
                  FROM items i JOIN instances n ON n.id = i.instance_id
                  WHERE i.withdrawn = 0 AND (i.last_seen IS NULL OR i.last_seen < ?1)
                  ORDER BY i.call_number, i.id LIMIT 50",
            values: vec![text("2026-02-22")],
        },
        Read {
            name: "Items not seen since a date, total",
            sql: "SELECT count(*) FROM items i
                  WHERE i.withdrawn = 0 AND (i.last_seen IS NULL OR i.last_seen < ?1)",
            values: vec![text("2026-02-22")],
        },
        Read {
            name: "50 most frequent publishers",
            sql: "SELECT n.publisher, count(*) FROM instances n
                  WHERE n.publisher IS NOT NULL AND n.publisher <> ''
                  GROUP BY n.publisher ORDER BY count(*) DESC, n.publisher LIMIT 50",
            values: vec![],
        },
        Read {
            name: "authors with their number of Works, page of 50",
            sql: "SELECT a.heading, count(DISTINCT c.work_id)
                  FROM contributions c JOIN agents a ON a.id = c.agent_id
                  GROUP BY c.agent_id ORDER BY a.heading COLLATE NOCASE, a.id LIMIT 50",
            values: vec![],
        },
        Read {
            name: "50 most borrowed Works in one month, with all authors",
            sql: MOST_BORROWED,
            values: month(),
        },
        Read {
            name: "50 most borrowed Works of all time, with all authors",
            sql: MOST_BORROWED,
            values: vec![text("0000-01-01"), text("9999-12-31")],
        },
        Read {
            name: "50 most borrowed Works of all time, loans counted per Item first",
            sql: MOST_BORROWED_PER_ITEM,
            values: vec![],
        },
        Read {
            name: "overdue loans with the patron at 5 branches, page of 50",
            sql: OVERDUE_PAGE,
            values: scope(),
        },
        Read {
            name: "overdue loans at 5 branches, total",
            sql: "SELECT count(*) FROM loans l
                  WHERE l.due < ?1 AND l.branch_id IN (?2, ?3, ?4, ?5, ?6)",
            values: scope(),
        },
        Read {
            name: "checkouts per weekday in one month",
            sql: PER_WEEKDAY,
            values: month(),
        },
        Read {
            name: "Works, Instances and Items counted once per level",
            sql: "SELECT count(*), sum(instances), sum(items), max(items) FROM (
                    SELECT (SELECT count(*) FROM instances n WHERE n.work_id = w.id) AS instances,
                           (SELECT count(*) FROM items i JOIN instances n ON n.id = i.instance_id
                            WHERE n.work_id = w.id) AS items
                    FROM works w)",
            values: vec![],
        },
    ]
}

/// Items in a range of the shelf, with the title, the first author and the branch name.
const CALL_NUMBER_PAGE: &str = "SELECT i.barcode, i.call_number, n.title,
        (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
         WHERE c.work_id = n.work_id AND c.is_primary = 1 ORDER BY c.position LIMIT 1),
        b.name
      FROM items i JOIN instances n ON n.id = i.instance_id
      JOIN branches b ON b.id = i.home_branch
      WHERE i.withdrawn = 0 AND i.call_number IS NOT NULL
        AND upper(trim(i.call_number)) BETWEEN ?1 AND ?2
      ORDER BY upper(trim(i.call_number)), i.id LIMIT 50";

/// Overdue loans of the granted branches with the patron and the days overdue.
const OVERDUE_PAGE: &str = "SELECT p.cardnumber, p.surname, p.first_name, n.title, i.barcode,
        i.call_number, l.issued_at, l.due,
        CAST(julianday(?1) - julianday(substr(l.due, 1, 10)) AS INTEGER), p.phone, p.email
      FROM loans l JOIN items i ON i.id = l.item_id
      JOIN instances n ON n.id = i.instance_id
      JOIN patrons p ON p.id = l.patron_id
      WHERE l.due < ?1 AND l.branch_id IN (?2, ?3, ?4, ?5, ?6)
      ORDER BY l.due, l.id LIMIT 50";

/// Events are counted before authors are joined, so several authors never inflate a count.
const MOST_BORROWED: &str = "WITH events AS (
        SELECT item_id FROM returned_loans WHERE substr(issued_at, 1, 10) BETWEEN ?1 AND ?2
        UNION ALL
        SELECT item_id FROM loans WHERE substr(issued_at, 1, 10) BETWEEN ?1 AND ?2),
      ranked AS (
        SELECT n.work_id AS work_id, count(*) AS checkouts
        FROM events e JOIN items i ON i.id = e.item_id
        JOIN instances n ON n.id = i.instance_id
        GROUP BY n.work_id ORDER BY checkouts DESC, n.work_id LIMIT 50)
      SELECT w.title,
        (SELECT group_concat(heading, '; ') FROM (
           SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
           WHERE c.work_id = w.id ORDER BY c.position)),
        r.checkouts
      FROM ranked r JOIN works w ON w.id = r.work_id ORDER BY r.checkouts DESC, w.id";

/// The same ranking of all time with another shape: loans are counted per Item, which the
/// index by Item answers alone, and only then summed per Work.
const MOST_BORROWED_PER_ITEM: &str = "WITH per_item AS (
        SELECT item_id, count(*) AS checkouts FROM returned_loans GROUP BY item_id
        UNION ALL
        SELECT item_id, count(*) FROM loans GROUP BY item_id),
      ranked AS (
        SELECT n.work_id AS work_id, sum(p.checkouts) AS checkouts
        FROM per_item p JOIN items i ON i.id = p.item_id
        JOIN instances n ON n.id = i.instance_id
        GROUP BY n.work_id ORDER BY checkouts DESC, n.work_id LIMIT 50)
      SELECT w.title,
        (SELECT group_concat(heading, '; ') FROM (
           SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
           WHERE c.work_id = w.id ORDER BY c.position)),
        r.checkouts
      FROM ranked r JOIN works w ON w.id = r.work_id ORDER BY r.checkouts DESC, w.id";

/// Checkouts per weekday of a period, read from closed loans.
const PER_WEEKDAY: &str = "SELECT substr(r.issued_at, 1, 10), count(*) FROM returned_loans r
      WHERE substr(r.issued_at, 1, 10) BETWEEN ?1 AND ?2
        AND strftime('%w', substr(r.issued_at, 1, 10)) NOT IN ('0', '6')
      GROUP BY 1 ORDER BY 1";

/// The export of every Item with its title, first author and branch name.
const EXPORT: &str = "SELECT i.id, i.barcode, i.call_number, n.title,
        (SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
         WHERE c.work_id = n.work_id AND c.is_primary = 1 ORDER BY c.position LIMIT 1),
        b.name
      FROM items i JOIN instances n ON n.id = i.instance_id
      JOIN branches b ON b.id = i.home_branch ORDER BY i.id";

fn month() -> Vec<Value> {
    vec![text("2026-03-01"), text("2026-03-31")]
}

fn scope() -> Vec<Value> {
    let mut values = vec![text(TODAY)];
    values.extend((1..=5).map(Value::Integer));
    values
}

fn sizes() -> Vec<i64> {
    std::env::var("ELZEVIR_MEASURE_ITEMS")
        .unwrap_or_else(|_| "30000,300000,2000000".to_owned())
        .split(',')
        .map(|size| size.trim().parse().unwrap())
        .collect()
}

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn report_engine_cost() {
    for items in sizes() {
        let data = tempfile::tempdir().unwrap();
        // `ELZEVIR_MEASURE_DIR` keeps the database of the last size, to inspect plans by hand.
        let path = std::env::var_os("ELZEVIR_MEASURE_DIR").map_or_else(
            || data.path().join("elzevir.db"),
            |kept| Path::new(&kept).join(format!("elzevir-{items}.db")),
        );
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let seeding = Instant::now();
        seed(&path, items);
        // The reads are timed first without the index `RS4-01` brought.
        Connection::open(&path)
            .unwrap()
            .execute_batch("DROP INDEX returned_loans_by_issue_day; DROP INDEX loans_by_issue_day;")
            .unwrap();
        // Opening refreshes the planner's statistics, as after a bulk import (T-MED-03).
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        println!(
            "R0\tseed\titems={items}\tdb_mb={}\tseed_s={}",
            std::fs::metadata(&path).unwrap().len() / 1_000_000,
            seeding.elapsed().as_secs()
        );
        current_engine(&store, items);
        let mut reader = read_only(&path);
        for read in reads() {
            compiled(&reader, "compiled", items, &read);
        }
        export(&reader, items);
        deadline(&mut reader, items);
        drop(reader);
        store.shutdown().unwrap();
        writer_beside_reads(&path, items);
        with_issue_day_index(&path, items);
    }
}

/// What the compiler emits, through the store: a page of 50 with its total, in one snapshot,
/// with the account checked, as the page of a report asks for it. Then a whole report as a
/// file reads it.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn emitted_report_cost() {
    for items in sizes() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("elzevir.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        seed(&path, items);
        Connection::open(&path)
            .unwrap()
            .execute_batch(
                "INSERT INTO staff_accounts (id, login, password_hash) VALUES (7, 'author', 'x');
                 INSERT INTO staff_permissions (staff_id, permission) VALUES
                    (7, 'staff_interface'), (7, 'report_studio'), (7, 'report_export'),
                    (7, 'cataloguing'), (7, 'operate_desk'),
                    (7, 'see_patrons');
                 INSERT INTO report_branch_grants (staff_id, branch_id) SELECT 7, id FROM branches;",
            )
            .unwrap();
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        for (name, body, answers) in emitted().into_iter().chain(emitted_loans()) {
            emitted_page(&store, items, name, &body, &answers);
        }
        emitted_file(&store, items);
        store.shutdown().unwrap();
        // The reports of loans again, without the index by day of issue, which `RS4-01` brought.
        Connection::open(&path)
            .unwrap()
            .execute_batch("DROP INDEX returned_loans_by_issue_day; DROP INDEX loans_by_issue_day;")
            .unwrap();
        let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
        for (name, body, answers) in emitted_loans() {
            let name = format!("{name}, with no index by day of issue");
            emitted_page(&store, items, &name, &body, &answers);
        }
        store.shutdown().unwrap();
    }
}

type Emitted = (&'static str, serde_json::Value, Vec<Given>);

fn summary(entity: &str, group: &str, measure: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "version": 2, "entity": entity,
        "show": {"summary": {"groups": [{"field": group}], "measures": [{"of": measure}]}}
    })
}

fn emitted() -> Vec<Emitted> {
    let text = |text: &str| Given::Text(text.to_owned());
    let list = |entity: &str, filter: serde_json::Value| {
        serde_json::json!({
            "version": 2, "entity": entity, "filter": filter,
            "show": {"rows": {"columns": [{"field": "id"}, {"field": "title"}],
                              "order": [{"by": "title"}]}}
        })
    };
    vec![
        ("C-01, every Item", ready("items"), vec![]),
        (
            "C-02, a range of record numbers",
            ready("works-by-number"),
            vec![Given::Number(1_000), Given::Number(1_999)],
        ),
        ("C-07, withdrawn Items", ready("withdrawn-items"), vec![]),
        (
            "C-13, Items with no barcode",
            ready("items-without-barcode"),
            vec![],
        ),
        (
            "C-14, Items not seen since a day",
            ready("items-not-seen"),
            vec![Given::Day(jiff::civil::date(2026, 6, 1))],
        ),
        ("C-17, every Item in full", ready("items-in-full"), vec![]),
        (
            "C-21, a range of call numbers",
            ready("items-on-the-shelf"),
            vec![text("869.3 M10000"), text("869.3 M10999")],
        ),
        (
            "C-23, between two years",
            ready("publication-years"),
            vec![Given::Number(1990), Given::Number(1994)],
        ),
        (
            "Instances whose title contains a text",
            list(
                "instance",
                serde_json::json!({"where": {"field": "title", "is": {"contains": {"text": "medída 00001"}}}}),
            ),
            vec![],
        ),
        (
            "Items by branch",
            summary(
                "item",
                "home_branch.name",
                &serde_json::json!({"count": "id"}),
            ),
            vec![],
        ),
        (
            "Items of Works, by whether the Work has any",
            summary(
                "work",
                "has_items",
                &serde_json::json!({"sum": "item_count"}),
            ),
            vec![],
        ),
        (
            "Instances by publisher",
            summary("instance", "publisher", &serde_json::json!({"count": "id"})),
            vec![],
        ),
    ]
}

/// The reports of loans among those measured.
fn emitted_loans() -> Vec<Emitted> {
    vec![
        (
            "C-05, overdue loans with the patron",
            ready("overdue-loans"),
            vec![],
        ),
        (
            "Loans of one month, with title and branch",
            month_of_loans(&serde_json::json!({
                "rows": {
                    "columns": [{"field": "issued_at"}, {"field": "item.instance.work.title"},
                                {"field": "branch.name"}],
                    "order": [{"by": "issued_at"}]
                }
            })),
            vec![],
        ),
        (
            "Loans of one month, by day",
            month_of_loans(&serde_json::json!({
                "summary": {"groups": [{"field": "issued_on"}],
                            "measures": [{"of": {"count": "id"}}]}
            })),
            vec![],
        ),
        (
            "Every loan, by branch",
            summary("loan", "branch.name", &serde_json::json!({"count": "id"})),
            vec![],
        ),
        (
            "Items by times lent",
            summary("item", "loan_count", &serde_json::json!({"count": "id"})),
            vec![],
        ),
    ]
}

fn month_of_loans(show: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "version": 2, "entity": "loan", "show": show,
        "filter": {"all": [
            {"where": {"field": "issued_on", "is": {"at_least": {"day": "2026-03-01"}}}},
            {"where": {"field": "issued_on", "is": {"at_most": {"day": "2026-03-31"}}}}
        ]}
    })
}

fn emitted_page(
    store: &ElzevirStore,
    items: i64,
    name: &str,
    body: &serde_json::Value,
    answers: &[Given],
) {
    let report_of = open(&body.to_string()).unwrap();
    let answers: Vec<_> = answers.iter().map(|given| vec![given.clone()]).collect();
    let mut times = Vec::new();
    let mut total = 0;
    let mut runs = 21;
    while times.len() < runs {
        let asked = Asked {
            filled: Filled {
                report: &report_of,
                answers: &answers,
                today: jiff::civil::date(2026, 12, 21),
                funds: elzevir_domain::acquisitions::totals::FundValues::default(),
            },
            skip: 0,
            most: 50,
        };
        let start = Instant::now();
        match store.run_report(StaffId(7), asked) {
            Ok(page) => total = page.total,
            Err(refused) => {
                println!("R1\tpage\titems={items}\t{name}\trefused: {refused:?}");
                return;
            }
        }
        let elapsed = start.elapsed();
        if elapsed > Duration::from_millis(500) {
            runs = 5;
        }
        times.push(elapsed);
    }
    let total = usize::try_from(total).unwrap();
    report("emitted", items, name, total, times);
}

fn emitted_file(store: &ElzevirStore, items: i64) {
    let whole = open(&ready("items").to_string()).unwrap();
    let filled = Filled {
        report: &whole,
        answers: &[],
        today: jiff::civil::date(2026, 12, 21),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let mut lines = 0;
    let start = Instant::now();
    let read = store.visit_report(StaffId(7), filled, &mut |piece| {
        lines += i64::from(matches!(piece, Piece::Line(_)));
        ControlFlow::Continue(())
    });
    let elapsed = start.elapsed();
    match read {
        Ok(_) => assert_eq!(lines, items),
        Err(refused) => println!("R1\tfile\titems={items}\trefused: {refused:?}"),
    }
    let lines = usize::try_from(lines).unwrap();
    report("emitted", items, "C-01, every line", lines, vec![elapsed]);
}

fn read_only(path: &Path) -> Connection {
    let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    // The store's read connections keep temporary structures in memory (`schema.rs`).
    connection
        .execute_batch("PRAGMA query_only = ON; PRAGMA temp_store = MEMORY;")
        .unwrap();
    connection
}

/// A fictional library of `items` Items written straight to the database: Works and
/// Instances with publishers and dates, one or two authors per Work, open loans on one
/// Item in 20 (half of them overdue) and two returned loans per Item over 700 days, a
/// quarter of them on the first hundredth of the collection.
fn seed(path: &Path, items: i64) {
    let works = items / ITEMS_PER_INSTANCE;
    let agents = (works / 5).max(1);
    let patrons = (items / 3).clamp(1, 100_000);
    let connection = Connection::open(path).unwrap();
    let series = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < ?1)";
    let run = |sql: &str, values: &[i64]| {
        connection
            .execute(
                &sql.replace("SERIES", series),
                rusqlite::params_from_iter(values),
            )
            .unwrap();
    };
    connection
        .execute_batch(
            "INSERT INTO circulation_policies (id, name) VALUES (1, 'Geral');
             INSERT INTO patron_categories (id, name, enrolment_months)
             VALUES (1, 'Estudante', 12);",
        )
        .unwrap();
    run(
        "SERIES INSERT INTO branches (id, name) SELECT i, printf('Unidade %02d', i) FROM n",
        &[BRANCHES],
    );
    run(
        "SERIES INSERT INTO patrons (id, cardnumber, surname, first_name, phone, email,
                                     branch_id, category_id, enrolled, expires)
         SELECT i, printf('V%06d', i), 'Volume' || (i % 97), 'Leitor ' || i,
                printf('(11) 5555-%04d', i % 10000), printf('leitor%d@example.org', i),
                1 + i % ?2, 1, '2026-01-31', '2027-12-31' FROM n",
        &[patrons, BRANCHES],
    );
    run(
        "SERIES INSERT INTO works (id, title, sort_key)
         SELECT i, printf('Obra de medida %07d', i), printf('obra de medida %07d', i) FROM n",
        &[works],
    );
    run(
        "INSERT INTO instances (id, work_id, title, publisher, date)
         SELECT id, id, title, printf('Editora %03d', id % 500), CAST(1950 + id % 75 AS TEXT)
         FROM works",
        &[],
    );
    run(
        "SERIES INSERT INTO agents (id, kind, heading)
         SELECT i, 1, printf('Autor %06d', i) FROM n",
        &[agents],
    );
    run(
        "INSERT INTO contributions (work_id, position, agent_id, is_primary)
         SELECT id, 0, 1 + id % ?1, 1 FROM works",
        &[agents],
    );
    run(
        "INSERT INTO contributions (work_id, position, agent_id, is_primary)
         SELECT id, 1, 1 + (id * 7) % ?1, 0 FROM works WHERE id % 3 = 0",
        &[agents],
    );
    run(
        "SERIES INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch,
                                   policy_id, call_number, withdrawn, last_seen)
         SELECT i, 1 + (i - 1) / ?2, printf('X%07d', i), 1 + i % ?3, 1 + i % ?3, 1,
                printf('869.3 M%05d', i % 99991), i % 50 = 0,
                CASE WHEN i % 4 = 0 THEN NULL WHEN i % 4 = 1 THEN '2026-01-15'
                     ELSE '2026-06-15' END
         FROM n",
        &[items, ITEMS_PER_INSTANCE, BRANCHES],
    );
    run(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT id, 1 + id % ?1, holding_branch,
                '2026-11-05T10:00:00-03:00[America/Sao_Paulo]',
                CASE WHEN id % 40 = 0 THEN '2026-11-19T23:59:00-03:00[America/Sao_Paulo]'
                     ELSE '2099-01-19T23:59:00-03:00[America/Sao_Paulo]' END, 0
         FROM items WHERE id % 20 = 0",
        &[patrons],
    );
    run(
        "SERIES INSERT INTO returned_loans (item_id, patron_id, branch_id, issued_at, due,
                                            on_site, returned_at, return_branch_id, category_id)
         SELECT CASE WHEN i % 4 = 0 THEN 1 + (i * 31) % (1 + ?2 / 100)
                     ELSE 1 + (i * 7919) % ?2 END,
                1 + i % ?3, 1 + i % ?4,
                date('2025-01-01', '+' || (i % 700) || ' days')
                  || 'T10:00:00-03:00[America/Sao_Paulo]',
                date('2025-01-15', '+' || (i % 700) || ' days')
                  || 'T23:59:00-03:00[America/Sao_Paulo]',
                0,
                date('2025-01-10', '+' || (i % 700) || ' days')
                  || 'T15:00:00-03:00[America/Sao_Paulo]',
                1 + i % ?4, 1
         FROM n",
        &[items * 2, items, patrons, BRANCHES],
    );
}

fn percentile(sorted: &[Duration], hundredths: usize) -> u128 {
    let index = (sorted.len() * hundredths / 100).min(sorted.len().saturating_sub(1));
    sorted.get(index).map_or(0, Duration::as_micros)
}

fn report(kind: &str, items: i64, name: &str, rows: usize, mut times: Vec<Duration>) {
    times.sort_unstable();
    println!(
        "R0\t{kind}\titems={items}\t{name}\trows={rows}\truns={}\tp50_us={}\tp95_us={}",
        times.len(),
        percentile(&times, 50),
        percentile(&times, 95)
    );
}

/// The preview of a query written in SQL, which reads a sample.
fn current_engine(store: &ElzevirStore, items: i64) {
    let preview = "SELECT home_branch_id, count(*) FROM inventory_v1 WHERE withdrawn = :value \
                   GROUP BY home_branch_id ORDER BY home_branch_id";
    let mut times = Vec::new();
    let mut sampled = 0;
    for _ in 0..21 {
        let start = Instant::now();
        sampled = store.inventory_preview(preview, 0).unwrap().sampled;
        times.push(start.elapsed());
    }
    report(
        "current",
        items,
        "sampled preview, Items by branch",
        sampled,
        times,
    );
}

fn compiled(reader: &Connection, kind: &str, items: i64, read: &Read) {
    let steps: Vec<String> = reader
        .prepare(&format!("EXPLAIN QUERY PLAN {}", read.sql))
        .unwrap()
        .query_map(rusqlite::params_from_iter(&read.values), |row| row.get(3))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    println!(
        "R0\tplan\titems={items}\t{}\t{}",
        read.name,
        steps.join(" | ")
    );
    let mut statement = reader.prepare(read.sql).unwrap();
    let mut times = Vec::new();
    let mut rows = 0;
    // A slow read is repeated less: five runs are enough to see its order of magnitude.
    let mut runs = 21;
    while times.len() < runs {
        let start = Instant::now();
        let mut cursor = statement
            .query(rusqlite::params_from_iter(&read.values))
            .unwrap();
        rows = 0;
        while cursor.next().unwrap().is_some() {
            rows += 1;
        }
        let elapsed = start.elapsed();
        if elapsed > Duration::from_secs(1) {
            runs = 5;
        }
        times.push(elapsed);
    }
    report(kind, items, read.name, rows, times);
}

/// The two reads of one month again, with the index by the local day of issue.
fn with_issue_day_index(path: &Path, items: i64) {
    let building = Instant::now();
    Connection::open(path)
        .unwrap()
        .execute_batch(
            "CREATE INDEX returned_loans_by_issue_day
                 ON returned_loans (substr(issued_at, 1, 10));
             CREATE INDEX loans_by_issue_day ON loans (substr(issued_at, 1, 10));
             ANALYZE returned_loans;
             ANALYZE loans;",
        )
        .unwrap();
    println!(
        "R0\tindex\titems={items}\tindex by day of issue built\tms={}",
        building.elapsed().as_millis()
    );
    let reader = read_only(path);
    for (name, sql) in [
        (
            "50 most borrowed Works in one month, with all authors",
            MOST_BORROWED,
        ),
        ("checkouts per weekday in one month", PER_WEEKDAY),
    ] {
        let read = Read {
            name,
            sql,
            values: month(),
        };
        compiled(&reader, "indexed", items, &read);
    }
}

/// Streams every Item as delimited text into a sink, as a full download would.
fn export(reader: &Connection, items: i64) {
    let mut statement = reader.prepare(EXPORT).unwrap();
    let start = Instant::now();
    let mut cursor = statement.query([]).unwrap();
    let mut sink = std::io::sink();
    let (mut rows, mut bytes) = (0_i64, 0_usize);
    while let Some(row) = cursor.next().unwrap() {
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\r\n",
            row.get::<_, i64>(0).unwrap(),
            row.get::<_, String>(1).unwrap(),
            row.get::<_, String>(2).unwrap(),
            row.get::<_, String>(3).unwrap(),
            row.get::<_, Option<String>>(4).unwrap().unwrap_or_default(),
            row.get::<_, String>(5).unwrap()
        );
        bytes += line.len();
        sink.write_all(line.as_bytes()).unwrap();
        rows += 1;
    }
    assert_eq!(rows, items);
    println!(
        "R0\texport\titems={items}\tevery Item with title, first author and branch\trows={rows}\tmb={}\tms={}",
        bytes / 1_000_000,
        start.elapsed().as_millis()
    );
}

/// A read with no useful index is interrupted by a 100 ms deadline in the progress handler.
fn deadline(reader: &mut Connection, items: i64) {
    let limit = Instant::now() + Duration::from_millis(100);
    reader
        .progress_handler(1000, Some(move || Instant::now() >= limit))
        .unwrap();
    let start = Instant::now();
    let outcome: rusqlite::Result<i64> = reader.query_row(
        "SELECT count(*) FROM returned_loans a JOIN returned_loans b
         ON substr(a.issued_at, 1, 10) = substr(b.due, 1, 10)",
        [],
        |row| row.get(0),
    );
    let elapsed = start.elapsed();
    reader.progress_handler(0, None::<fn() -> bool>).unwrap();
    let interrupted = matches!(
        &outcome,
        Err(rusqlite::Error::SqliteFailure(error, _))
            if error.code == rusqlite::ErrorCode::OperationInterrupted
    );
    assert!(interrupted, "the deadline did not interrupt: {outcome:?}");
    println!(
        "R0\tdeadline\titems={items}\tinterrupted after 100 ms deadline\tms={}",
        elapsed.as_millis()
    );
}

/// 2,000 small write transactions alone, then beside a reader that repeats the heaviest
/// report, then beside a reader that holds one snapshot open for the whole run.
fn writer_beside_reads(path: &Path, items: i64) {
    let wal = path.with_extension("db-wal");
    // Each round writes its own date: SQLite does not rewrite a page whose content is unchanged.
    for (mode, seen) in [
        ("alone", "2027-01-01"),
        ("beside repeated reports", "2027-01-02"),
        ("beside one held snapshot", "2027-01-03"),
    ] {
        let stop = AtomicBool::new(false);
        let mut times = std::thread::scope(|scope| {
            let reading = scope.spawn(|| {
                let reader = read_only(path);
                let mut reports = 0_u32;
                match mode {
                    "beside repeated reports" => {
                        let mut statement = reader.prepare(MOST_BORROWED).unwrap();
                        while !stop.load(Ordering::Relaxed) {
                            let mut cursor = statement.query(["0000-01-01", "9999-12-31"]).unwrap();
                            while cursor.next().unwrap().is_some() {}
                            reports += 1;
                        }
                    }
                    "beside one held snapshot" => {
                        let mut statement = reader.prepare(EXPORT).unwrap();
                        let mut cursor = statement.query([]).unwrap();
                        cursor.next().unwrap();
                        while !stop.load(Ordering::Relaxed) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                    _ => {}
                }
                reports
            });
            let writer = Connection::open(path).unwrap();
            writer
                .execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;")
                .unwrap();
            std::thread::sleep(Duration::from_millis(50));
            let mut times = Vec::with_capacity(2000);
            for round in 0..2000_i64 {
                let start = Instant::now();
                writer
                    .execute(
                        "UPDATE items SET last_seen = ?1 WHERE id = ?2",
                        rusqlite::params![seen, 1 + (round * 7919) % items],
                    )
                    .unwrap();
                times.push(start.elapsed());
            }
            let wal_kb = std::fs::metadata(&wal).map_or(0, |file| file.len() / 1000);
            stop.store(true, Ordering::Relaxed);
            let reports = reading.join().unwrap();
            println!("R0\twal\titems={items}\t{mode}\twal_kb={wal_kb}\treports_finished={reports}");
            times
        });
        times.sort_unstable();
        println!(
            "R0\twriter\titems={items}\t{mode}\twrites={}\tp50_us={}\tp95_us={}\tmax_us={}",
            times.len(),
            percentile(&times, 50),
            percentile(&times, 95),
            times.last().unwrap().as_micros()
        );
    }
}
