// SPDX-License-Identifier: GPL-3.0-or-later
//! Staff SQL is prepared only on a disposable, in-memory analytical database.

use std::time::{Duration, Instant};

use elzevir_app::reports::catalog::{INTEGER_AGGREGATES, InventorySource};
use elzevir_app::reports::studio::{Cell, Definition, Field, PageCursor, Preview, PreviewError};
use rusqlite::hooks::{AuthAction, AuthContext, Authorization};
use rusqlite::limits::Limit;
use rusqlite::types::ValueRef;
use rusqlite::{Connection, Error, PrepFlags, Result};

type SourceRow = Vec<Option<i64>>;

const SOURCE_LIMIT: usize = 1000;
const ROW_LIMIT: usize = 100;
const BYTE_LIMIT: usize = 128 * 1024;
const SCALAR_FUNCTIONS: [&str; 4] = ["coalesce", "nullif", "abs", "round"];

fn allowed_function(name: &str) -> bool {
    INTEGER_AGGREGATES
        .iter()
        .chain(&SCALAR_FUNCTIONS)
        .any(|allowed| name.eq_ignore_ascii_case(allowed))
}

/// One fixed read, complete before creating the isolated connection. The sentinel
/// distinguishes an exact 1,000-row population from a sample.
pub(super) fn sample_after(
    db: &Connection,
    source: InventorySource,
    after: Option<PageCursor>,
) -> Result<Vec<SourceRow>> {
    let projection = match source {
        InventorySource::Inventory => "SELECT e.id, e.instance_id, e.home_branch, e.holding_branch, e.withdrawn FROM items e",
        InventorySource::Bibliographic => "SELECT e.id, e.instance_id, e.home_branch, e.holding_branch, e.withdrawn, n.work_id, w.hub_id
            FROM items e JOIN instances n ON n.id=e.instance_id JOIN works w ON w.id=n.work_id",
        InventorySource::Works => "SELECT e.id, e.hub_id, EXISTS(
            SELECT 1 FROM instances n JOIN items i ON i.instance_id=n.id WHERE n.work_id=e.id)
            FROM works e",
        InventorySource::Instances => "SELECT e.id, e.work_id, w.hub_id,
            EXISTS(SELECT 1 FROM items i WHERE i.instance_id=e.id)
            FROM instances e JOIN works w ON w.id=e.work_id",
        InventorySource::Contributions => "SELECT e.work_id, e.position, e.agent_id, e.role, e.is_primary FROM contributions e",
    };
    let (order, seek) = if source == InventorySource::Contributions {
        (
            "e.work_id, e.position",
            " WHERE (e.work_id, e.position) > (?1, ?2)",
        )
    } else {
        ("e.id", " WHERE e.id > ?1")
    };
    let range = if after.is_some() { seek } else { "" };
    let mut stmt = db.prepare(&format!("{projection}{range} ORDER BY {order} LIMIT 1001"))?;
    let params = after
        .into_iter()
        .flat_map(|cursor| std::iter::once(cursor.id).chain(cursor.position));
    stmt.query_map(rusqlite::params_from_iter(params), |row| {
        (0..source.fields().len())
            .map(|index| row.get(index))
            .collect()
    })?
    .collect()
}

/// Keep the WAL read transaction only while preparing the file. Dropping it on
/// any exit releases the snapshot, including when the visitor cancels the export.
pub(super) fn visit_snapshot(
    source: &mut Connection,
    definition: &Definition,
    value: i64,
    visit: &mut dyn FnMut(&Preview, bool) -> Result<(), PreviewError>,
) -> Result<(), PreviewError> {
    let relation = InventorySource::for_version(definition.version).ok_or(PreviewError::Refused)?;
    let snapshot = source
        .transaction()
        .map_err(|_| PreviewError::Unavailable)?;
    let mut after = None;
    loop {
        let items =
            sample_after(&snapshot, relation, after).map_err(|_| PreviewError::Unavailable)?;
        let (page, next) = block_page(&items, definition.clone(), value)?;
        visit(&page, next.is_none())?;
        if next.is_none() {
            return Ok(());
        }
        after = next;
    }
}

