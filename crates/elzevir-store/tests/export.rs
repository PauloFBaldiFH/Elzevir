// SPDX-License-Identifier: GPL-3.0-or-later
//! Exporting the catalog as MARC21 (docs/specs/catalog/command-line.md).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::codes::{CodeTable, NamedCode};
use std::num::NonZeroUsize;

use elzevir_app::catalog::{CatalogCommand, NewItem};
use elzevir_app::commands::WriteCommand;
use elzevir_app::export::{ExportOptions, export_marc21, item_codes};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::Limits;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

const STAFF_EXPORT: &[u8] =
    include_bytes!("../../elzevir-app/tests/data/koha-staff-bibs-1-200.mrc");

fn imported(dir: &tempfile::TempDir) -> ElzevirStore {
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    let codes = item_codes(STAFF_EXPORT, Limits::default()).unwrap();
    let branches = codes.branches.into_iter().map(|code| {
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            name: code.clone(),
            code,
        }])
    });
    let types = codes.item_types.into_iter().map(|code| {
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            name: code.clone(),
            code,
        }])
    });
    for command in branches.chain(types) {
        store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .unwrap();
    }
    let report = import_marc21(STAFF_EXPORT, &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 200);
    store
}

fn export(store: &ElzevirStore, batch: usize) -> Vec<u8> {
    export_all(store, batch, 200)
}

/// The catalog in ISO 2709, which has `records` records.
fn export_all(store: &ElzevirStore, batch: usize, records: u64) -> Vec<u8> {
    let mut out = Vec::new();
    let options = ExportOptions {
        batch: NonZeroUsize::new(batch).unwrap(),
        ..ExportOptions::default()
    };
    let report = export_marc21(store, &mut out, &options).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.written, records);
    out
}

#[test]
fn an_imported_koha_export_comes_back_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    assert_eq!(export(&store, 1024), STAFF_EXPORT);
    // Batches split anywhere give the same file.
    assert_eq!(export(&store, 7), STAFF_EXPORT);
}

#[test]
fn an_item_added_after_the_import_is_exported() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let mut first =
        elzevir_app::export::RecordSource::records_after(&store, None, NonZeroUsize::MIN).unwrap();
    let mut item = first.pop().unwrap().record.items.into_marc().remove(0);
    item.barcode = Some("ELZ-NEW-1".to_owned());
    store
        .submit(WriteCommand::Catalog(CatalogCommand::AddItem(Box::new(
            NewItem {
                instance: InstanceId(1),
                item,
            },
        ))))
        .unwrap()
        .wait()
        .unwrap();
    let out = export(&store, 1024);
    assert_ne!(out, STAFF_EXPORT);
    let found = out.windows(9).filter(|w| *w == b"ELZ-NEW-1").count();
    assert_eq!(found, 1);
}

#[test]
fn an_unchanged_record_goes_out_as_stored_even_when_it_could_not_be_rewritten() {
    // An LC record (Books All 2016, part 1) whose 001 ends with a subfield delimiter:
    // readers accept it, the ISO 2709 writer does not.
    let lc: &[u8] = include_bytes!("data/lc-001-delimiter.mrc");
    let dir = tempfile::tempdir().unwrap();
    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert_eq!(
        import_marc21(lc, &store, &ImportOptions::default())
            .unwrap()
            .imported,
        1
    );
    let mut out = Vec::new();
    let report = export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(report.written, 1);
    assert_eq!(out, lc);
}

