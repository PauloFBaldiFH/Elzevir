// SPDX-License-Identifier: GPL-3.0-or-later
//! Koha's card batches written by the switch (docs/specs/circulation/patron-cards.md,
//! item 47), with fictional patrons and batches.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::card_batches::{CardBatchId, MAX_ENTRIES};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::koha_migration::{KohaCardBatch, KohaCardBatchOutcome, KohaCardBatchWritten};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// 2026-03-01 09:00:00 UTC, in seconds.
const MADE: i64 = 1_772_355_600;

/// A library with patrons 1 to 3 for Koha's 801 to 803, patron 4 for 804 anonymized
/// since, and a card batch 7 of its own.
fn institution() -> (tempfile::TempDir, ElzevirStore, Connection) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch(
        "INSERT INTO branches (id, name) VALUES (1, 'Central');
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (1, 'Readers', 12);
         INSERT INTO patrons (id, cardnumber, surname, first_name, branch_id, category_id,
                              enrolled, expires)
             VALUES (1, 'L-1', 'Fictícia', 'Lia', 1, 1, '2026-01-01', '2027-01-01'),
                    (2, 'L-2', 'Inventada', 'Rui', 1, 1, '2026-01-01', '2027-01-01'),
                    (3, 'L-3', 'Imaginária', NULL, 1, 1, '2026-01-01', '2027-01-01'),
                    (4, 'L-4', 'Suposta', 'Ana', 1, 1, '2026-01-01', '2027-01-01');
         UPDATE patrons SET anonymized_at = '2026-06-01T00:00:00Z' WHERE id = 4;
         INSERT INTO koha_keys (kind, koha_key, local_id)
             VALUES (2, '801', 1), (2, '802', 2), (2, '803', 3), (2, '804', 4);
         INSERT INTO card_batches (id, description, created_at, changed_at)
             VALUES (7, 'Da biblioteca', '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z');",
    )
    .unwrap();
    (dir, store, db)
}

fn batch(koha_id: u64, description: Option<&str>, patrons: &[u64]) -> KohaCardBatch {
    KohaCardBatch {
        koha_id,
        description: description.map(str::to_owned),
        created_at: Some(MADE),
        changed_at: Some(MADE + 3_600),
        patrons: patrons.to_vec(),
        numberless: 0,
    }
}

fn switch(store: &ElzevirStore, batches: Vec<KohaCardBatch>) -> Vec<KohaCardBatchWritten> {
    let answer = store
        .submit(WriteCommand::MigrateKohaCardBatches(batches))
        .unwrap()
        .wait()
        .unwrap();
    let WriteOutput::KohaCardBatchesMigrated(written) = answer else {
        panic!("expected the card batches, got {answer:?}")
    };
    written
}

fn outcomes(written: &[KohaCardBatchWritten]) -> Vec<(u64, KohaCardBatchOutcome)> {
    written
        .iter()
        .map(|batch| (batch.koha_id, batch.outcome))
        .collect()
}

