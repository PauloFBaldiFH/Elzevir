// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's label batches written by the switch (docs/specs/catalog/labels.md, items 67 and
//! 68), with fictional records and batches.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaBatchOutcome, KohaBatchWritten, KohaLabelBatch};
use elzevir_app::label_batches::{LabelBatchId, MAX_ENTRIES};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// 2026-03-01 09:00:00 UTC, in seconds.
const MADE: i64 = 1_772_355_600;

/// A library with Items 1 to 3 for Koha's 801 to 803 and a batch 7 of its own.
fn institution() -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO circulation_policies (id, name) VALUES (30, 'Livros');
         INSERT INTO works (id, title) VALUES (1, 'Um romance fictício');
         INSERT INTO instances (id, work_id, title) VALUES (10, 1, 'Um romance fictício');
         INSERT INTO items (id, instance_id, home_branch, holding_branch, policy_id)
             VALUES (1, 10, 1, 1, 30), (2, 10, 1, 1, 30), (3, 10, 1, 1, 30);
         INSERT INTO item_origins (origin, system, external_id, item_id)
             VALUES ('dump', 'koha.itemnumber', '801', 1), ('dump', 'koha.itemnumber', '802', 2),
                    ('dump', 'koha.itemnumber', '803', 3);
         INSERT INTO label_batches (id, description, created_at, changed_at)
             VALUES (7, 'Da biblioteca', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .unwrap();
    (dir, store, db)
}

fn batch(koha_id: u64, description: Option<&str>, items: &[u64]) -> KohaLabelBatch {
    KohaLabelBatch {
        koha_id,
        description: description.map(str::to_owned),
        created_at: Some(MADE),
        changed_at: Some(MADE + 3_600),
        items: items.to_vec(),
        numberless: 0,
    }
}

fn switch(store: &ElzevirStore, batches: Vec<KohaLabelBatch>) -> Vec<KohaBatchWritten> {
    let answer = store
        .submit(WriteCommand::MigrateKohaLabelBatches(batches))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::KohaLabelBatchesMigrated(written) = answer else {
        panic!("expected the batches, got {answer:?}")
    };
    written
}

fn outcomes(written: &[KohaBatchWritten]) -> Vec<(u64, KohaBatchOutcome)> {
    written
        .iter()
        .map(|batch| (batch.koha_id, batch.outcome))
        .collect()
}

