// SPDX-License-Identifier: GPL-3.0-or-later
//! Measurement of card `RS7-01`, recorded in `docs/performance/report-publish-cost.md`: what it
//! costs to copy the relations of the report model to the isolated database of ADR 0009, so
//! that a statement written by an operator can join them.
//!
//! A relation has the fields of its entity and, for each of its relations, the key of the row
//! it leads to. It is read with what the compiler of block reports emits, so the branches and
//! the permissions of the account are already applied. It is copied whole, and then with only
//! the columns a statement reads, to memory and to a temporary file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use elzevir_app::reports::compiler::{
    Access, Bound, FUNCTIONS, Filled, MAIN_CLASS, RESOURCE, YEAR, compile,
};
use elzevir_app::reports::definition::open;
use elzevir_app::reports::model::{Entity, EntityId, Field, Kind, Link, Stored};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{BranchId, Vocabulary};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::functions::FunctionFlags;
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::types::{ToSqlOutput, ValueRef};
use rusqlite::{Connection, params_from_iter};

use super::{BRANCHES, TODAY, read_only, seed, sizes};

/// Where the isolated database keeps its pages.
#[derive(Clone, Copy)]
enum Kept {
    Memory,
    /// A temporary file SQLite removes from its folder as soon as it opens it.
    File,
}

const KEPT: [(Kept, &str); 2] = [(Kept::Memory, "memory"), (Kept::File, "file")];

/// Questions an operator would write, each over the relations it names.
const QUESTIONS: [(&str, &str); 7] = [
    (
        "Items by branch",
        "SELECT b.name, count(*) FROM item i JOIN branch b ON b.id = i.home_branch
         WHERE i.withdrawn = 0 GROUP BY b.name ORDER BY b.name",
    ),
    (
        "every Item with title and author, first 100",
        "SELECT i.barcode, i.call_number, w.title, a.heading
         FROM item i JOIN instance n ON n.id = i.instance JOIN work w ON w.id = n.work
         LEFT JOIN agent a ON a.id = w.primary_agent
         ORDER BY w.title, i.id LIMIT 100",
    ),
    (
        "loans of one month, by day",
        "SELECT issued_on, count(*) FROM loan
         WHERE issued_on BETWEEN '2026-03-01' AND '2026-03-31' GROUP BY issued_on ORDER BY issued_on",
    ),
    (
        "50 most lent Works",
        "SELECT w.title, count(*) AS lent
         FROM loan l JOIN item i ON i.id = l.item JOIN instance n ON n.id = i.instance
         JOIN work w ON w.id = n.work
         GROUP BY w.id ORDER BY lent DESC, w.id LIMIT 50",
    ),
    (
        "overdue Items with the patron, first 100",
        "SELECT p.name, p.phone, i.barcode, l.due_on
         FROM loan l JOIN patron p ON p.id = l.patron JOIN item i ON i.id = l.item
         WHERE l.open = 1 AND l.due_on < '2026-12-21' ORDER BY l.due_on, l.id LIMIT 100",
    ),
    (
        "Items never lent",
        "SELECT count(*) FROM item i LEFT JOIN loan l ON l.item = i.id WHERE l.id IS NULL",
    ),
    (
        "Works with more than one contribution",
        "SELECT count(*) FROM (SELECT work FROM contribution GROUP BY work HAVING count(*) > 1)",
    ),
];