/// A card batch's description, times and patrons in order.
fn stored(db: &Connection, id: i64) -> (Option<String>, String, String, Vec<i64>) {
    let (description, created, changed) = db
        .query_row(
            "SELECT description, created_at, changed_at FROM card_batches WHERE id = ?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .unwrap();
    let patrons = db
        .prepare("SELECT patron_id FROM card_batch_entries WHERE batch_id = ?1 ORDER BY position")
        .unwrap()
        .query_map([id], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (description, created, changed, patrons)
}

#[test]
fn card_batches_keep_a_free_koha_number_and_a_taken_one_moves_after_the_highest() {
    let (_dir, store, db) = institution();
    let mut gaps = batch(3, Some("Turma A"), &[802, 999, 801, 804, 802]);
    gaps.numberless = 2;
    let written = switch(
        &store,
        vec![
            gaps,
            batch(7, None, &[803]),
            batch(9, Some("Só ausentes"), &[998, 804]),
            batch(12, None, &[801]),
        ],
    );
    assert_eq!(
        outcomes(&written),
        vec![
            (3, KohaCardBatchOutcome::Added(CardBatchId(3))),
            (7, KohaCardBatchOutcome::Added(CardBatchId(13))),
            (9, KohaCardBatchOutcome::Empty),
            (12, KohaCardBatchOutcome::Added(CardBatchId(12))),
        ]
    );
    // Two entries without a borrower number, one whose patron did not arrive and one
    // anonymized since.
    assert_eq!(
        (written[0].entries, written[0].left_out, written[0].cut),
        (3, 4, 0)
    );
    assert_eq!(written[2].left_out, 2);
    let renumbered: Vec<_> = written
        .iter()
        .filter_map(KohaCardBatchWritten::renumbered)
        .collect();
    assert_eq!(renumbered, vec![CardBatchId(13)]);
    assert_eq!(
        stored(&db, 3),
        (
            Some("Turma A".into()),
            "2026-03-01T09:00:00Z".into(),
            "2026-03-01T10:00:00Z".into(),
            vec![2, 1, 2]
        )
    );
    assert_eq!(stored(&db, 13).3, vec![3]);
    assert_eq!(stored(&db, 7).0.as_deref(), Some("Da biblioteca"));
    let keys: Vec<(String, i64)> = db
        .prepare("SELECT koha_key, local_id FROM koha_keys WHERE kind = 24 ORDER BY local_id")
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert_eq!(
        keys,
        vec![("3".into(), 3), ("12".into(), 12), ("7".into(), 13)]
    );
    // Card batches are numbered apart from label batches (item 32).
    let labels: i64 = db
        .query_row("SELECT count(*) FROM label_batches", [], |row| row.get(0))
        .unwrap();
    assert_eq!(labels, 0);
}

#[test]
fn switching_again_leaves_updates_or_brings_back_each_card_batch() {
    let (_dir, store, db) = institution();
    let first = vec![
        batch(3, Some("Turma A"), &[801, 802]),
        batch(4, None, &[803]),
        batch(5, None, &[801]),
    ];
    switch(&store, first.clone());
    let before = stored(&db, 3);
    assert_eq!(
        outcomes(&switch(&store, first)),
        vec![
            (3, KohaCardBatchOutcome::Unchanged(CardBatchId(3))),
            (4, KohaCardBatchOutcome::Unchanged(CardBatchId(4))),
            (5, KohaCardBatchOutcome::Unchanged(CardBatchId(5))),
        ]
    );
    assert_eq!(stored(&db, 3), before);
    // Koha changed batch 3's entries and batch 4's description; the library deleted 5.
    db.execute("DELETE FROM card_batches WHERE id = 5", [])
        .unwrap();
    let mut moved = batch(3, Some("Turma A"), &[802, 801]);
    moved.changed_at = Some(MADE + 7_200);
    let written = switch(
        &store,
        vec![
            moved,
            batch(4, Some("Turma B"), &[803]),
            batch(5, None, &[801]),
        ],
    );
    assert_eq!(
        outcomes(&written),
        vec![
            (3, KohaCardBatchOutcome::Updated(CardBatchId(3))),
            (4, KohaCardBatchOutcome::Updated(CardBatchId(4))),
            (5, KohaCardBatchOutcome::Added(CardBatchId(5))),
        ]
    );
    let (_, created, changed, patrons) = stored(&db, 3);
    assert_eq!(
        (created.as_str(), changed.as_str(), patrons),
        ("2026-03-01T09:00:00Z", "2026-03-01T11:00:00Z", vec![2, 1])
    );
    assert_eq!(stored(&db, 4).0.as_deref(), Some("Turma B"));
}

#[test]
fn a_card_batch_over_the_limit_keeps_its_first_entries() {
    let (_dir, store, db) = institution();
    let mut patrons = vec![801; MAX_ENTRIES];
    patrons.extend([802, 803, 999]);
    let written = switch(&store, vec![batch(3, None, &patrons)]);
    assert_eq!((written[0].left_out, written[0].cut), (1, 2));
    let held = stored(&db, 3).3;
    assert_eq!(held.len(), MAX_ENTRIES);
    assert!(held.iter().all(|patron| *patron == 1));
}

#[test]
fn the_audit_log_keeps_only_the_count_of_card_batches() {
    let (_dir, store, db) = institution();
    switch(&store, vec![batch(3, Some("Turma A"), &[801])]);
    let payload: String = db
        .query_row(
            "SELECT command FROM audit_log WHERE kind = 'cards.migrate_koha_batches'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(!payload.contains("Turma"), "{payload}");
    assert!(!payload.contains("801"), "{payload}");
}