/// Carry the source row key even when the librarian projects only nonunique fields.
pub(super) fn block_page(
    items: &[SourceRow],
    mut definition: Definition,
    value: i64,
) -> Result<(Preview, Option<PageCursor>), PreviewError> {
    if definition.columns.is_empty() {
        return Err(PreviewError::Refused);
    }
    let source = InventorySource::for_version(definition.version).ok_or(PreviewError::Refused)?;
    let visible = definition.columns.len();
    let mut key_indices = Vec::new();
    for field in source.row_key() {
        let index = definition
            .columns
            .iter()
            .position(|column| column == field)
            .unwrap_or_else(|| {
                definition.columns.push(*field);
                definition.columns.len() - 1
            });
        key_indices.push(index);
    }
    let query = definition.sql().ok_or(PreviewError::Refused)?;
    let mut result = preview(items, &query, value).map_err(|_| PreviewError::Refused)?;
    let next = if result.partial_result {
        let last = result.rows.last().ok_or(PreviewError::Unavailable)?;
        Some(page_cursor(source, |i| {
            match last.get(*key_indices.get(i)?)? {
                Some(Cell::Integer(value)) => Some(*value),
                _ => None,
            }
        })?)
    } else if result.partial_source {
        let last = items
            .get(SOURCE_LIMIT - 1)
            .ok_or(PreviewError::Unavailable)?;
        Some(page_cursor(source, |i| last.get(i).copied().flatten())?)
    } else {
        None
    };
    result.columns.truncate(visible);
    for row in &mut result.rows {
        row.truncate(visible);
    }
    Ok((result, next))
}

fn page_cursor(
    source: InventorySource,
    key: impl Fn(usize) -> Option<i64>,
) -> Result<PageCursor, PreviewError> {
    let id = key(0).ok_or(PreviewError::Unavailable)?;
    let position = if source.row_key().len() == 2 {
        Some(key(1).ok_or(PreviewError::Unavailable)?)
    } else {
        None
    };
    Ok(PageCursor { id, position })
}

fn authorize(source: InventorySource, ctx: AuthContext<'_>) -> Authorization {
    let allowed = match ctx.action {
        AuthAction::Select => true,
        AuthAction::Read {
            table_name,
            column_name,
        } if table_name == source.name() => {
            // SQLite uses an empty column for count(*).
            column_name.is_empty() || source.field(column_name).is_some()
        }
        AuthAction::Function { function_name } => allowed_function(function_name),
        _ => false,
    };
    if allowed {
        Authorization::Allow
    } else {
        Authorization::Deny
    }
}

