// SPDX-License-Identifier: GPL-3.0-or-later
//! Statements kept prepared on their connection (task 9.9): `Connection::execute` and
//! `Connection::query_row` parse their SQL again on every call, which was half of the
//! writer's time in a MARC import. The writer runs the same few statements for every
//! record, so the hot paths use these instead, from the connection's statement cache.

use rusqlite::{Connection, Params, Row};

/// The capacity of the writer connection's statement cache: room for every statement an
/// import runs per record, so none is parsed twice (the default, 16, is too small).
pub(crate) const WRITER_STATEMENTS: usize = 512;

/// `execute` and `query_row` over the connection's cache of prepared statements.
pub(crate) trait CachedStatements {
    /// Runs `sql` with `params`, as `Connection::execute`, preparing it once.
    fn execute_cached<P: Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize>;

    /// The first row of `sql` with `params`, as `Connection::query_row`, preparing it once.
    fn query_row_cached<T, P, F>(&self, sql: &str, params: P, read: F) -> rusqlite::Result<T>
    where
        P: Params,
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>;
}

impl CachedStatements for Connection {
    fn execute_cached<P: Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize> {
        self.prepare_cached(sql)?.execute(params)
    }

    fn query_row_cached<T, P, F>(&self, sql: &str, params: P, read: F) -> rusqlite::Result<T>
    where
        P: Params,
        F: FnOnce(&Row<'_>) -> rusqlite::Result<T>,
    {
        self.prepare_cached(sql)?.query_row(params, read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cached_statements_answer_as_the_uncached_ones() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch("CREATE TABLE names (id INTEGER PRIMARY KEY, name TEXT UNIQUE)")
            .unwrap();
        for name in ["a", "b", "a"] {
            connection
                .execute_cached(
                    "INSERT INTO names (name) VALUES (?1) ON CONFLICT (name) DO NOTHING",
                    [name],
                )
                .unwrap();
        }
        let id: i64 = connection
            .query_row_cached("SELECT id FROM names WHERE name = ?1", ["b"], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(id, 2);
        let missing =
            connection.query_row_cached("SELECT id FROM names WHERE name = ?1", ["c"], |row| {
                row.get::<_, i64>(0)
            });
        assert_eq!(missing, Err(rusqlite::Error::QueryReturnedNoRows));
    }
}