#[test]
fn migrations_6_and_7_read_the_notes_and_audience_of_older_databases() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let notes = |store: &ElzevirStore| {
        store
            .readers()
            .read(|c| {
                c.query_row(
                    "SELECT (SELECT count(*) FROM instance_notes),
                            (SELECT count(audience) FROM works)",
                    [],
                    |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
                )
            })
            .unwrap()
    };
    let before = notes(&store);
    // The staff export has notes but no `521`; the audience backfill has a unit test.
    assert!(before.0 > 0);
    drop(store);
    // Back to schema 5, as a database created before notes and audience existed.
    let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    connection
        .execute_batch(include_str!("data/rewind_import.sql"))
        .unwrap();
    connection
        .execute_batch(
            "DROP TABLE board_notes; DROP TABLE notice_texts; DROP TABLE hold_notice_preferences; DROP TABLE daily_runs; DROP TABLE notice_items; DROP TABLE notices; DROP TABLE overdue_notice_rules; DROP TABLE ended_holds; DROP TABLE holds; DROP TABLE account_offsets; DROP TABLE account_lines; DROP TABLE patron_restrictions; DROP TABLE transfers; DROP TABLE returned_loans; DROP TABLE loans; DROP TABLE calendar_dates; DROP TABLE calendar_annual; DROP TABLE calendar_weekly; DROP TABLE circulation_rules; DROP TABLE patrons; DROP TABLE patron_categories; DROP INDEX audit_imports; DROP TABLE saved_list_families; DROP TABLE saved_lists; DROP INDEX audit_by_actor; DROP INDEX audit_by_kind; DROP INDEX audit_entities_by_seq; DROP TABLE instance_notes; ALTER TABLE works DROP COLUMN audience;
             DROP INDEX works_in_listing; DROP INDEX hubs_in_listing; ALTER TABLE works DROP COLUMN sort_key; ALTER TABLE hubs DROP COLUMN sort_key; ALTER TABLE audit_log DROP COLUMN actor; DROP INDEX agents_by_heading; DROP INDEX subjects_by_heading; DROP TABLE koha_type_statements; ALTER TABLE circulation_policies ADD COLUMN code TEXT; UPDATE circulation_policies SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 4 AND local_id = circulation_policies.id), 'P' || id); ALTER TABLE circulation_policies RENAME COLUMN name TO description; ALTER TABLE circulation_policies RENAME TO item_types; ALTER TABLE items RENAME COLUMN policy_id TO item_type; DELETE FROM koha_codes WHERE kind = 4; ALTER TABLE branches ADD COLUMN code TEXT; UPDATE branches SET code = COALESCE((SELECT code FROM koha_codes WHERE kind = 1 AND local_id = branches.id), 'B' || id); ALTER TABLE items ADD COLUMN location INTEGER REFERENCES terms (id); ALTER TABLE items ADD COLUMN collection INTEGER REFERENCES terms (id); INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 3, k.code, p.name FROM sublocations p JOIN koha_codes k ON k.kind = 2 AND k.local_id = p.id; INSERT OR IGNORE INTO terms (vocabulary, code, label) SELECT 4, k.code, p.name FROM collections p JOIN koha_codes k ON k.kind = 3 AND k.local_id = p.id; UPDATE items SET location = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 2 AND k.code = t.code WHERE t.vocabulary = 3 AND k.local_id = items.sublocation_id), collection = (SELECT t.id FROM terms t JOIN koha_codes k ON k.kind = 3 AND k.code = t.code WHERE t.vocabulary = 4 AND k.local_id = items.collection_id); ALTER TABLE items DROP COLUMN sublocation_id; ALTER TABLE items DROP COLUMN collection_id; DROP TABLE sublocations; DROP TABLE collections; DROP TABLE koha_codes; ALTER TABLE branches DROP COLUMN address; ALTER TABLE branches DROP COLUMN phone; ALTER TABLE branches DROP COLUMN email; ALTER TABLE branches DROP COLUMN url; ALTER TABLE hubs ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE works ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE instances ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; ALTER TABLE items ADD COLUMN extra TEXT NOT NULL DEFAULT '{}'; DROP TABLE entity_classes; DROP TABLE statements; DROP TABLE lc_concepts; DROP TABLE ontology_names; DROP TABLE subject_identifiers; ALTER TABLE subjects DROP COLUMN name_parts; DROP TABLE contribution_identifiers; ALTER TABLE contributions DROP COLUMN role_term; ALTER TABLE agents DROP COLUMN name_parts; DROP INDEX subjects_identity; ALTER TABLE subjects DROP COLUMN subdivisions; CREATE UNIQUE INDEX subjects_identity ON subjects (kind, heading, coalesce(thesaurus, 0)); ALTER TABLE works ADD COLUMN material_type INTEGER; ALTER TABLE instances ADD COLUMN material_type INTEGER; ALTER TABLE subjects DROP COLUMN row_version; ALTER TABLE agents DROP COLUMN row_version; ALTER TABLE instances DROP COLUMN opac_hidden; DROP TABLE audit_entities; ALTER TABLE audit_log DROP COLUMN at; PRAGMA user_version = 5;",
        )
        .unwrap();
    drop(connection);

    let store = ElzevirStore::open(
        &dir.path().join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap();
    assert_eq!(notes(&store), before);
    // Without them, the export would drop the 500, 505, 590 and 521 of every record.
    assert_eq!(export(&store, 1024), STAFF_EXPORT);
}