#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn published_relations_cost() {
    for items in sizes() {
        let data = tempfile::tempdir().unwrap();
        let path = data.path().join("elzevir.db");
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        seed(&path, items);
        fill_lists(&path);
        // Opening refreshes the planner's statistics, as after a bulk import (T-MED-03).
        ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler)
            .unwrap()
            .shutdown()
            .unwrap();
        let reader = reader(&path);
        for id in EntityId::ALL {
            for (kept, name) in KEPT {
                let entity = id.entity();
                let all = columns(entity).into_iter().collect();
                let copy = Copied::new(&reader, kept, &BTreeMap::from([(entity.name, all)]));
                let every = match id {
                    EntityId::Item => Some(items),
                    EntityId::Loan => Some(items * 2 + items / 20),
                    _ => None,
                };
                let whole = every.is_none_or(|every| usize::try_from(every) == Ok(copy.rows));
                assert!(whole, "{} was not copied whole", entity.name);
                println!(
                    "RS7-01\trelation\titems={items}\t{}\t{name}\tcolumns={}\t{copy}",
                    entity.name,
                    columns(entity).len(),
                );
            }
        }
        for (question, sql) in QUESTIONS {
            let read = read_by(sql);
            for (kept, name) in KEPT {
                let mut copy = Copied::new(&reader, kept, &read);
                let (rows, ms, steps) = answer(&mut copy.db, sql);
                println!(
                    "RS7-01\tquestion\titems={items}\t{question}\t{name}\trelations={}\tcolumns={}\t{copy}\tanswer_ms={ms}\tthousand_steps={steps}\tlines={rows}",
                    read.len(),
                    read.values().map(BTreeSet::len).sum::<usize>(),
                );
            }
        }
    }
}

/// What the library of the other measurements lacks, so that every relation has rows: a Hub for
/// 10 Works, two subjects and a language for each Work, a related Work for one in 20, and two
/// identifiers for each Instance.
fn fill_lists(path: &Path) {
    Connection::open(path)
        .unwrap()
        .execute_batch(&format!(
            "INSERT OR IGNORE INTO terms (vocabulary, code, label) VALUES ({language}, 'por', 'Português');
             INSERT INTO hubs (id, title) SELECT id, title FROM works WHERE id % 10 = 0;
             UPDATE works SET hub_id = id - id % 10 WHERE id >= 10;
             INSERT INTO subjects (id, kind, heading)
                 SELECT id / 5, 1, printf('Assunto %07d -- Brasil', id) FROM works WHERE id % 5 = 0;
             INSERT INTO work_subjects (work_id, position, subject_id)
                 SELECT w.id, p.value, 1 + (w.id * (7 + p.value)) % (SELECT count(*) FROM subjects)
                 FROM works w, json_each('[0, 1]') p;
             INSERT INTO work_languages (work_id, position, language)
                 SELECT id, 0, (SELECT id FROM terms WHERE vocabulary = {language} AND code = 'por')
                 FROM works;
             INSERT INTO work_relations (work_id, position, kind, related_work_id)
                 SELECT id, 0, 1, id - 1 FROM works WHERE id % 20 = 0;
             INSERT INTO instance_identifiers (instance_id, position, kind, value)
                 SELECT n.id, p.value, 1, printf('978%010d', n.id * 2 + p.value)
                 FROM instances n, json_each('[0, 1]') p;",
            language = Vocabulary::Language.code(),
        ))
        .unwrap();
}

/// Every column of a relation: its fields, then the row each of its relations leads to.
fn columns(entity: &Entity) -> Vec<&'static str> {
    let fields = entity.fields.iter().map(|field| field.name);
    fields
        .chain(entity.relations.iter().map(|relation| relation.name))
        .collect()
}

/// The columns that identify a row, as they are published: the key of an entry of a list is
/// the row it belongs to, by its relation, and its position.
fn key(entity: &Entity) -> Vec<&'static str> {
    (entity.key.iter())
        .map(|column| {
            (entity.relations.iter())
                .find(|relation| relation.link == Link::Column(column))
                .map_or(*column, |relation| relation.name)
        })
        .collect()
}

fn storage(field: Option<&Field>) -> &'static str {
    match field.map(|field| field.kind) {
        Some(Kind::Text | Kind::CallNumber | Kind::Date | Kind::Moment | Kind::Coded(_)) => "TEXT",
        _ => "INTEGER",
    }
}

