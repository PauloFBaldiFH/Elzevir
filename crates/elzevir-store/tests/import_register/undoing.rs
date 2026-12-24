// SPDX-License-Identifier: GPL-3.0-or-later
//! Undoing an import by its number (docs/specs/catalog/undoing-an-import.md, items 15 to 27).

use std::collections::{BTreeMap, BTreeSet};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, InstanceChange, InstanceUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::register::{
    ImportCommand, ImportSource, ImportStep, ImportUndoRefusal, ImportWay,
};
use elzevir_app::import::undoing::{ImportObstacle, ImportSlice, SLICE};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::{DeleteRefusal, KeepRecord};
use elzevir_app::matching::{ItemAction, Matching, OnMatch};
use elzevir_app::record_bin::RestoreDeletion;
use elzevir_domain::catalog::{BatchId, InstanceId, MatchRule};
use elzevir_store::{CommandFailed, ElzevirStore};
use rusqlite::Connection;
use rusqlite::types::Value;

use super::super::{STAFF_EXPORT, count, edited, import, ready, records, texts};
use super::{at, first, numbered};

type Refused = CommandFailed<WriteRefusal>;

fn slice(store: &ElzevirStore, batch: BatchId) -> Result<ImportSlice, Refused> {
    let command = ImportCommand::Undo { batch, at: at() };
    let command = WriteCommand::Catalog(CatalogCommand::Import(command));
    match store.submit(command).unwrap().wait()? {
        WriteOutput::Catalog(CatalogOutput::Import(ImportStep::Undone(slice))) => Ok(slice),
        other => panic!("{other:?}"),
    }
}

/// Undoes `batch` to its end: the records that went back, and the ones left.
fn undo(
    store: &ElzevirStore,
    batch: BatchId,
) -> (Vec<InstanceId>, Vec<(InstanceId, ImportObstacle)>) {
    let (mut back, mut left) = (Vec::new(), Vec::new());
    loop {
        let slice = slice(store, batch).unwrap();
        assert!(slice.back.len() + slice.left.len() <= SLICE);
        back.extend(slice.back);
        left.extend(slice.left);
        if slice.finished {
            return (back, left);
        }
    }
}

fn refusal(store: &ElzevirStore, batch: BatchId) -> ImportUndoRefusal {
    match slice(store, batch) {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ImportUndo(why)))) => why,
        other => panic!("{other:?}"),
    }
}

/// Writes straight into the database what other parts of the system would.
fn sql(dir: &tempfile::TempDir, statements: &str) {
    let db = Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(statements).unwrap();
}

const PATRON: &str =
    "INSERT INTO patron_categories (id, name, enrolment_months) VALUES (5, 'Leitores', 12);
     INSERT INTO patrons (id, cardnumber, surname, branch_id, category_id, enrolled, expires)
         SELECT 5, 'L-5', 'Fictícia', min(id), 5, '2026-01-01', '2099-01-01' FROM branches;";

/// Lends the first Item of `instance` to the patron of [`PATRON`].
fn lend(instance: i64) -> String {
    format!(
        "INSERT INTO loans (item_id, patron_id, branch_id, issued_at, due, on_site)
         SELECT min(id), 5, home_branch, '2026-12-01', '2026-12-20', 0
         FROM items WHERE instance_id = {instance};"
    )
}

fn with_items(store: &ElzevirStore) -> i64 {
    count(store, "SELECT min(instance_id) FROM items")
}

fn rename(store: &ElzevirStore, instance: InstanceId, title: &str) {
    let version = count(
        store,
        &format!(
            "SELECT row_version FROM instances WHERE id = {}",
            instance.0
        ),
    );
    let update = InstanceUpdate {
        instance,
        row_version: version,
        changes: vec![InstanceChange::Title(title.to_owned())],
    };
    let command = CatalogCommand::UpdateInstance(Box::new(update));
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
}

/// Every row of every table, by table.
fn tables(dir: &tempfile::TempDir) -> BTreeMap<String, BTreeSet<String>> {
    let db = Connection::open(dir.path().join("elzevir.db")).unwrap();
    let mut names = db
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table'")
        .unwrap();
    let names: Vec<String> = names
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    names
        .into_iter()
        .map(|name| {
            let mut all = db.prepare(&format!("SELECT * FROM \"{name}\"")).unwrap();
            let columns = all.column_count();
            let rows = all
                .query_map([], |row| {
                    (0..columns)
                        .map(|at| row.get::<_, Value>(at).map(|value| format!("{value:?}")))
                        .collect::<Result<Vec<_>, _>>()
                })
                .unwrap()
                .map(|row| row.unwrap().join("|"))
                .collect();
            (name, rows)
        })
        .collect()
}

/// What may differ after an undoing: the log, the bin, the numbers of imports, what waits for
/// the index, the days the protocols say records went, and the dictionaries of the ontology,
/// which name what no record uses.
const MAY_DIFFER: [&str; 17] = [
    "audit_log",
    "audit_entities",
    "effect_outbox",
    "deleted_hubs",
    "deleted_works",
    "deleted_instances",
    "deleted_instance_files",
    "deleted_items",
    "operation_batches",
    "import_batches",
    "import_batch_rows",
    "import_batch_made",
    "sqlite_sequence",
    "instance_datestamps",
    "ontology_names",
    "lc_concepts",
    "authority_changes",
];

