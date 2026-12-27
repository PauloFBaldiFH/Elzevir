// SPDX-License-Identifier: GPL-3.0-or-later
//! Matching imported records with stored ones (docs/specs/catalog/record-matching.md).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

#[path = "import_register/mod.rs"]
mod import_register;

use elzevir_app::codes::{CodeTable, NamedCode};
use std::collections::BTreeSet;

use elzevir_app::catalog::{CatalogCommand, CatalogRefusal, NewRecord};
use elzevir_app::commands::WriteCommand;
use elzevir_app::import::{ImportOptions, ImportReport, import_marc21};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::matching::{ItemAction, Matching, OnMatch, OnNoMatch};
use elzevir_domain::catalog::MatchRule;
use elzevir_marc::{Field, Limits, Record, RecordRef};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn records(file: &[u8]) -> Vec<&[u8]> {
    file.split_inclusive(|&b| b == 0x1d)
        .filter(|raw| raw.len() > 1)
        .collect()
}

/// One record as the import maps it.
fn mapped(raw: &[u8]) -> NewRecord {
    let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
    record.marc21_to_utf8();
    marc_to_bibframe(&record, None).unwrap()
}

/// A store with the branches and item types the export refers to.
fn ready(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = open(dir);
    let mut branches = BTreeSet::new();
    let mut item_types = BTreeSet::new();
    for raw in records(STAFF_EXPORT) {
        let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
        record.marc21_to_utf8();
        for item in marc_to_bibframe(&record, None).unwrap().items.into_marc() {
            branches.insert(item.home_branch);
            branches.insert(item.holding_branch);
            item_types.insert(item.item_type);
        }
    }
    let commands = branches
        .into_iter()
        .map(|code| {
            CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::Branch,
                name: code.clone(),
                code,
            }])
        })
        .chain(item_types.into_iter().map(|code| {
            CatalogCommand::NameCodes(vec![NamedCode {
                table: CodeTable::ItemType,
                name: code.clone(),
                code,
            }])
        }));
    for command in commands {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    store
}

fn import(store: &ElzevirStore, file: &[u8], matching: Option<Matching>) -> ImportReport {
    let mut options = ImportOptions {
        origin: Some("test-koha".into()),
        matching,
        ..ImportOptions::default()
    };
    if matching.is_some_and(|m| m.on_match == OnMatch::Replace || m.items == ItemAction::Replace) {
        options.reviewed = store
            .readers()
            .preview_import(file, options.clone())
            .unwrap()
            .scopes
            .into_iter()
            .map(|(_, scope)| scope)
            .collect();
    }
    let report = import_marc21(file, store, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    report
}

fn count(store: &ElzevirStore, sql: &str) -> i64 {
    store
        .readers()
        .read(|c| c.query_row(sql, [], |row| row.get(0)))
        .unwrap()
}

/// Rows of every catalog table, and the highest record version.
fn catalog_state(store: &ElzevirStore) -> Vec<i64> {
    [
        "SELECT count(*) FROM works",
        "SELECT count(*) FROM instances",
        "SELECT count(*) FROM items",
        "SELECT count(*) FROM source_records",
        "SELECT count(*) FROM match_keys",
        "SELECT coalesce(sum(row_version), 0) FROM instances",
    ]
    .iter()
    .map(|sql| count(store, sql))
    .collect()
}

/// The export with its `952` fields removed: the same records, without Items.
fn without_items(file: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for raw in records(file) {
        let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
        record
            .fields
            .retain(|field| !matches!(field, Field::Data { tag, .. } if tag.as_bytes() == b"952"));
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

fn duplicate_barcodes(report: &ImportReport) -> usize {
    report
        .item_failures
        .iter()
        .filter(|failed| matches!(failed.refusal, CatalogRefusal::BarcodeTaken(_)))
        .count()
}

#[test]
fn reimporting_the_same_file_by_koha_biblionumber_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let first = import(&store, STAFF_EXPORT, None);
    assert_eq!(first.imported, 200);
    assert_eq!(
        count(&store, "SELECT count(*) FROM match_keys WHERE rule = 3"),
        200
    );
    let before = catalog_state(&store);

    let again = import(
        &store,
        STAFF_EXPORT,
        Some(Matching::new(MatchRule::KohaBiblionumber)),
    );
    assert_eq!(again.read, 200);
    assert_eq!(again.imported, 0);
    assert_eq!(again.items, 0);
    assert_eq!(again.matched.len(), 200);
    // Every Item is offered again and refused alone, because its barcode is taken.
    assert_eq!(again.item_failures.len(), 253);
    assert_eq!(duplicate_barcodes(&again), 253);
    assert_eq!(catalog_state(&store), before);
    // Each record matched the Instance stored for it, in file order.
    let instances: Vec<i64> = again.matched.iter().map(|m| m.instance.0).collect();
    assert_eq!(instances, (1..=200).collect::<Vec<_>>());
}

#[test]
fn by_isbn_only_the_records_without_one_are_stored_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let without_isbn = count(
        &store,
        "SELECT count(*) FROM instances
         WHERE id NOT IN (SELECT instance_id FROM match_keys WHERE rule = 1)",
    );
    assert!(without_isbn > 0 && without_isbn < 200, "{without_isbn}");

    let again = import(&store, STAFF_EXPORT, Some(Matching::new(MatchRule::Isbn)));
    assert_eq!(i64::try_from(again.imported).unwrap(), without_isbn);
    assert_eq!(
        i64::try_from(again.matched.len()).unwrap(),
        200 - without_isbn
    );
    assert_eq!(
        count(&store, "SELECT count(*) FROM instances"),
        200 + without_isbn
    );
    // The new records come without Items: every barcode is taken.
    assert_eq!(again.items, 0);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 253);
}

