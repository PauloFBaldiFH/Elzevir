// SPDX-License-Identifier: GPL-3.0-or-later
//! Local subjects and uncontrolled terms in the store: their identity, the export of an
//! imported record, and the backfill of records stored before the model read them
//! (docs/specs/catalog/local-subjects.md, items 3, 8 and 14).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::num::NonZeroUsize;
use std::path::Path;

use elzevir_app::catalog::NewSubject;
use elzevir_app::export::{ExportOptions, RecordSource, export_marc21};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn data(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
    Field::Data {
        tag: Tag::new(tag),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    }
}

/// Two fictional records: the first with a `650`, two uncontrolled terms and a local
/// subject ending with a period; the second with a `650` of the same words as the first
/// uncontrolled term.
fn file() -> Vec<u8> {
    let records = [
        vec![
            data(*b"245", *b"10", &[(b'a', "Contos da vila de exemplo")]),
            data(*b"650", *b" 4", &[(b'a', "Contos.")]),
            data(
                *b"653",
                *b"1 ",
                &[(b'a', "Vila Exemplo"), (b'a', "Rio Fictício")],
            ),
            data(*b"655", *b" 4", &[(b'a', "Ficção.")]),
            data(*b"690", *b"  ", &[(b'a', "Coleção da casa.")]),
        ],
        vec![
            data(*b"245", *b"10", &[(b'a', "Guia da vila")]),
            data(*b"650", *b" 4", &[(b'a', "Vila Exemplo")]),
        ],
    ];
    let mut out = Vec::new();
    for fields in records {
        let record = Record {
            leader: *b"00000nam a2200000 a 4500",
            fields,
        };
        record.write_iso2709(&mut out).unwrap();
    }
    out
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(
        &path.join("elzevir.db"),
        &StoreConfig::default(),
        ElzevirHandler,
    )
    .unwrap()
}

fn imported(path: &Path) -> ElzevirStore {
    let store = open(path);
    let report = import_marc21(file().as_slice(), &store, &ImportOptions::default()).unwrap();
    assert_eq!(report.imported, 2);
    store
}

fn subjects(store: &ElzevirStore) -> Vec<Vec<NewSubject>> {
    store
        .records_after(None, NonZeroUsize::new(10).unwrap())
        .unwrap()
        .into_iter()
        .map(|stored| stored.record.subjects)
        .collect()
}

fn headings(subjects: &[NewSubject]) -> Vec<(&str, Option<&str>, bool)> {
    subjects
        .iter()
        .map(|s| (s.heading.as_str(), s.thesaurus.as_deref(), s.uncontrolled))
        .collect()
}

fn count(path: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn an_uncontrolled_term_and_a_heading_of_the_same_words_stay_two_subjects() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(dir.path());
    let stored = subjects(&store);
    assert_eq!(
        headings(&stored[0]),
        [
            ("Contos", None, false),
            ("Vila Exemplo", None, true),
            ("Rio Fictício", None, true),
            ("Ficção", None, false),
            ("Coleção da casa", Some("local"), false),
        ]
    );
    assert_eq!(headings(&stored[1]), [("Vila Exemplo", None, false)]);
    drop(store);
    assert_eq!(
        count(
            dir.path(),
            "SELECT count(*) FROM subjects WHERE heading = 'Vila Exemplo'"
        ),
        2
    );
    // The database refuses an uncontrolled term with a source.
    let refused = rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE subjects SET uncontrolled = 1, thesaurus = (SELECT id FROM terms LIMIT 1)
             WHERE heading = 'Coleção da casa'",
            [],
        );
    assert!(refused.is_err());
}

#[test]
fn an_imported_record_exports_its_653_and_690_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let store = imported(dir.path());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file());
}