fn isolate(source: InventorySource, items: &[SourceRow]) -> Result<Connection> {
    let mut db = Connection::open_in_memory()?;
    let name = source.name();
    let columns = source
        .fields()
        .iter()
        .copied()
        .map(|field| {
            let constraint = if field.nullable() { "" } else { "NOT NULL" };
            format!("{} {} {constraint}", field.name(), Field::SQL_TYPE)
        })
        .collect::<Vec<_>>()
        .join(", ");
    let key = source.key_sql();
    db.execute_batch(&format!(
        "PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;
        CREATE TABLE {name}({columns}, PRIMARY KEY ({key})) STRICT"
    ))?;
    {
        let tx = db.transaction()?;
        {
            let parameters = vec!["?"; source.fields().len()].join(",");
            let mut insert = tx.prepare(&format!("INSERT INTO {name} VALUES ({parameters})"))?;
            for row in items.iter().take(SOURCE_LIMIT) {
                insert.execute(rusqlite::params_from_iter(row))?;
            }
        }
        tx.commit()?;
    }
    db.execute_batch("PRAGMA query_only=ON")?;
    for (limit, n) in [
        (Limit::SQLITE_LIMIT_LENGTH, 4096),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 4096),
        (Limit::SQLITE_LIMIT_COLUMN, 16),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 24),
        (Limit::SQLITE_LIMIT_COMPOUND_SELECT, 4),
        (Limit::SQLITE_LIMIT_VDBE_OP, 2000),
        (Limit::SQLITE_LIMIT_VARIABLE_NUMBER, 1),
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_PARSER_DEPTH, 64),
    ] {
        db.set_limit(limit, n)?;
    }
    db.authorizer(Some(move |ctx: AuthContext<'_>| authorize(source, ctx)))?;
    let deadline = Instant::now() + Duration::from_millis(250);
    let mut ticks = 0;
    db.progress_handler(
        100,
        Some(move || {
            ticks += 1;
            ticks >= 1000 || Instant::now() >= deadline
        }),
    )?;
    Ok(db)
}

// Accept one SELECT over exactly one versioned inventory source.
// This conservative vocabulary also caps preparation complexity before SQLite runs.
// SQLite validates the syntax and independently enforces the isolated read policy.
pub(super) fn sql_source(sql: &str) -> Option<InventorySource> {
    if sql.len() > 4096 || !sql.is_ascii() || sql.contains("--") {
        return None;
    }
    let mut selects = 0;
    let mut source = None;
    let mut fields = Vec::new();
    let mut tokens = 0;
    let mut chars = sql.as_bytes();
    while let Some((&first, rest)) = chars.split_first() {
        if first.is_ascii_alphanumeric() || first == b'_' {
            let len = chars
                .iter()
                .take_while(|c| c.is_ascii_alphanumeric() || **c == b'_')
                .count();
            let (word, tail) = chars.split_at(len);
            let identifier = std::str::from_utf8(word).ok()?;
            if identifier.eq_ignore_ascii_case("select") {
                selects += 1;
            } else if let Some(relation) = InventorySource::from_name(identifier) {
                if source.replace(relation).is_some() {
                    return None;
                }
            } else if let Some(field) = InventorySource::ALL
                .iter()
                .find_map(|s| s.field(identifier))
            {
                fields.push(field);
            } else if !word.iter().all(u8::is_ascii_digit)
                && !allowed_function(identifier)
                && ![
                    "from", "where", "as", "order", "group", "by", "having", "asc", "desc", "and",
                    "or", "not", "is", "null", "limit", "distinct", "case", "when", "then", "else",
                    "end", "between", "value",
                ]
                .iter()
                .any(|allowed| identifier.eq_ignore_ascii_case(allowed))
            {
                return None;
            }
            chars = tail;
        } else {
            if !first.is_ascii_whitespace() && !b"(),:=<>!+-*.;".contains(&first) {
                return None;
            }
            chars = rest;
        }
        if !first.is_ascii_whitespace() {
            tokens += 1;
        }
    }
    source.filter(|relation| {
        selects == 1
            && tokens <= 256
            && fields.iter().all(|field| relation.fields().contains(field))
    })
}

pub(super) fn accepts_sql(sql: &str) -> bool {
    preview(&[], sql, 0).is_ok()
}

pub(super) fn preview(items: &[SourceRow], sql: &str, value: i64) -> Result<Preview> {
    let source = sql_source(sql).ok_or(Error::InvalidQuery)?;
    let db = isolate(source, items)?;
    let mut stmt = db.prepare_with_flags(sql.trim(), PrepFlags::SQLITE_PREPARE_NO_VTAB)?;
    if !stmt.readonly() || stmt.is_explain() != 0 || stmt.column_count() == 0 {
        return Err(Error::InvalidQuery);
    }
    if stmt.parameter_count() != 0 {
        if stmt.parameter_name(1) != Some(":value") {
            return Err(Error::InvalidQuery);
        }
        stmt.raw_bind_parameter(1, value)?;
    }
    let columns: Vec<_> = stmt.column_names().map(str::to_owned).collect();
    let mut bytes = columns.iter().map(String::len).sum::<usize>();
    let mut query = stmt.raw_query();
    let mut rows = Vec::new();
    let mut partial_result = false;
    while let Some(row) = query.next()? {
        if rows.len() == ROW_LIMIT {
            partial_result = true;
            break;
        }
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..columns.len() {
            let cell = match row.get_ref(index)? {
                ValueRef::Null => None,
                ValueRef::Integer(number) => Some(Cell::Integer(number)),
                ValueRef::Real(number) if number.is_finite() => Some(Cell::Real(number)),

                ValueRef::Text(text) => Some(Cell::Text(
                    std::str::from_utf8(text)
                        .map_err(|_| Error::InvalidQuery)?
                        .to_owned(),
                )),
                ValueRef::Real(_) | ValueRef::Blob(_) => return Err(Error::InvalidQuery),
            };
            bytes += match &cell {
                Some(Cell::Text(s)) => s.len(),
                Some(_) => 24,
                None => 0,
            };
            if bytes > BYTE_LIMIT {
                return Err(Error::InvalidQuery);
            }
            cells.push(cell);
        }
        rows.push(cells);
    }
    Ok(Preview {
        columns,
        rows,
        sampled: items.len().min(SOURCE_LIMIT),
        partial_source: items.len() > SOURCE_LIMIT,
        partial_result,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connection_itself_enforces_the_boundary() {
        let db = isolate(
            InventorySource::Inventory,
            &[[1, 2, 3, 3, 0].map(Some).to_vec()],
        )
        .unwrap();
        for statement in [
            "PRAGMA user_version",
            "SELECT name FROM sqlite_schema",
            "DELETE FROM inventory_v1",
            "BEGIN",
            "SELECT random()",
        ] {
            assert!(db.prepare(statement).is_err(), "{statement}");
        }
        let permitted = db
            .query_row("SELECT count(*) FROM inventory_v1", [], |r| {
                r.get::<_, i64>(0)
            })
            .unwrap();
        assert_eq!(permitted, 1);
    }

    #[test]
    fn computation_budget_interrupts_only_its_disposable_connection() {
        let rows: Vec<_> = (1..=1000)
            .map(|id| [id, 1, 1, 1, 0].map(Some).to_vec())
            .collect();
        let db = isolate(InventorySource::Inventory, &rows).unwrap();
        // Drive the VM with trusted fixture SQL to test the inner execution budget
        // independently of the smaller vocabulary of the public editor.
        let result = db.query_row(
            "SELECT sum(a.withdrawn+b.withdrawn) FROM inventory_v1 a,inventory_v1 b",
            [],
            |r| r.get::<_, i64>(0),
        );
        assert!(
            matches!(result,Err(Error::SqliteFailure(err,_)) if err.code==rusqlite::ErrorCode::OperationInterrupted)
        );
        assert_eq!(
            preview(&rows, "SELECT count(*) FROM inventory_v1", 0)
                .unwrap()
                .rows
                .len(),
            1
        );
    }
}

#[cfg(test)]
mod paging_tests {
    use super::*;
    use elzevir_app::reports::studio::Predicate;

    #[test]
    fn full_export_keeps_one_snapshot_across_writes_and_releases_it_on_exit() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("inventory.db");
        let writer = Connection::open(&path).unwrap();
        writer.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
             WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<202)
             INSERT INTO items SELECT n,17,2,2,0 FROM ids",
        ).unwrap();
        let pool = crate::ReadPool::open(&path, std::num::NonZeroUsize::MIN).unwrap();
        let mut reader = pool.export_reader().unwrap();
        let definition = Definition {
            version: 1,
            columns: vec![Field::ItemId],
            filter: Some(Predicate::Equal(Field::Withdrawn)),
        };
        let mut ids = Vec::new();
        visit_snapshot(&mut reader, &definition, 0, &mut |page, last| {
            if ids.is_empty() {
                assert!(!last);
                writer
                    .execute_batch(
                        "BEGIN;
                     UPDATE items SET withdrawn=1 WHERE id=150;
                     DELETE FROM items WHERE id=201;
                     INSERT INTO items VALUES(203,17,2,2,0);
                     COMMIT;",
                    )
                    .unwrap();
                let flag: i64 = pool
                    .read(|db| {
                        db.query_row("SELECT withdrawn FROM items WHERE id=150", [], |r| r.get(0))
                    })
                    .unwrap();
                assert_eq!(flag, 1);
            }
            ids.extend(page.rows.iter().map(|row| row[0].clone()));
            Ok(())
        })
        .unwrap();
        let expected = |id| Some(Cell::Integer(id));
        assert_eq!(ids, (1..=202).map(expected).collect::<Vec<_>>());
        ids.clear();
        visit_snapshot(&mut reader, &definition, 0, &mut |page, _| {
            ids.extend(page.rows.iter().map(|row| row[0].clone()));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            ids,
            (1..=203)
                .filter(|id| ![150, 201].contains(id))
                .map(expected)
                .collect::<Vec<_>>()
        );
        let stopped = visit_snapshot(&mut reader, &definition, 0, &mut |_, last| {
            assert!(!last);
            Err(PreviewError::Refused)
        });
        assert!(matches!(stopped, Err(PreviewError::Refused)));
        assert!(reader.is_autocommit());
        let busy: i64 = writer
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| r.get(0))
            .unwrap();
        assert_eq!(busy, 0);
    }

    #[test]
    fn live_pages_cross_empty_chunks_and_keep_repeated_projection_values() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY, instance_id, home_branch, holding_branch, withdrawn);
            WITH RECURSIVE ids(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM ids WHERE n<1230)
            INSERT INTO items SELECT n*2,17,2,2,n>1000 FROM ids").unwrap();
        let definition = Definition {
            version: 1,
            columns: vec![Field::InstanceId],
            filter: Some(Predicate::Equal(Field::Withdrawn)),
        };
        let mut after = None;
        for (size, expected_cursor) in [
            (0, Some(2000)),
            (100, Some(2200)),
            (100, Some(2400)),
            (30, None),
        ] {
            let items = sample_after(&db, InventorySource::Inventory, after).unwrap();
            let (page, next) = block_page(&items, definition.clone(), 1).unwrap();
            assert_eq!(page.columns, ["instance_id"]);
            assert_eq!(page.rows, vec![vec![Some(Cell::Integer(17))]; size]);
            assert_eq!(
                next,
                expected_cursor.map(|id| PageCursor { id, position: None })
            );
            after = next;
        }
    }
}