#[test]
fn items_are_added_to_matched_records_only_when_their_barcode_is_new() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, &without_items(STAFF_EXPORT), None);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 0);
    let versions = count(&store, "SELECT sum(row_version) FROM instances");
    let matching = Matching {
        items: ItemAction::AddOnlyForMatches,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };

    let first = import(&store, STAFF_EXPORT, Some(matching));
    assert_eq!(first.imported, 0);
    assert_eq!(first.items, 253);
    assert!(first.item_failures.is_empty());
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 200);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 253);
    // Every Instance that gained Items has a new version, for the OPAC cache.
    let gained = count(&store, "SELECT count(DISTINCT instance_id) FROM items");
    assert_eq!(
        count(&store, "SELECT sum(row_version) FROM instances"),
        versions + gained
    );

    let second = import(&store, STAFF_EXPORT, Some(matching));
    assert_eq!(second.items, 0);
    assert_eq!(duplicate_barcodes(&second), 253);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 253);
}

#[test]
fn records_without_a_match_can_be_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let half: Vec<u8> = records(STAFF_EXPORT)
        .into_iter()
        .take(100)
        .flatten()
        .copied()
        .collect();
    import(&store, &half, None);
    let matching = Matching {
        on_no_match: OnNoMatch::Ignore,
        items: ItemAction::Ignore,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };

    let report = import(&store, STAFF_EXPORT, Some(matching));
    assert_eq!(report.imported, 0);
    assert_eq!(report.skipped, 100);
    assert_eq!(report.matched.len(), 100);
    assert!(report.item_failures.is_empty());
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 100);
}

#[test]
fn a_match_can_still_be_stored_as_a_new_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, &without_items(STAFF_EXPORT), None);
    let matching = Matching {
        on_match: OnMatch::CreateNew,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };

    let report = import(&store, STAFF_EXPORT, Some(matching));
    assert_eq!(report.imported, 200);
    assert_eq!(report.matched.len(), 200);
    // The Items go with the new records.
    assert_eq!(report.items, 253);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM items WHERE instance_id <= 200"
        ),
        0
    );
}

#[test]
fn two_copies_in_one_file_become_one_record() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let first = *records(STAFF_EXPORT).first().unwrap();
    let twice = [first, first].concat();

    let report = import(
        &store,
        &twice,
        Some(Matching::new(MatchRule::KohaBiblionumber)),
    );
    assert_eq!(report.read, 2);
    assert_eq!(report.imported, 1);
    assert_eq!(report.matched.len(), 1);
    assert_eq!(report.matched.first().unwrap().index, 1);
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 1);
    // The copy's Items are refused one by one, with where they were.
    let items = usize::try_from(report.items).unwrap();
    assert!(items > 0);
    assert_eq!(report.item_failures.len(), items);
    let failed = report.item_failures.first().unwrap();
    assert_eq!((failed.index, failed.position), (1, 0));
}

#[test]
fn without_a_rule_the_import_is_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, &without_items(STAFF_EXPORT), None);
    let report = import(&store, &without_items(STAFF_EXPORT), None);
    assert_eq!(report.imported, 200);
    assert!(report.matched.is_empty());
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 400);
}