#[test]
fn one_record_exports_as_the_batch_does_in_marc21_and_marcxml() {
    use elzevir_app::export::{RecordFormat, export_record};
    use elzevir_marc::{Record, RecordRef};

    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let first = store
        .readers()
        .read(|c| c.query_row("SELECT MIN(id) FROM instances", [], |row| row.get(0)))
        .unwrap();
    let instance = InstanceId(first);
    let marc21 = export_record(&store, instance, RecordFormat::Marc21, &Limits::default())
        .unwrap()
        .unwrap();
    // The first record of the batch export, byte for byte.
    let batch = export(&store, 7);
    assert!(batch.starts_with(&marc21));

    let xml = export_record(&store, instance, RecordFormat::MarcXml, &Limits::default())
        .unwrap()
        .unwrap();
    let xml = String::from_utf8(xml).unwrap();
    let mut expected = String::new();
    let record = RecordRef::parse(&marc21, &Limits::default()).unwrap();
    Record::from_ref(&record)
        .write_marcxml_document(&mut expected)
        .unwrap();
    assert_eq!(xml, expected);

    assert!(
        export_record(
            &store,
            InstanceId(i64::MAX),
            RecordFormat::Marc21,
            &Limits::default()
        )
        .unwrap()
        .is_none()
    );
}

#[test]
fn every_imported_record_exports_as_bibframe_with_the_ontology_s_terms() {
    use elzevir_app::export::{RecordSource, stored_record};
    use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf, foreign_terms, record_graph};

    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let base = IriBase::new("https://biblioteca.example/bibframe");
    let ids: Vec<i64> = store
        .readers()
        .read(|c| {
            let mut statement = c.prepare("SELECT id FROM instances ORDER BY id")?;
            statement
                .query_map([], |row| row.get(0))?
                .collect::<Result<Vec<_>, _>>()
        })
        .unwrap();
    assert_eq!(ids.len(), 200);
    let mut items = 0;
    for id in ids {
        let instance = InstanceId(id);
        let stored = stored_record(&store, instance).unwrap().unwrap();
        let held = store.held_items(instance).unwrap();
        // The Items are read by the names of the registries, one for each stored Item.
        assert_eq!(held.len(), stored.record.items.len());
        items += held.len();
        let graph = record_graph(
            &stored,
            &held,
            &store.cover_ids(instance).unwrap(),
            store.deposit(instance).unwrap().as_ref(),
            &store.instance_links(instance).unwrap(),
            &base,
        );
        assert_eq!(foreign_terms(&graph), Vec::<String>::new(), "record {id}");
        for format in [RdfFormat::Turtle, RdfFormat::RdfXml] {
            let text = export_rdf(&store, instance, format, &base)
                .unwrap()
                .unwrap();
            assert!(text.contains(&format!(
                "{}/instances/{id}",
                "https://biblioteca.example/bibframe"
            )));
        }
    }
    assert!(items > 0);
    assert!(
        export_rdf(&store, InstanceId(i64::MAX), RdfFormat::Turtle, &base)
            .unwrap()
            .is_none()
    );
}