#[test]
fn undoing_leaves_the_catalog_as_it_was_before_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    // The first fifty were there, and share headings with the ones the import brings.
    import(&store, &first(50), None);
    let before = tables(&dir);
    let file = records(STAFF_EXPORT)[50..].concat();
    let (batch, report) = numbered(&store, &file, None);
    let batch = batch.unwrap();
    assert_eq!(report.imported, 150);

    let (back, left) = undo(&store, batch);
    assert_eq!((back.len(), left.len()), (150, 0));
    for (name, rows) in tables(&dir) {
        if !MAY_DIFFER.contains(&name.as_str()) {
            assert_eq!(Some(&rows), before.get(&name), "{name}");
        }
    }
    // What went is in the bin, and the index was told of each record.
    assert_eq!(count(&store, "SELECT count(*) FROM deleted_instances"), 150);
    assert_eq!(count(&store, "SELECT count(*) FROM deleted_works"), 150);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM operation_batches
             WHERE undone_at IS NOT NULL AND finished_at IS NOT NULL"
        ),
        1
    );
    assert_eq!(refusal(&store, batch), ImportUndoRefusal::Undone(batch));
    let none = BatchId(batch.0 + 40);
    assert_eq!(refusal(&store, none), ImportUndoRefusal::Unknown(none));
}

#[test]
fn a_record_in_use_stays_with_its_reason_and_the_others_go() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let (batch, _) = numbered(&store, &first(40), None);
    let lent = with_items(&store);
    // The other three: a hold on the record, an edit, and an Item someone added.
    let others: Vec<i64> = texts(
        &store,
        &format!(
            "SELECT DISTINCT CAST(instance_id AS TEXT) FROM items WHERE instance_id > {lent}
             ORDER BY instance_id LIMIT 3"
        ),
    )
    .iter()
    .map(|id| id.parse().unwrap())
    .collect();
    let [held, renamed, grown] = others[..] else {
        panic!("{others:?}")
    };
    sql(
        &dir,
        &format!(
            "{PATRON}{}
             INSERT INTO holds (patron_id, instance_id, pickup_id, priority, placed_on, created_at)
                 SELECT 5, {held}, min(id), 1, '2026-12-01', '2026-12-01' FROM branches;
             INSERT INTO items (instance_id, home_branch, holding_branch, policy_id)
                 SELECT instance_id, home_branch, holding_branch, policy_id FROM items
                 WHERE instance_id = {grown} LIMIT 1;",
            lend(lent)
        ),
    );
    rename(&store, InstanceId(renamed), "Título corrigido");

    let (back, stayed) = undo(&store, batch.unwrap());
    assert_eq!(back.len(), 36);
    let mut stayed: Vec<_> = stayed.into_iter().map(|(id, why)| (id.0, why)).collect();
    stayed.sort_by_key(|(id, _)| *id);
    let mut expected = vec![
        (lent, ImportObstacle::Item(DeleteRefusal::OnLoan)),
        (held, ImportObstacle::OnHold),
        (renamed, ImportObstacle::Changed),
        (grown, ImportObstacle::OtherItems),
    ];
    expected.sort_by_key(|(id, _)| *id);
    assert_eq!(stayed, expected);
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 4);
    assert_eq!(count(&store, "SELECT count(*) FROM loans"), 1);
    assert_eq!(count(&store, "SELECT count(*) FROM holds"), 1);
    // Their headings stay, and no other of the import does.
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM agents a WHERE NOT EXISTS (
                 SELECT 1 FROM contributions c WHERE c.agent_id = a.id)"
        ),
        0
    );
    assert_eq!(
        texts(
            &store,
            "SELECT obstacle FROM import_batch_rows WHERE state = 2 AND entity_kind = 3
             ORDER BY obstacle"
        ),
        ["changed", "item:on-loan", "on_hold", "other_items"]
    );
}

#[test]
fn a_heading_another_record_uses_by_then_stays() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let file = first(30);
    let (batch, _) = numbered(&store, &file, None);
    // The same headings, in records of another import.
    let next = Matching {
        on_match: OnMatch::CreateNew,
        items: ItemAction::Ignore,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let (_, report) = numbered(&store, &file, Some(next));
    assert_eq!(report.imported, 30);
    let headings = count(&store, "SELECT count(*) FROM agents");
    let (back, left) = undo(&store, batch.unwrap());
    assert_eq!((back.len(), left.len()), (30, 0));
    assert_eq!(count(&store, "SELECT count(*) FROM agents"), headings);
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 30);
}

