// SPDX-License-Identifier: GPL-3.0-or-later
//! A statement kept in a connection's cache stays prepared (task 9.9, part c).

use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::StatementStatus;

#[test]
fn a_cached_statement_is_not_prepared_again_on_each_use() {
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    // The statements of a subject, as the search index reads them for every record. The
    // plan of `ORDER BY` looks at the bound values unless the plans are stable, and then
    // each use after the first prepared the statement again.
    let sql = "SELECT id FROM statements
               WHERE parent IS NULL AND subject_kind = ?1 AND subject_id = ?2
               ORDER BY position";
    let reprepared = store
        .readers()
        .read(|connection| {
            for subject in 1..=5_i64 {
                let mut statement = connection.prepare_cached(sql)?;
                let found: Vec<i64> = statement
                    .query_map([2, subject], |row| row.get(0))?
                    .collect::<Result<_, _>>()?;
                assert!(found.is_empty());
            }
            let statement = connection.prepare_cached(sql)?;
            Ok::<_, rusqlite::Error>(statement.get_status(StatementStatus::RePrepare))
        })
        .unwrap();
    assert_eq!(reprepared, 0);
}
