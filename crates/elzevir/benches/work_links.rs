// SPDX-License-Identifier: GPL-3.0-or-later
//! Compare Work link indexes through the real bounded Studio preview.
//! Run with `cargo bench -p elzevir --bench work_links`.
#![expect(
    clippy::unwrap_used,
    reason = "benchmark fixture errors must fail the run"
)]

use std::time::Duration;

use criterion::{Criterion, SamplingMode};
use elzevir_app::reports::ReportReader;
use elzevir_app::reports::studio::Cell;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;
use tempfile::TempDir;

const BY_TARGET: &str = "SELECT count(*) FROM works_v1 WHERE has_any_related_work(work_id,1001)";
const BY_KIND: &str = "SELECT count(*) FROM works_v1 WHERE has_work_relation(work_id,1001,:value)";
const ANY_TARGET: &str =
    "SELECT count(*) FROM works_v1 WHERE has_any_relation_kind(work_id,:value)";

fn catalog(directory: &TempDir, index: &str, copies: i64) -> ElzevirStore {
    let path = directory.path().join("catalog.db");
    let open = || ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    open().shutdown().unwrap();
    // Replace indexes only in this offline synthetic catalog. All layouts use
    // exactly the same 1,000 source Works and a target just outside the sample.
    {
        let db = Connection::open(&path).unwrap();
        db.execute_batch(
            "PRAGMA foreign_keys=ON;
             WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<1001)
             INSERT INTO works(id,title) SELECT n,'Synthetic' FROM seq;",
        )
        .unwrap();
        db.execute_batch(index).unwrap();
        db.execute(
            "WITH RECURSIVE seq(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM seq WHERE n+1<?1)
             INSERT INTO work_relations(work_id,position,kind,related_work_id)
             SELECT 1+n/?2,n%?2,1,1001 FROM seq",
            [1000 * copies, copies],
        )
        .unwrap();
    }
    open()
}

fn main() {
    // Do not build fixtures during nextest discovery.
    if !std::env::args().any(|arg| arg == "--bench") {
        return;
    }
    let mut criterion = Criterion::default().configure_from_args();
    for copies in [1, 1000] {
        let mut group = criterion.benchmark_group(format!("links per Work/{copies}"));
        group.sampling_mode(SamplingMode::Flat);
        group.sample_size(10);
        group.warm_up_time(Duration::from_millis(500));
        group.measurement_time(Duration::from_secs(2));
        for (layout, index) in [
            (
                "target",
                "DROP INDEX work_relations_by_kind;
                 DROP INDEX work_relations_by_related;
                 CREATE INDEX work_relations_by_related ON work_relations(related_work_id)",
            ),
            ("cover", "DROP INDEX work_relations_by_kind"),
            ("cover and kind", ""),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let store = catalog(&directory, index, copies);
            for (case, sql, value, count) in [
                ("target alone", BY_TARGET, 0, 1000),
                ("matching kind", BY_KIND, 1, 1000),
                ("missing kind", BY_KIND, 3, 0),
                ("any target hit", ANY_TARGET, 1, 1000),
                ("any target miss", ANY_TARGET, 3, 0),
            ] {
                let preview = || store.inventory_preview(sql, value).unwrap();
                let result = preview();
                assert_eq!(result.sampled, 1000);
                assert_eq!(result.rows, [vec![Some(Cell::Integer(count))]]);
                group.bench_function(format!("{layout}/{case}"), |bench| bench.iter(preview));
            }
            store.shutdown().unwrap();
        }
        group.finish();
    }
    criterion.final_summary();
}