#[test]
fn migration_5_computes_the_keys_of_older_databases() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let keys = count(&store, "SELECT count(*) FROM match_keys");
    drop(store);
    // Back to schema 4, as a database created before matching existed.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(include_str!("data/rewind_import.sql"))
        .unwrap();
    connection
        .execute_batch(
            "DROP TABLE board_notes; DROP TABLE notice_texts; DROP TABLE hold_notice_preferences; DROP TABLE daily_runs; DROP TABLE notice_items; DROP TABLE notices; DROP TABLE overdue_notice_rules; DROP TABLE ended_holds; DROP TABLE holds; DROP TABLE account_offsets; DROP TABLE account_lines; DROP TABLE patron_restrictions; DROP TABLE transfers; DROP TABLE returned_loans; DROP TABLE loans; DROP TABLE calendar_dates; DROP TABLE calendar_annual; DROP TABLE calendar_weekly; DROP TABLE circulation_rules; DROP TABLE patrons; DROP TABLE patron_categories; DROP INDEX audit_imports; DROP TABLE saved_list_families; DROP TABLE saved_lists; DROP INDEX audit_by_actor; DROP INDEX audit_by_kind; DROP INDEX audit_entities_by_seq; DROP TABLE match_keys; DROP TABLE instance_notes;
             ALTER TABLE works DROP COLUMN audience; DROP INDEX works_in_listing; DROP INDEX hubs_in_listing; ALTER TABLE works DROP COLUMN sort_key; ALTER TABLE hubs DROP COLUMN sort_key; ALTER TABLE audit_log DROP COLUMN actor; DROP INDEX agents_by_heading; DROP INDEX subjects_by_heading; DROP TABLE koha_type_statements; ALTER TABLE circulation_policies ADD COLUMN code TEXT; UPDATE circulation_policies SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 4 AND local_id = circulation_policies.id), 'P' || id); ALTER TABLE circulation_policies RENAME COLUMN name TO description; ALTER TABLE circulation_policies RENAME TO item_types; ALTER TABLE items RENAME COLUMN policy_id TO item_type; DELETE FROM koha_codes WHERE kind = 4; ALTER TABLE branches ADD COLUMN code TEXT; UPDATE branches SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 1 AND local_id = branches.id), 'B' || id); ALTER TABLE items ADD COLUMN location INTEGER REFERENCES terms (id); ALTER TABLE items ADD COLUMN collection INTEGER REFERENCES terms (id); INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 3, k.code, p.name FROM sublocations p JOIN koha_codes k ON k.kind = 2 AND k.local_id = p.id; INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 4, k.code, p.name FROM collections p JOIN koha_codes k ON k.kind = 3 AND k.local_id = p.id; UPDATE items SET location = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 2 AND k.code = t.code WHERE t.vocabulary = 3 AND k.local_id = items.sublocation_id), collection = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 3 AND k.code = t.code WHERE t.vocabulary = 4 AND k.local_id = items.collection_id); ALTER TABLE items DROP COLUMN sublocation_id; ALTER TABLE items DROP COLUMN collection_id; DROP TABLE sublocations; DROP TABLE collections; DROP TABLE koha_codes; ALTER TABLE branches DROP COLUMN address; ALTER TABLE branches DROP COLUMN phone; ALTER TABLE branches DROP COLUMN email; ALTER TABLE branches DROP COLUMN url; ALTER TABLE hubs ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE works ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE instances ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE items ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; DROP TABLE entity_classes; DROP TABLE statements; DROP TABLE lc_concepts; DROP TABLE ontology_names; DROP TABLE subject_identifiers; ALTER TABLE subjects DROP COLUMN name_parts; DROP TABLE contribution_identifiers; ALTER TABLE contributions DROP COLUMN role_term; ALTER TABLE agents DROP COLUMN name_parts; DROP INDEX subjects_identity; ALTER TABLE subjects DROP COLUMN subdivisions; CREATE UNIQUE INDEX subjects_identity ON subjects (kind, heading, coalesce(thesaurus, 0)); ALTER TABLE works ADD COLUMN material_type INTEGER; ALTER TABLE instances ADD COLUMN material_type INTEGER; ALTER TABLE subjects DROP COLUMN row_version; ALTER TABLE agents DROP COLUMN row_version; ALTER TABLE instances DROP COLUMN opac_hidden; DROP TABLE audit_entities; ALTER TABLE audit_log DROP COLUMN at; PRAGMA user_version = 4;",
        )
        .unwrap();
    drop(connection);

    let store = open(&dir);
    assert_eq!(count(&store, "SELECT count(*) FROM match_keys"), keys);
    let before = catalog_state(&store);
    let again = import(
        &store,
        STAFF_EXPORT,
        Some(Matching::new(MatchRule::KohaBiblionumber)),
    );
    assert_eq!(again.imported, 0);
    assert_eq!(catalog_state(&store), before);
}