#[test]
fn every_imported_record_reads_back_from_its_turtle_as_stored() {
    use elzevir_app::export::{RecordSource, stored_record};
    use elzevir_app::rdf::{
        IriBase, RdfFormat, ReadRecord, export_rdf_catalog, read_turtle, record_graph,
        records_from, write_turtle,
    };
    use elzevir_app::relators::{Abbreviated, abbreviated, term_alone};
    use elzevir_domain::initial_articles::skipped;

    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let base = IriBase::new("https://biblioteca.example/bibframe");
    let mut all = Vec::new();
    for id in 1..=200 {
        let instance = InstanceId(id);
        let stored = stored_record(&store, instance).unwrap().unwrap();
        let held = store.held_items(instance).unwrap();
        let text = write_turtle(&record_graph(
            &stored,
            &held,
            &store.cover_ids(instance).unwrap(),
            None,
            &store.instance_links(instance).unwrap(),
            &base,
        ));
        let read = records_from(&read_turtle(&text).unwrap(), &base);
        // The Items come back as the export sees them, and the source record stays out.
        let mut record = stored.record;
        record.items = Vec::new().into();
        record.source = None;
        record.instance.original = None;
        // The document says the article nobody counted (title-order.md, item 14).
        let languages = &record.languages;
        record.instance.nonsort.work =
            skipped(&record.work_title, record.instance.nonsort.work, languages);
        record.instance.nonsort.instance = skipped(
            &record.instance.title,
            record.instance.nonsort.instance,
            languages,
        );
        record
            .instance
            .notes
            .retain(elzevir_app::catalog::NewNote::is_public);
        // The document says what an abbreviated role means (marc21-mapping.md, "An
        // abbreviated role").
        for contribution in &mut record.contributions {
            let term = contribution.role_term.as_deref();
            let term = term_alone(contribution.role.as_deref(), term);
            if let Some(meaning) = term.and_then(abbreviated) {
                let (Abbreviated::Code(role) | Abbreviated::Word(role)) = meaning;
                contribution.role = Some(role.to_owned());
            }
        }
        let expected = ReadRecord {
            work: stored.work,
            instance,
            record,
            items: held,
        };
        assert_eq!(read, std::slice::from_ref(&expected), "record {id}");
        all.push(expected);
    }
    // The whole catalogue, one document, reads back as the same records in order.
    let mut text = Vec::new();
    let batch = NonZeroUsize::new(7).unwrap();
    export_rdf_catalog(&store, &mut text, RdfFormat::Turtle, &base, batch).unwrap();
    let nodes = read_turtle(std::str::from_utf8(&text).unwrap()).unwrap();
    assert_eq!(records_from(&nodes, &base), all);
}

/// Only the records made here go out signed with the library's own code
/// (docs/specs/catalog/authority-export.md, item 4a).
#[test]
fn a_record_made_here_carries_the_organization_code() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(&dir);
    let before = export(&store, 50);
    let db = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    db.execute_batch(
        "UPDATE staff_settings SET organization_code = 'XX-Fic';
         INSERT INTO works (id, title) VALUES (9000, 'Livro ficticio');
         INSERT INTO instances (id, work_id, title) VALUES (9000, 9000, 'Livro ficticio');",
    )
    .unwrap();
    let after = export_all(&store, 50, 201);
    // What came from elsewhere is untouched, byte for byte.
    assert_eq!(after.get(..before.len()), Some(before.as_slice()));
    let made_here = String::from_utf8(after[before.len()..].to_vec()).unwrap();
    assert!(made_here.contains("Livro ficticio"), "{made_here}");
    assert!(made_here.contains("XX-Fic"), "{made_here}");
}