#[test]
fn what_the_import_wrote_over_goes_back_with_the_record_it_had_been_read_from() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let state = |store: &ElzevirStore| {
        [
            "SELECT id || title || coalesce(publisher, '') || coalesce(series, '')
             FROM instances ORDER BY id",
            "SELECT id || title || coalesce(summary, '') FROM works ORDER BY id",
            "SELECT id || barcode || coalesce(call_number, '') FROM items ORDER BY id",
            "SELECT instance_id || hex(record) FROM source_records ORDER BY instance_id",
            "SELECT instance_id || rule || key FROM match_keys ORDER BY instance_id, rule, key",
            "SELECT work_id || position || agent_id FROM contributions ORDER BY work_id, position",
            "SELECT work_id || position || subject_id FROM work_subjects ORDER BY work_id, position",
        ]
        .map(|sql| texts(store, sql))
    };
    let before = state(&store);
    let changed = edited(STAFF_EXPORT, *b"245", b'a', |title| {
        [b"Revised: ".as_slice(), title].concat()
    });
    let changed = edited(&changed, *b"952", b'o', |_| b"NEW 001".to_vec());
    let changed = edited(&changed, *b"100", b'a', |name| [name, b" Neto"].concat());
    let replace = Matching {
        on_match: OnMatch::Replace,
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let (batch, report) = numbered(&store, &changed, Some(replace));
    assert_eq!((report.replaced, report.replaced_items), (200, 253));
    let headings = count(
        &store,
        "SELECT count(*) FROM agents WHERE heading LIKE '% Neto%'",
    );
    assert!(headings > 0);
    // One of them is corrected by hand afterwards.
    rename(&store, InstanceId(7), "Corrected by hand");

    let (back, left) = undo(&store, batch.unwrap());
    assert_eq!(back.len(), 199);
    assert_eq!(left, [(InstanceId(7), ImportObstacle::Changed)]);
    for (now, before) in state(&store).iter().zip(&before) {
        let differ = now.iter().zip(before).filter(|(now, before)| now != before);
        assert!(differ.count() <= 3, "{now:?}\n{before:?}");
        assert!(now.len().abs_diff(before.len()) <= 3);
    }
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM instances WHERE title LIKE 'Revised: %'"
        ),
        0
    );
    assert!(
        count(
            &store,
            "SELECT count(*) FROM agents WHERE heading LIKE '% Neto%'"
        ) <= 1
    );
}

#[test]
fn an_undoing_that_stopped_midway_goes_on_and_an_import_that_did_ends() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let source = ImportSource::new(ImportWay::File, None, None);
    let going = store.open_import(None, source, at()).unwrap();
    let batch = going.batch();
    let options = ImportOptions::default();
    import_marc21(first(25).as_slice(), &going, &options).unwrap();

    let first_slice = slice(&store, batch).unwrap();
    assert_eq!(
        (first_slice.back.len(), first_slice.finished),
        (SLICE, false)
    );
    // The program that was still importing finds its import ended.
    let report = import_marc21(first(26).as_slice(), &going, &options).unwrap();
    assert_eq!((report.imported, report.failures.len()), (0, 26));
    assert!(going.close(26, at()).is_err());

    let (back, left) = undo(&store, batch);
    assert_eq!((back.len(), left.len()), (25 - SLICE, 0));
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 0);
    assert_eq!(count(&store, "SELECT count(*) FROM works"), 0);
}

#[test]
fn a_part_and_its_host_go_together_or_stay_together() {
    for lent in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let store = ready(&dir);
        let (batch, _) = numbered(&store, &first(40), None);
        // The part has Items; its host and the host's other part are any other two records.
        let part = with_items(&store);
        let [host, other] = [1, 2].map(|id| if id < part { id } else { id + 1 });
        let mut statements = format!(
            "INSERT INTO instance_hosts (part_id, entry, host_id)
             VALUES ({part}, 0, {host}), ({other}, 0, {host});"
        );
        if lent {
            statements += PATRON;
            statements += &lend(part);
        }
        sql(&dir, &statements);
        let (back, left) = undo(&store, batch.unwrap());
        if lent {
            assert_eq!((back.len(), left.len()), (37, 3), "{left:?}");
            let kept = ImportObstacle::Kept(KeepRecord::HostOrPart);
            assert_eq!(left.iter().filter(|(_, why)| *why == kept).count(), 2);
        } else {
            assert_eq!((back.len(), left.len()), (40, 0), "{left:?}");
        }
    }
}

#[test]
fn a_record_that_comes_back_from_the_bin_has_its_headings_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let names = "SELECT a.heading FROM contributions c JOIN agents a ON a.id = c.agent_id
                 ORDER BY c.work_id, c.position";
    let (batch, _) = numbered(&store, &first(5), None);
    let before = texts(&store, names);
    assert!(!before.is_empty());
    undo(&store, batch.unwrap());
    assert_eq!(count(&store, "SELECT count(*) FROM agents"), 0);
    // Other headings take the numbers of the ones that went.
    import(&store, &records(STAFF_EXPORT)[60..90].concat(), None);
    let deletion = count(&store, "SELECT max(audit_seq) FROM deleted_instances");
    let command = CatalogCommand::RestoreDeletion(RestoreDeletion {
        deletion,
        records: true,
    });
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .unwrap();
    let after = texts(&store, names);
    for name in before {
        assert!(after.contains(&name), "{name} is not in {after:?}");
    }
}