/// A batch's description, times and Items in order.
fn stored(db: &Connection, id: i64) -> (Option<String>, String, String, Vec<i64>) {
    let (description, created, changed) = db
        .query_row(
            "SELECT description, created_at, changed_at FROM label_batches WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let items = db
        .prepare("SELECT item_id FROM label_batch_entries WHERE batch_id = ?1 ORDER BY position")
        .unwrap()
        .query_map([id], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (description, created, changed, items)
}

#[test]
fn batches_keep_a_free_koha_number_and_a_taken_one_moves_after_the_highest() {
    let (_dir, store, db) = institution();
    let mut gaps = batch(3, Some("Lombadas"), &[802, 999, 801, 802]);
    gaps.numberless = 2;
    let written = switch(
        &store,
        vec![
            gaps,
            batch(7, None, &[803]),
            batch(9, Some("Só ausentes"), &[998]),
            batch(12, Some("Doações"), &[801]),
        ],
    );
    assert_eq!(
        outcomes(&written),
        vec![
            (3, KohaBatchOutcome::Added(LabelBatchId(3))),
            (7, KohaBatchOutcome::Added(LabelBatchId(13))),
            (9, KohaBatchOutcome::Empty),
            (12, KohaBatchOutcome::Added(LabelBatchId(12))),
        ]
    );
    // Two entries without an Item number and one whose Item did not arrive.
    assert_eq!((written[0].left_out, written[0].cut), (3, 0));
    assert_eq!(written[2].left_out, 1);
    let renumbered: Vec<_> = written
        .iter()
        .filter_map(KohaBatchWritten::renumbered)
        .collect();
    assert_eq!(renumbered, vec![LabelBatchId(13)]);
    assert_eq!(
        stored(&db, 3),
        (
            Some("Lombadas".into()),
            "2026-03-01T09:00:00Z".into(),
            "2026-03-01T10:00:00Z".into(),
            vec![2, 1, 2]
        )
    );
    assert_eq!(stored(&db, 13).3, vec![3]);
    assert_eq!(stored(&db, 7).0.as_deref(), Some("Da biblioteca"));
    let keys: Vec<(String, i64)> = db
        .prepare("SELECT koha_key, local_id FROM koha_keys WHERE kind = 21 ORDER BY local_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        keys,
        vec![("3".into(), 3), ("12".into(), 12), ("7".into(), 13)]
    );
    // A batch made after the switch takes the next number after the highest.
    db.execute(
        "INSERT INTO label_batches (description, created_at, changed_at)
         VALUES (NULL, '2026-04-01T00:00:00Z', '2026-04-01T00:00:00Z')",
        [],
    )
    .unwrap();
    assert_eq!(db.last_insert_rowid(), 14);
}

#[test]
fn switching_again_leaves_updates_or_brings_back_each_batch() {
    let (_dir, store, db) = institution();
    let first = vec![
        batch(3, Some("Lombadas"), &[801, 802]),
        batch(4, Some("Doações"), &[803]),
        batch(5, None, &[801]),
    ];
    switch(&store, first.clone());
    let before = stored(&db, 3);
    assert_eq!(
        outcomes(&switch(&store, first)),
        vec![
            (3, KohaBatchOutcome::Unchanged(LabelBatchId(3))),
            (4, KohaBatchOutcome::Unchanged(LabelBatchId(4))),
            (5, KohaBatchOutcome::Unchanged(LabelBatchId(5))),
        ]
    );
    assert_eq!(stored(&db, 3), before);
    // Koha changed batch 3's entries and batch 4's description; the library deleted 5.
    db.execute("DELETE FROM label_batches WHERE id = 5", [])
        .unwrap();
    let mut moved = batch(3, Some("Lombadas"), &[802, 801]);
    moved.changed_at = Some(MADE + 7_200);
    let written = switch(
        &store,
        vec![
            moved,
            batch(4, Some("Doações de março"), &[803]),
            batch(5, None, &[801]),
        ],
    );
    assert_eq!(
        outcomes(&written),
        vec![
            (3, KohaBatchOutcome::Updated(LabelBatchId(3))),
            (4, KohaBatchOutcome::Updated(LabelBatchId(4))),
            (5, KohaBatchOutcome::Added(LabelBatchId(5))),
        ]
    );
    let (_, created, changed, items) = stored(&db, 3);
    assert_eq!(
        (created.as_str(), changed.as_str(), items),
        ("2026-03-01T09:00:00Z", "2026-03-01T11:00:00Z", vec![2, 1])
    );
    assert_eq!(stored(&db, 4).0.as_deref(), Some("Doações de março"));
}

#[test]
fn a_batch_over_the_limit_keeps_its_first_entries() {
    let (_dir, store, db) = institution();
    let mut items = vec![801; MAX_ENTRIES];
    items.extend([802, 803, 999]);
    let written = switch(&store, vec![batch(3, None, &items)]);
    assert_eq!((written[0].left_out, written[0].cut), (1, 2));
    let held = stored(&db, 3).3;
    assert_eq!(held.len(), MAX_ENTRIES);
    assert!(held.iter().all(|item| *item == 1));
}

#[test]
fn a_batch_without_times_takes_the_moment_of_the_switch() {
    let (_dir, store, db) = institution();
    let mut timeless = batch(3, None, &[801]);
    timeless.created_at = None;
    timeless.changed_at = None;
    switch(&store, vec![timeless]);
    let (_, created, changed, _) = stored(&db, 3);
    assert!(
        created.starts_with("20") && created.ends_with('Z'),
        "{created}"
    );
    assert_eq!(created, changed);
}

#[test]
fn the_audit_log_keeps_only_the_count() {
    let (_dir, store, db) = institution();
    switch(&store, vec![batch(3, Some("Lombadas"), &[801])]);
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'labels.migrate_koha_batches'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("Lombadas"), "{payload}");
}