/// The export with every `tag $code` changed by `change`.
fn edited(file: &[u8], tag: [u8; 3], code: u8, change: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let mut out = Vec::new();
    for raw in records(file) {
        let mut record = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
        for field in &mut record.fields {
            if let Field::Data {
                tag: field_tag,
                subfields,
                ..
            } = field
                && *field_tag.as_bytes() == tag
            {
                for subfield in subfields.iter_mut().filter(|s| s.code == code) {
                    subfield.value = change(&subfield.value);
                }
            }
        }
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

fn texts(store: &ElzevirStore, sql: &str) -> Vec<String> {
    store
        .readers()
        .read(|c| {
            c.prepare(sql)?
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<String>, _>>()
        })
        .unwrap()
}

#[test]
fn a_match_can_replace_the_stored_description() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let versions = count(&store, "SELECT sum(row_version) FROM instances");
    let renamed = edited(STAFF_EXPORT, *b"245", b'a', |title| {
        [b"Revised: ".as_slice(), title].concat()
    });
    let matching = Matching {
        on_match: OnMatch::Replace,
        items: ItemAction::Ignore,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };

    let report = import(&store, &renamed, Some(matching));
    assert_eq!(report.imported, 0);
    assert_eq!(report.replaced, 200);
    assert_eq!(report.matched.len(), 200);
    assert!(report.item_failures.is_empty());
    // Same records and Items, new descriptions, new versions.
    assert_eq!(count(&store, "SELECT count(*) FROM works"), 200);
    assert_eq!(count(&store, "SELECT count(*) FROM instances"), 200);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 253);
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM instances WHERE title LIKE 'Revised: %'"
        ),
        200
    );
    assert_eq!(
        count(&store, "SELECT sum(row_version) FROM instances"),
        versions + 200
    );
    // The source record is the imported one, so its keys still match next time.
    let again = import(
        &store,
        &renamed,
        Some(Matching::new(MatchRule::KohaBiblionumber)),
    );
    assert_eq!(again.matched.len(), 200);
    assert_eq!(count(&store, "SELECT count(*) FROM source_records"), 200);
}

#[test]
fn replacing_items_overwrites_them_by_barcode_where_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let owners = texts(
        &store,
        "SELECT barcode || ':' || instance_id || ':' || id FROM items ORDER BY id",
    );
    let versions = count(&store, "SELECT sum(row_version) FROM instances");
    let recalled = edited(STAFF_EXPORT, *b"952", b'o', |_| b"NEW 001".to_vec());
    let matching = Matching {
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };

    let report = import(&store, &recalled, Some(matching));
    assert_eq!(report.imported, 0);
    assert_eq!(report.items, 0);
    assert_eq!(report.replaced_items, 253);
    assert!(report.item_failures.is_empty());
    assert_eq!(
        count(
            &store,
            "SELECT count(*) FROM items WHERE call_number = 'NEW 001'"
        ),
        253
    );
    // Same ids, same Instances; each Instance with Items has a new version.
    assert_eq!(
        texts(
            &store,
            "SELECT barcode || ':' || instance_id || ':' || id FROM items ORDER BY id",
        ),
        owners
    );
    let with_items = count(&store, "SELECT count(DISTINCT instance_id) FROM items");
    assert_eq!(
        count(&store, "SELECT sum(row_version) FROM instances"),
        versions + with_items
    );
}

#[test]
fn replacing_items_of_a_record_without_a_match_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    let matching = Matching {
        items: ItemAction::Replace,
        ..Matching::new(MatchRule::KohaBiblionumber)
    };
    let report = import(&store, STAFF_EXPORT, Some(matching));
    assert_eq!(report.imported, 200);
    assert_eq!(report.items, 0);
    assert_eq!(count(&store, "SELECT count(*) FROM items"), 0);
}