/// The database as a version without local subjects left it: the Works lack them, and
/// `subjects` has no `uncontrolled`.
fn as_before(path: &Path, edited: bool) {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    connection
        .execute_batch(
            "ALTER TABLE contents DROP COLUMN format;
             DELETE FROM work_subjects WHERE subject_id IN (
               SELECT s.id FROM subjects s LEFT JOIN terms t ON t.id = s.thesaurus
               WHERE s.uncontrolled = 1 OR t.code = 'local');
             DROP INDEX subjects_identity;
             DELETE FROM subjects WHERE uncontrolled = 1;
             DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies;
             DROP TABLE suggestion_costs; DROP TABLE notice_suggestions; DROP TABLE saved_searches; DROP TABLE instance_parts; DROP TABLE part_keys; DROP TABLE instance_hosts; DROP TABLE host_keys; DROP TABLE control_numbers; DROP TABLE fund_users; DROP TABLE funds; DROP TABLE budgets; DROP TABLE koha_currencies; DROP TABLE currencies;
             DROP TABLE subscription_history; DROP TABLE serial_issues; DROP TABLE subscription_irregular;
             DROP TABLE subscriptions;
             ALTER TABLE subjects DROP COLUMN uncontrolled;
             CREATE UNIQUE INDEX subjects_identity
               ON subjects(kind, heading, coalesce(thesaurus, 0), subdivisions, identity);
             DROP TRIGGER authority_index_edition_moved; DROP VIEW authority_uses; DROP TABLE instance_contribution_identifiers; DROP TABLE instance_contributions;
             DROP TRIGGER authority_index_edition_place_moved; DROP VIEW subject_uses; DROP TABLE instance_place_identifiers; DROP TABLE instance_places;
             DROP TRIGGER authority_index_agent_added; DROP TRIGGER authority_index_agent_renamed; DROP TRIGGER authority_index_agent_removed; DROP TRIGGER authority_index_subject_added; DROP TRIGGER authority_index_subject_renamed; DROP TRIGGER authority_index_subject_removed; DROP TRIGGER authority_index_agent_variant_added; DROP TRIGGER authority_index_agent_variant_changed; DROP TRIGGER authority_index_agent_variant_removed; DROP TRIGGER authority_index_subject_variant_added; DROP TRIGGER authority_index_subject_variant_changed; DROP TRIGGER authority_index_subject_variant_removed; DROP TRIGGER authority_index_record_variant_added; DROP TRIGGER authority_index_record_variant_changed; DROP TRIGGER authority_index_record_variant_removed; DROP TRIGGER authority_index_record_moved; DROP TRIGGER authority_index_contribution_added; DROP TRIGGER authority_index_contribution_changed; DROP TRIGGER authority_index_contribution_removed; DROP TRIGGER authority_index_work_subject_added; DROP TRIGGER authority_index_work_subject_changed; DROP TRIGGER authority_index_work_subject_removed; DROP TABLE authority_changes;
             DROP TABLE authority_distinct; DROP TABLE authority_merges; DROP TABLE subject_variants; DROP TABLE agent_variants;
             DROP TRIGGER koha_active_hold_ended;
             DROP TABLE import_catalog_cursors; DROP TABLE content_versions; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version = 125;",
        )
        .unwrap();
    if edited {
        // The cataloguer removed "Contos" from the first Work.
        connection
            .execute_batch(
                "DELETE FROM work_subjects WHERE work_id = 1 AND position = 0;
                 UPDATE work_subjects SET position = 0 WHERE work_id = 1;",
            )
            .unwrap();
    }
}

#[test]
fn the_migration_gives_stored_works_their_local_and_uncontrolled_subjects_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let before = subjects(&imported(dir.path()));
    as_before(dir.path(), false);
    let versions = count(dir.path(), "SELECT sum(row_version) FROM instances");
    let store = open(dir.path());
    assert_eq!(subjects(&store), before);
    // The first Work's Instance has a new version and is queued for the index.
    drop(store);
    assert_eq!(
        count(dir.path(), "SELECT sum(row_version) FROM instances"),
        versions + 1
    );
    assert!(
        count(
            dir.path(),
            "SELECT count(*) FROM effect_outbox WHERE payload = '{\"instance\":1}'"
        ) >= 2
    );
}

#[test]
fn an_edited_work_keeps_its_subjects_and_gets_the_missing_ones_after_them() {
    let dir = tempfile::tempdir().unwrap();
    drop(imported(dir.path()));
    as_before(dir.path(), true);
    let store = open(dir.path());
    assert_eq!(
        headings(&subjects(&store)[0]),
        [
            ("Ficção", None, false),
            ("Vila Exemplo", None, true),
            ("Rio Fictício", None, true),
            ("Coleção da casa", Some("local"), false),
        ]
    );
}