/// The empty table of a relation with these columns and those of its key.
fn create(db: &Connection, entity: &Entity, only: &BTreeSet<&'static str>) -> Vec<&'static str> {
    let key = key(entity);
    let kept: Vec<_> = (columns(entity).into_iter())
        .filter(|column| only.contains(column) || key.contains(column))
        .collect();
    let columns: Vec<_> = (kept.iter())
        .map(|column| format!("{column} {}", storage(entity.field(column))))
        .collect();
    let rowid = if key.len() == 1 { "" } else { " WITHOUT ROWID" };
    db.execute_batch(&format!(
        "CREATE TABLE {}({}, PRIMARY KEY ({})){rowid}",
        entity.name,
        columns.join(", "),
        key.join(", ")
    ))
    .unwrap();
    kept
}

/// The columns this statement reads of each relation, as SQLite reports them while it prepares
/// it over empty relations. No row is copied before that, and no text is analyzed.
fn read_by(sql: &str) -> BTreeMap<&'static str, BTreeSet<&'static str>> {
    let mut db = Connection::open_in_memory().unwrap();
    for id in EntityId::ALL {
        create(
            &db,
            id.entity(),
            &columns(id.entity()).into_iter().collect(),
        );
    }
    let read: Arc<Mutex<BTreeSet<(String, String)>>> = Arc::default();
    let seen = Arc::clone(&read);
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        if let AuthAction::Read {
            table_name,
            column_name,
        } = ctx.action
        {
            seen.lock()
                .unwrap()
                .insert((table_name.to_owned(), column_name.to_owned()));
        }
        Authorization::Allow
    }))
    .unwrap();
    drop(db.prepare(sql).unwrap());
    let read = read.lock().unwrap();
    let mut relations = BTreeMap::new();
    for entity in EntityId::ALL.map(EntityId::entity) {
        let of = |column: &str| read.contains(&(entity.name.to_owned(), column.to_owned()));
        let columns: BTreeSet<_> = columns(entity)
            .into_iter()
            .filter(|name| of(name))
            .collect();
        // Rows that are only counted are reported with no column.
        if !columns.is_empty() || of("") {
            relations.insert(entity.name, columns);
        }
    }
    relations
}

/// Relations copied, and what it cost.
struct Copied {
    db: Connection,
    rows: usize,
    ms: u128,
    bytes: i64,
    /// What the process grew by at its highest point, in kilobytes.
    grown: u64,
}

impl std::fmt::Display for Copied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "rows={}\tcopy_ms={}\tkb={}\tpeak_growth_mb={}",
            self.rows,
            self.ms,
            self.bytes / 1024,
            self.grown / 1024
        )
    }
}

impl Copied {
    fn new(
        reader: &Connection,
        kept: Kept,
        relations: &BTreeMap<&'static str, BTreeSet<&'static str>>,
    ) -> Self {
        // Asks the kernel to forget the highest size so far.
        std::fs::write("/proc/self/clear_refs", "5").unwrap();
        let before = memory("VmRSS:");
        let start = Instant::now();
        let mut db = match kept {
            Kept::Memory => Connection::open_in_memory().unwrap(),
            Kept::File => Connection::open("").unwrap(),
        };
        db.execute_batch("PRAGMA journal_mode = OFF; PRAGMA synchronous = OFF;")
            .unwrap();
        let mut rows = 0;
        for id in EntityId::ALL {
            if let Some(only) = relations.get(id.entity().name) {
                rows += copy(reader, &mut db, id, only);
            }
        }
        let ms = start.elapsed().as_millis();
        let pragma = |name: &str| -> i64 {
            db.query_row(&format!("PRAGMA {name}"), [], |row| row.get(0))
                .unwrap()
        };
        let bytes = pragma("page_count") * pragma("page_size");
        let grown = memory("VmHWM:").saturating_sub(before);
        Self {
            db,
            rows,
            ms,
            bytes,
            grown,
        }
    }
}

