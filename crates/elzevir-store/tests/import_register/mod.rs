// SPDX-License-Identifier: GPL-3.0-or-later
//! The number of an import, and what it keeps of what it did
//! (docs/specs/catalog/undoing-an-import.md, items 1 to 13).

use elzevir_app::catalog::{CatalogCommand, CatalogRefusal, NewRecord};
use elzevir_app::commands::{WriteCommand, WriteRefusal};
use elzevir_app::entity_image::EntityImage;
use elzevir_app::import::register::{ImportCommand, ImportSource, ImportWay};
use elzevir_app::import::{ImportOptions, ImportReport, import_marc21};
use elzevir_app::matching::{ItemAction, Matching, OnMatch, OnNoMatch};
use elzevir_domain::catalog::{BatchId, MatchRule};
use elzevir_store::{CommandFailed, ElzevirStore};
use jiff::Timestamp;

mod undoing;

use super::{STAFF_EXPORT, count, edited, ready, records, texts, without_items};

const AT: &str = "2026-12-23T15:00:00Z";

fn at() -> Timestamp {
    AT.parse().unwrap()
}

/// The first `records` of the export.
fn first(many: usize) -> Vec<u8> {
    records(STAFF_EXPORT)
        .into_iter()
        .take(many)
        .collect::<Vec<_>>()
        .concat()
}

/// Imports `file` under a number, with the review a replacement asks for.
fn numbered(
    store: &ElzevirStore,
    file: &[u8],
    matching: Option<Matching>,
) -> (Option<BatchId>, ImportReport) {
    let mut options = ImportOptions {
        origin: Some("test-koha".into()),
        matching,
        ..ImportOptions::default()
    };
    if matching.is_some_and(|m| m.on_match == OnMatch::Replace || m.items == ItemAction::Replace) {
        let review = store.readers().preview_import(file, options.clone());
        let scopes = review.unwrap().scopes;
        options.reviewed = scopes.into_iter().map(|(_, scope)| scope).collect();
    }
    let source = ImportSource::new(ImportWay::File, Some("acervo.mrc"), Some("test-koha"));
    let import = store.open_import(None, source, at()).unwrap();
    let report = import_marc21(file, &import, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    (import.close(report.read, at()).unwrap(), report)
}

/// The kind, what it did and how many, of the rows of an import.
fn did(store: &ElzevirStore, batch: BatchId) -> Vec<String> {
    texts(
        store,
        &format!(
            "SELECT entity_kind || CASE WHEN created THEN ' created ' WHEN before IS NULL
                        THEN ' noted ' ELSE ' changed ' END || count(*)
             FROM import_batch_rows WHERE batch_id = {} GROUP BY entity_kind, created
             ORDER BY 1",
            batch.0
        ),
    )
}

#[test]
fn an_import_keeps_the_number_of_everything_it_created() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let shared = |table: &str| count(&store, &format!("SELECT count(*) FROM {table}"));
    let before: Vec<_> = [
        "hubs",
        "agents",
        "subjects",
        "terms",
        "sublocations",
        "collections",
    ]
    .into_iter()
    .map(|table| (table, shared(table)))
    .collect();

    let (batch, report) = numbered(&store, STAFF_EXPORT, None);
    let batch = batch.unwrap();
    assert_eq!((report.imported, report.items), (200, 253));
    assert_eq!(
        did(&store, batch),
        ["2 created 200", "3 created 200", "4 created 253"]
    );
    for (table, before) in before {
        let kind = table.trim_end_matches('s');
        assert_eq!(
            count(
                &store,
                &format!("SELECT count(*) FROM import_batch_made WHERE kind = '{kind}'")
            ),
            shared(table) - before,
            "{table}"
        );
    }
    assert!(shared("agents") > 0 && shared("subjects") > 0);
    assert_eq!(
        texts(
            &store,
            &format!(
                "SELECT b.domain || ' ' || i.way || ' ' || i.name || ' ' || i.origin || ' '
                        || b.asked || ' ' || b.changed || ' '
                        || (b.finished_at = unixepoch('{AT}'))
                 FROM operation_batches b JOIN import_batches i ON i.batch_id = b.id"
            )
        ),
        ["imports file acervo.mrc test-koha 200 200 1"]
    );
    // Each row names the entry of the log that wrote it, and the log names the import.
    assert_eq!(
        count(
            &store,
            &format!(
                "SELECT count(*) FROM import_batch_rows r JOIN audit_log l ON l.seq = r.audit_seq
                 WHERE r.entity_kind = 3
                   AND json_extract(l.command, '$.Catalog.AddRecord.instance.import') = {}",
                batch.0
            )
        ),
        200
    );
}

