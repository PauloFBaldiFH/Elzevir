// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts and hosts in the store: which host each `773` links to, late links, ambiguous and
//! circular links, the export of linked records and the migration of records stored
//! before the index (docs/specs/catalog/parts-and-host.md, items 4, 7, 8, 11, 13 and 14).
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::export::{ExportOptions, export_marc21};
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

fn control(tag: [u8; 3], value: &str) -> Field {
    Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    }
}

/// A fictional record: its control number and agency (none when empty), its title, and
/// its `773` fields.
fn record(number: &str, agency: &str, title: &str, hosts: Vec<Field>) -> Record {
    let mut fields = vec![control(*b"001", number)];
    if !agency.is_empty() {
        fields.push(control(*b"003", agency));
    }
    fields.push(data(*b"245", *b"10", &[(b'a', title)]));
    fields.extend(hosts);
    Record {
        leader: *b"00000naa a2200000 a 4500",
        fields,
    }
}

fn host_field(w: &str, place: &str) -> Field {
    data(*b"773", *b"0 ", &[(b'w', w), (b'g', place)])
}

fn file(records: &[Record]) -> Vec<u8> {
    let mut out = Vec::new();
    for record in records {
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

fn import(store: &ElzevirStore, records: &[Record]) {
    let report = import_marc21(file(records).as_slice(), store, &ImportOptions::default()).unwrap();
    assert_eq!(usize::try_from(report.imported).unwrap(), records.len());
}

/// `(part, entry, host)` for every link, by the parts' and hosts' titles.
fn links(path: &Path) -> Vec<(String, i64, String)> {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    let mut query = connection
        .prepare(
            "SELECT p.title, h.entry, o.title FROM instance_hosts h
             JOIN instances p ON p.id = h.part_id JOIN instances o ON o.id = h.host_id
             ORDER BY p.title, h.entry",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn link(part: &str, entry: i64, host: &str) -> (String, i64, String) {
    (part.to_owned(), entry, host.to_owned())
}

fn version(path: &Path, title: &str) -> i64 {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT row_version FROM instances WHERE title = ?1",
            [title],
            |row| row.get(0),
        )
        .unwrap()
}

/// A host, three parts naming it in each way `$w` can, and two parts whose hosts are not
/// in the catalog.
fn catalog() -> Vec<Record> {
    vec![
        record("900", "XX-Ficticia", "Revista inventada", Vec::new()),
        record(
            "901",
            "XX-Ficticia",
            "Artigo um",
            vec![host_field("(XX-Ficticia)900", "v. 1, p. 1-9")],
        ),
        record(
            "902",
            "",
            "Artigo dois",
            vec![host_field("900", "v. 1, p. 10-19")],
        ),
        record(
            "903",
            "XX-Ficticia",
            "Artigo três",
            vec![
                host_field("(XX-Outro)123", "v. 9"),
                host_field("(XX-Outro)900", "v. 2"),
            ],
        ),
        record(
            "904",
            "XX-Ficticia",
            "Artigo quatro",
            vec![host_field("(XX-Outro)123", "v. 3")],
        ),
        record(
            "905",
            "XX-Ficticia",
            "Artigo cinco",
            vec![data(
                *b"773",
                *b"0 ",
                &[(b't', "Revista inventada"), (b'g', "v. 4")],
            )],
        ),
    ]
}

#[test]
fn each_dollar_w_links_the_one_record_with_that_control_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &catalog());
    drop(store);
    assert_eq!(
        links(dir.path()),
        [
            link("Artigo dois", 0, "Revista inventada"),
            // The first entry names no record; the second names the host by number, its
            // agency unknown here (Koha's second try).
            link("Artigo três", 1, "Revista inventada"),
            link("Artigo um", 0, "Revista inventada"),
        ]
    );
}

#[test]
fn linked_and_described_hosts_export_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &catalog());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file(&catalog()));
}

#[test]
fn a_host_stored_after_its_parts_links_them_and_raises_their_version() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let records = catalog();
    import(&store, &records[1..]);
    let before = version(dir.path(), "Artigo um");
    import(&store, &records[..1]);
    drop(store);
    assert_eq!(links(dir.path()).len(), 3);
    assert_eq!(version(dir.path(), "Artigo um"), before + 1);
    assert_eq!(version(dir.path(), "Artigo quatro"), 1);
}

#[test]
fn a_number_two_records_share_links_only_with_its_agency() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("900", "XX-Ficticia", "Revista A", Vec::new()),
            record("900", "XX-Outro", "Revista B", Vec::new()),
            record(
                "1",
                "",
                "Parte sem agência",
                vec![host_field("900", "p. 1")],
            ),
            record(
                "2",
                "",
                "Parte de B",
                vec![host_field("(XX-Outro)900", "p. 2")],
            ),
            record(
                "3",
                "",
                "Parte de C",
                vec![host_field("(XX-Nenhum)900", "p. 3")],
            ),
        ],
    );
    drop(store);
    assert_eq!(links(dir.path()), [link("Parte de B", 0, "Revista B")]);
}

#[test]
fn a_part_is_never_its_own_host_nor_its_hosts_host() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("1", "XX", "Primeiro", vec![host_field("(XX)2", "")]),
            record(
                "2",
                "XX",
                "Segundo",
                vec![host_field("(XX)1", ""), host_field("(XX)2", "")],
            ),
            record(
                "3",
                "XX",
                "Terceiro",
                vec![host_field("(XX)1", "a"), host_field("1", "b")],
            ),
        ],
    );
    drop(store);
    // "Segundo" links to "Primeiro" when it is stored, and names itself too; "Primeiro"
    // names "Segundo" back, which would close a circle; "Terceiro" names "Primeiro" twice
    // and is linked once.
    assert_eq!(
        links(dir.path()),
        [
            link("Segundo", 0, "Primeiro"),
            link("Terceiro", 0, "Primeiro"),
        ]
    );
}

#[test]
fn the_migration_reads_the_hosts_of_records_stored_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &catalog());
    drop(store);
    let expected = links(dir.path());
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DELETE FROM statements WHERE subject_kind = 3 AND parent IS NULL
               AND property = (SELECT id FROM ontology_names WHERE name = 'relation');
             DROP TABLE instance_hosts; DROP TABLE host_keys; DROP TABLE control_numbers;
             DROP TABLE subscription_history;
             PRAGMA user_version = 142;",
        )
        .unwrap();
    let store = open(dir.path());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file(&catalog()));
    drop(store);
    assert_eq!(links(dir.path()), expected);
}