#[test]
fn the_replace_command_keeps_ids_and_items_and_recomputes_keys() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let raw = *records(STAFF_EXPORT).get(1).unwrap();
    let mut marc = Record::from_ref(&RecordRef::parse(raw, &Limits::default()).unwrap());
    marc.marc21_to_utf8();
    let mut source = Vec::new();
    marc.write_iso2709(&mut source).unwrap();
    let second = marc_to_bibframe(&marc, Some(source)).unwrap();
    let items_of_1 = count(&store, "SELECT count(*) FROM items WHERE instance_id = 1");

    let replace = |instance| {
        store
            .submit(WriteCommand::Catalog(CatalogCommand::ReplaceRecord {
                instance: elzevir_domain::catalog::InstanceId(instance),
                record: Box::new(second.clone()),
            }))
            .unwrap()
            .wait()
    };
    replace(1).unwrap();
    let title_of_2 = texts(&store, "SELECT title FROM instances WHERE id = 2");
    assert_eq!(
        texts(&store, "SELECT title FROM instances WHERE id = 1"),
        title_of_2
    );
    assert_eq!(
        count(&store, "SELECT count(*) FROM items WHERE instance_id = 1"),
        items_of_1
    );
    assert_eq!(
        texts(
            &store,
            "SELECT rule || ':' || key FROM match_keys WHERE instance_id = 1 ORDER BY 1"
        ),
        texts(
            &store,
            "SELECT rule || ':' || key FROM match_keys WHERE instance_id = 2 ORDER BY 1"
        )
    );
    assert!(matches!(
        replace(9999),
        Err(elzevir_store::CommandFailed::Rejected(
            elzevir_app::commands::WriteRefusal::Catalog(CatalogRefusal::UnknownInstance(_))
        ))
    ));
}

/// Items 18 to 22: what the library keeps when a record arrives over another.
#[test]
fn a_replacement_keeps_the_fields_the_library_chose() {
    let dir = tempfile::tempdir().unwrap();
    let store = ready(&dir);
    import(&store, STAFF_EXPORT, None);
    let mut arriving = mapped(records(STAFF_EXPORT).get(1).unwrap());
    arriving.summary = None;
    arriving.instance.edition = Some("An edition that arrived".to_owned());
    let read = |sql: &str| texts(&store, sql);
    let set = |sql: &str| {
        let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        database.execute_batch(sql).unwrap();
    };
    set("UPDATE works SET summary = 'Our summary' WHERE id = 1;
         UPDATE instances SET edition = NULL WHERE id = 1;
         UPDATE technical_settings SET import_protected = 'title,contribution',
           import_fills = 'edition', import_joins = 'subject,identifiers',
           import_keeps_missing = 'summary'");
    let title = read("SELECT title FROM instances WHERE id = 1");
    let agents = "SELECT position || ':' || agent_id FROM contributions
                   WHERE work_id = 1 ORDER BY position";
    let subjects = "SELECT subject_id || '' FROM work_subjects WHERE work_id = 1 ORDER BY position";
    let numbers = "SELECT value FROM instance_identifiers WHERE instance_id = 1 ORDER BY position";
    let keys = "SELECT rule || ':' || key FROM match_keys WHERE instance_id = 1 ORDER BY 1";
    let (had_agents, had_subjects) = (read(agents), read(subjects));
    let (had_numbers, had_keys) = (read(numbers), read(keys));
    assert!(!had_agents.is_empty() && !had_subjects.is_empty());

    store
        .submit(WriteCommand::Catalog(CatalogCommand::ReplaceRecord {
            instance: elzevir_domain::catalog::InstanceId(1),
            record: Box::new(arriving.clone()),
        }))
        .unwrap()
        .wait()
        .unwrap();

    assert_eq!(read("SELECT title FROM instances WHERE id = 1"), title);
    assert_eq!(read(agents), had_agents, "each heading keeps its authority");
    assert_eq!(
        read("SELECT summary FROM works WHERE id = 1"),
        ["Our summary"]
    );
    assert_eq!(
        read("SELECT edition FROM instances WHERE id = 1"),
        ["An edition that arrived"]
    );
    // What was there comes first, with its authority, and what arrived follows.
    let now = read(subjects);
    assert!(now.starts_with(&had_subjects), "{now:?}");
    assert!(now.len() <= had_subjects.len() + arriving.subjects.len());
    let numbers_now = read(numbers);
    assert!(numbers_now.starts_with(&had_numbers), "{numbers_now:?}");
    let keys_now = read(keys);
    for key in had_keys.iter().filter(|key| !key.starts_with("3:")) {
        assert!(
            keys_now.contains(key) || had_numbers.is_empty(),
            "{key} in {keys_now:?}"
        );
    }
    // Nobody chose the publication, so it is the one that arrived.
    assert_eq!(
        read("SELECT coalesce(publisher, '-') FROM instances WHERE id = 1"),
        [arriving
            .instance
            .publisher
            .clone()
            .unwrap_or("-".to_owned())]
    );
}