fn copy(
    reader: &Connection,
    db: &mut Connection,
    id: EntityId,
    only: &BTreeSet<&'static str>,
) -> usize {
    let entity = id.entity();
    let kept = create(db, entity, only);
    let shown: Vec<_> = (kept.iter())
        .map(|column| {
            let path = match entity.relation(column) {
                Some(relation) => format!("{column}.{}", relation.target.entity().identifier()),
                None => (*column).to_owned(),
            };
            serde_json::json!({ "field": path })
        })
        .collect();
    let body = serde_json::json!({
        "version": 2, "entity": id, "show": {"rows": {"columns": shown}}
    });
    let report = open(&body.to_string()).unwrap();
    let filled = Filled {
        report: &report,
        answers: &[],
        today: TODAY.parse().unwrap(),
        funds: elzevir_domain::acquisitions::totals::FundValues::default(),
    };
    let branches: Vec<_> = (1..=BRANCHES).map(BranchId).collect();
    let access = Access {
        branches: &branches,
        permissions: &Permission::ALL.into_iter().collect(),
        // The collection of this measure has no fund.
        funds: &[],
    };
    let statement = compile(filled, access).unwrap().lines(0, u64::MAX);
    // A copy needs no order. What is in one table comes in the order of its key for free; what
    // is in several would be sorted, so that part is left out, and its two values with it.
    let sql = match entity.stored {
        Stored::Table(_) => statement.sql.as_str(),
        Stored::Arms(_) => {
            let (unsorted, _) = statement.sql.rsplit_once("\nORDER BY").unwrap();
            unsorted
        }
    };
    let mut lines = reader.prepare(sql).unwrap();
    let values = (statement.values.iter()).take(lines.parameter_count());
    let mut lines = lines
        .query(params_from_iter(values.map(|value| {
            ToSqlOutput::Borrowed(match value {
                Bound::Integer(number) => ValueRef::Integer(*number),
                Bound::Text(text) => ValueRef::Text(text.as_bytes()),
            })
        })))
        .unwrap();
    let tx = db.transaction().unwrap();
    let mut rows = 0;
    {
        let places = vec!["?"; kept.len()].join(", ");
        let mut insert = tx
            .prepare(&format!("INSERT INTO {} VALUES ({places})", entity.name))
            .unwrap();
        while let Some(line) = lines.next().unwrap() {
            for place in 0..kept.len() {
                let cell = ToSqlOutput::Borrowed(line.get_ref(place).unwrap());
                insert.raw_bind_parameter(place + 1, cell).unwrap();
            }
            insert.raw_execute().unwrap();
            rows += 1;
        }
    }
    tx.commit().unwrap();
    rows
}

/// The lines of an answer, how long it took, and the steps of the virtual machine it took, in
/// thousands: the preview of ADR 0009 stops at 100.
fn answer(db: &mut Connection, sql: &str) -> (usize, u128, u64) {
    let steps = Arc::new(AtomicU64::new(0));
    let count_steps = Arc::clone(&steps);
    db.progress_handler(
        1000,
        Some(move || {
            count_steps.fetch_add(1, Ordering::Relaxed);
            false
        }),
    )
    .unwrap();
    let start = Instant::now();
    let mut statement = db.prepare(sql).unwrap();
    let mut lines = statement.query([]).unwrap();
    let mut count = 0;
    while lines.next().unwrap().is_some() {
        count += 1;
    }
    (
        count,
        start.elapsed().as_millis(),
        steps.load(Ordering::Relaxed),
    )
}

/// A read connection with the functions a compiled report uses, as the store lends them.
fn reader(path: &Path) -> Connection {
    let db = read_only(path);
    let pure = FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC;
    for (name, rule) in FUNCTIONS {
        db.create_scalar_function(name, 1, pure, move |given| {
            Ok(given.get::<Option<String>>(0)?.map(|text| rule(&text)))
        })
        .unwrap();
    }
    for (name, lists, rule) in RESOURCE {
        db.create_scalar_function(name, i32::try_from(lists).unwrap(), pure, move |given| {
            let words: Vec<_> = (0..given.len())
                .map(|at| {
                    given
                        .get::<Option<String>>(at)
                        .map(Option::unwrap_or_default)
                })
                .collect::<rusqlite::Result<_>>()?;
            Ok(rule(&words.iter().map(String::as_str).collect::<Vec<_>>()))
        })
        .unwrap();
    }
    for (name, rule) in [YEAR, MAIN_CLASS] {
        db.create_scalar_function(name, 1, pure, move |given| {
            Ok(given.get::<Option<String>>(0)?.and_then(|text| rule(&text)))
        })
        .unwrap();
    }
    db
}

/// A size of this process, in kilobytes, by its name in `/proc/self/status`.
fn memory(name: &str) -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix(name))
        .unwrap();
    line.trim().trim_end_matches(" kB").parse().unwrap()
}