#[test]
fn an_import_that_enters_nothing_leaves_no_batch_and_its_number_is_not_given_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let file = first(3);
    let (entered, _) = numbered(&store, &file, None);
    let rule = Matching::new(MatchRule::KohaBiblionumber);
    let (nothing, report) = numbered(&store, &without_items(&file), Some(rule));
    assert_eq!((nothing, report.matched.len()), (None, 3));
    let left_out = Matching {
        on_no_match: OnNoMatch::Ignore,
        ..rule
    };
    let other = records(STAFF_EXPORT)[3].to_vec();
    assert_eq!(numbered(&store, &other, Some(left_out)).0, None);
    assert_eq!(count(&store, "SELECT count(*) FROM import_batches"), 1);
    assert_eq!(count(&store, "SELECT count(*) FROM operation_batches"), 1);

    let (next, _) = numbered(&store, &other, None);
    assert!(next.unwrap().0 > entered.unwrap().0 + 2);
}

#[test]
fn a_description_replaced_keeps_what_it_was_with_the_record_it_had_been_read_from() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let file = first(5);
    super::import(&store, &file, None);
    let titles = texts(&store, "SELECT title FROM instances ORDER BY id");
    let sources = "SELECT hex(record) FROM source_records ORDER BY instance_id";
    let before = texts(&store, sources);
    let renamed = edited(&file, *b"245", b'a', |title| {
        [b"Revised: ".as_slice(), title].concat()
    });
    let matching = Matching {
        on_match: OnMatch::Replace,
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    // The same Items: replaced by themselves, so nothing of them is kept.
    let (batch, report) = numbered(&store, &renamed, Some(matching));
    assert_eq!(report.replaced, 5);
    assert_eq!(did(&store, batch.unwrap()), ["2 changed 5", "3 changed 5"]);
    let images = |column: &str| -> Vec<String> {
        texts(
            &store,
            &format!(
                "SELECT {column} FROM import_batch_rows WHERE entity_kind = 3 ORDER BY entity_id"
            ),
        )
        .iter()
        .map(|text| match EntityImage::decode(text).unwrap() {
            EntityImage::Instance(image) => image.title,
            other => panic!("{other:?}"),
        })
        .collect()
    };
    assert_eq!(images("before"), titles);
    assert!(images("after").iter().all(|t| t.starts_with("Revised: ")));
    assert_eq!(
        texts(
            &store,
            "SELECT hex(source_before) FROM import_batch_rows WHERE entity_kind = 3
             ORDER BY entity_id"
        ),
        before
    );
    assert_ne!(texts(&store, sources), before);
}

#[test]
fn an_item_replaced_or_added_to_a_stored_record_is_kept_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    super::import(&store, &without_items(STAFF_EXPORT), None);
    let add = Matching {
        on_match: OnMatch::Ignore,
        items: ItemAction::AlwaysAdd,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let (added, report) = numbered(&store, STAFF_EXPORT, Some(add));
    assert_eq!((report.imported, report.items), (0, 253));
    assert_eq!(did(&store, added.unwrap()), ["4 created 253"]);

    let recalled = edited(STAFF_EXPORT, *b"952", b'o', |_| b"NEW 001".to_vec());
    let replace = Matching {
        items: ItemAction::Replace,
        ..add
    };
    let (replaced, report) = numbered(&store, &recalled, Some(replace));
    assert_eq!(report.replaced_items, 253);
    assert_eq!(did(&store, replaced.unwrap()), ["4 changed 253"]);
}

#[test]
fn a_record_twice_in_a_file_stays_created_by_the_import() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let file = first(1).repeat(2);
    let rule = Matching::new(MatchRule::KohaBiblionumber);
    let (batch, report) = numbered(&store, &file, Some(rule));
    assert_eq!((report.imported, report.matched.len()), (1, 1));
    let batch = batch.unwrap();
    assert!(did(&store, batch).iter().all(|row| row.contains("created")));
    assert_eq!(
        count(&store, "SELECT asked * 10 + changed FROM operation_batches"),
        21
    );
}

#[test]
fn a_record_of_an_import_that_is_not_going_on_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let (batch, _) = numbered(&store, &first(1), None);
    let submit = |command| store.submit(WriteCommand::Catalog(command)).unwrap().wait();
    for batch in [batch.unwrap(), BatchId(99)] {
        let refused = |answer: Result<_, _>| {
            assert!(
                matches!(
                    &answer,
                    Err(CommandFailed::Rejected(WriteRefusal::Catalog(
                        CatalogRefusal::NotImporting(named)
                    ))) if *named == batch
                ),
                "{answer:?}"
            );
        };
        let mut record: NewRecord = super::mapped(records(STAFF_EXPORT)[1]);
        record.instance.import = Some(batch);
        refused(submit(CatalogCommand::AddRecord(Box::new(record))));
        refused(submit(CatalogCommand::Import(ImportCommand::Close {
            batch,
            read: 1,
            at: at(),
        })));
    }
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 1);
}

#[test]
fn an_import_that_stopped_midway_keeps_its_number_and_what_entered() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let source = ImportSource::new(ImportWay::File, None, None);
    let import = store.open_import(None, source, at()).unwrap();
    let batch = import.batch();
    let options = ImportOptions::default();
    // Never closed: what a program that stopped midway leaves.
    import_marc21(first(2).as_slice(), &import, &options).unwrap();
    assert_eq!(
        did(&store, batch).first().map(String::as_str),
        Some("2 created 2")
    );
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM operation_batches WHERE finished_at IS NULL AND changed = 2"
        ),
        1
    );
}
