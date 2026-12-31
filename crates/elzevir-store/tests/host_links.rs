// SPDX-License-Identifier: GPL-3.0-or-later
//! Parts and hosts in the store: which host each `773` links to and which part each `774`
//! names, late links, ambiguous and circular links, the export of linked records and the
//! migration of records stored before the index (docs/specs/catalog/parts-and-host.md,
//! items 4, 7, 8, 11, 12, 13 and 14).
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

/// `(host, entry, part)` for every part a host names, by their titles.
fn named_parts(path: &Path) -> Vec<(String, i64, String)> {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    let mut query = connection
        .prepare(
            "SELECT h.title, n.entry, p.title FROM instance_parts n
             JOIN instances h ON h.id = n.host_id JOIN instances p ON p.id = n.part_id
             ORDER BY h.title, n.entry",
        )
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn part_field(w: &str, title: &str) -> Field {
    data(*b"774", *b"0 ", &[(b't', title), (b'w', w)])
}

/// A collection naming two parts of this catalog and one from elsewhere, and its parts.
fn collection() -> Vec<Record> {
    vec![
        record(
            "800",
            "XX-Ficticia",
            "Coletânea inventada",
            vec![
                part_field("(XX-Ficticia)801", "Conto um"),
                part_field("(XX-Outro)555", "Conto de fora"),
                part_field("802", "Conto dois"),
            ],
        ),
        record("801", "XX-Ficticia", "Conto um", Vec::new()),
        record("802", "XX-Ficticia", "Conto dois", Vec::new()),
    ]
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

/// A host, two parts naming it in each way `$w` can, a part of a host of another catalog
/// that has there the number of this one, and two parts whose hosts are not in the catalog.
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
    // "Artigo três" names two records of another catalog: one of them has here the number
    // of the journal, and is not it.
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &catalog());
    drop(store);
    assert_eq!(
        links(dir.path()),
        [
            link("Artigo dois", 0, "Revista inventada"),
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
    assert_eq!(links(dir.path()).len(), 2);
    assert_eq!(version(dir.path(), "Artigo um"), before + 1);
    assert_eq!(version(dir.path(), "Artigo quatro"), 1);
}

/// The titles of the Instances queued for the index after outbox entry `mark`, sorted.
fn reindexed_since(path: &Path, mark: i64) -> Vec<String> {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    let mut query = connection
        .prepare(
            "SELECT DISTINCT i.title FROM effect_outbox e
             JOIN instances i ON i.id = json_extract(e.payload, '$.instance')
             WHERE e.id > ?1 AND e.kind = 'catalog.reindex_instance' ORDER BY 1",
        )
        .unwrap();
    query
        .query_map([mark], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn last_effect(path: &Path) -> i64 {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row("SELECT max(id) FROM effect_outbox", [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_late_link_queues_the_parts_it_reaches_for_the_index() {
    // docs/specs/catalog/parts-and-host.md, item 25: a part's document holds its hosts.
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let records = catalog();
    import(&store, &records[1..]);
    let mark = last_effect(dir.path());
    import(&store, &records[..1]);
    // The two parts the host's number links, and the host; not the parts it misses, nor
    // "Artigo três", whose host has that number in another catalog.
    assert_eq!(
        reindexed_since(dir.path(), mark),
        ["Artigo dois", "Artigo um", "Revista inventada"]
    );
    // A part a host names in its `774`, stored after the host, links and is queued too;
    // so is an earlier one when the host comes.
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let records = collection();
    import(&store, &records[1..2]);
    let mark = last_effect(dir.path());
    import(&store, &records[..1]);
    assert_eq!(
        reindexed_since(dir.path(), mark),
        ["Coletânea inventada", "Conto um"]
    );
    let mark = last_effect(dir.path());
    import(&store, &records[2..]);
    assert_eq!(reindexed_since(dir.path(), mark), ["Conto dois"]);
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

/// The library's code is the same as none, and the title has a say when a number says no
/// agency (item 8; audit of rules, BIB-3).
#[test]
fn an_article_from_another_catalog_is_in_no_book_of_the_same_number() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let entry = |w: &str, title: &str| data(*b"773", *b"0 ", &[(b't', title), (b'w', w)]);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute("UPDATE staff_settings SET organization_code = 'BR-X'", [])
        .unwrap();
    let journal = "Revista de história";
    import(
        &store,
        &[
            record("345", "BR-X", "Culinária paranaense", Vec::new()),
            record("346", "", journal, Vec::new()),
            record(
                "1",
                "",
                "De fora",
                vec![
                    entry("(BR-OUTRA)345", journal),
                    entry("(BR-OUTRA)346", journal),
                ],
            ),
            record(
                "2",
                "",
                "Sem sigla, outro título",
                vec![entry("345", journal)],
            ),
            record("3", "", "Sem sigla", vec![entry("346", "Rev. hist.")]),
            record("4", "", "Sigla daqui", vec![entry("(BR-X)346", journal)]),
        ],
    );
    drop(store);
    assert_eq!(
        links(dir.path()),
        [
            link("Sem sigla", 0, journal),
            link("Sigla daqui", 0, journal),
        ]
    );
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
fn each_part_a_host_names_links_whenever_either_is_stored() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let records = collection();
    // The first part comes before the host, the second after it.
    import(&store, &records[1..2]);
    import(&store, &records[..1]);
    let named = version(dir.path(), "Coletânea inventada");
    import(&store, &records[2..]);
    drop(store);
    assert_eq!(
        named_parts(dir.path()),
        [
            link("Coletânea inventada", 0, "Conto um"),
            link("Coletânea inventada", 2, "Conto dois"),
        ]
    );
    // The late part gave the host a new version, as a late host does to a part.
    assert_eq!(version(dir.path(), "Coletânea inventada"), named + 1);
    assert!(links(dir.path()).is_empty());
}

#[test]
fn named_parts_export_byte_for_byte() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &collection());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file(&collection()));
}

#[test]
fn a_host_never_names_as_its_part_an_instance_it_is_part_of() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record(
                "1",
                "XX",
                "Primeiro",
                vec![
                    host_field("(XX)2", ""),
                    part_field("(XX)2", "Segundo"),
                    part_field("(XX)3", "Terceiro"),
                ],
            ),
            record("2", "XX", "Segundo", vec![part_field("(XX)1", "Primeiro")]),
            record("3", "XX", "Terceiro", Vec::new()),
        ],
    );
    drop(store);
    // "Primeiro" is part of "Segundo" by its own `773` and by the `774` of "Segundo",
    // which agree; it names "Segundo" as its part too, which would close a circle.
    assert_eq!(links(dir.path()), [link("Primeiro", 0, "Segundo")]);
    assert_eq!(
        named_parts(dir.path()),
        [
            link("Primeiro", 1, "Terceiro"),
            link("Segundo", 0, "Primeiro"),
        ]
    );
}

#[test]
fn the_migration_reads_the_hosts_and_parts_of_records_stored_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut records = catalog();
    records.extend(collection());
    import(&store, &records);
    drop(store);
    let expected = (links(dir.path()), named_parts(dir.path()));
    assert_eq!(expected.1.len(), 2);
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DROP TABLE serial_alerts; ALTER TABLE subscriptions DROP COLUMN offers_alerts; ALTER TABLE subscriptions DROP COLUMN manual_history; ALTER TABLE subscriptions DROP COLUMN staff_issue_count; ALTER TABLE subscriptions DROP COLUMN opac_issue_count;
             DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies;
             DELETE FROM statements WHERE subject_kind = 3 AND parent IS NULL
               AND property = (SELECT id FROM ontology_names WHERE name = 'relation');
             DROP TABLE instance_parts; DROP TABLE part_keys;
             DROP TABLE instance_hosts; DROP TABLE host_keys; DROP TABLE control_numbers;
             DROP TABLE subscription_history;
             DROP TRIGGER koha_active_hold_ended;
             DROP TABLE import_catalog_cursors; DROP TABLE content_versions; DROP TABLE suggestion_costs; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version = 142;",
        )
        .unwrap();
    let store = open(dir.path());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file(&records));
    drop(store);
    assert_eq!((links(dir.path()), named_parts(dir.path())), expected);
}

#[test]
fn the_parts_migration_rebuilds_the_host_index_of_the_step_before() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut records = catalog();
    records.extend(collection());
    import(&store, &records);
    drop(store);
    let expected = (links(dir.path()), named_parts(dir.path()));
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DROP TABLE serial_alerts; ALTER TABLE subscriptions DROP COLUMN offers_alerts; ALTER TABLE subscriptions DROP COLUMN manual_history; ALTER TABLE subscriptions DROP COLUMN staff_issue_count; ALTER TABLE subscriptions DROP COLUMN opac_issue_count;
             ALTER TABLE subscription_history DROP COLUMN start_date; ALTER TABLE subscription_history DROP COLUMN end_date; ALTER TABLE subscription_history DROP COLUMN staff_note; ALTER TABLE subscription_history DROP COLUMN public_note;
             ALTER TABLE serial_issues DROP COLUMN claims; ALTER TABLE serial_issues DROP COLUMN claimed_on; DELETE FROM staff_permissions WHERE permission = 'claim_issues'; DELETE FROM staff_profile_permissions WHERE permission = 'claim_issues';
             DROP TRIGGER appearance_carousel_list_deleted; ALTER TABLE appearance DROP COLUMN carousel_model; ALTER TABLE appearance DROP COLUMN carousel_list_id; ALTER TABLE appearance DROP COLUMN carousel_count; ALTER TABLE appearance DROP COLUMN carousel_moves; DROP TRIGGER cover_index_added; DROP TRIGGER cover_index_removed; DROP TRIGGER cover_index_moved; DROP TRIGGER cover_index_link_added; DROP TRIGGER cover_index_link_removed; DROP TRIGGER cover_index_link_changed; DROP TABLE card_print_defaults; DROP TABLE card_batch_entries; DROP TABLE card_batches; DROP TABLE card_printed_fields; DROP TABLE card_designs; DROP TABLE label_print_defaults; DROP TABLE label_batch_entries; DROP TABLE label_batches; DROP TABLE label_designs; DROP TABLE print_sheets; DROP TABLE printer_adjustments; DROP TABLE record_list_invitations; DROP TABLE record_list_sharees; DROP TABLE record_list_entries; DROP TABLE record_lists; DROP TABLE subscription_vendors; DROP TABLE vendor_contacts; DROP TABLE vendors; DROP TABLE serial_items; DROP TABLE subscription_policies;
             DELETE FROM instance_hosts;
             DROP TABLE instance_parts; DROP TABLE part_keys;
             DROP TRIGGER koha_active_hold_ended;
             DROP TABLE import_catalog_cursors; DROP TABLE content_versions; DROP TABLE suggestion_costs; ALTER TABLE notices DROP COLUMN expires; ALTER TABLE notices DROP COLUMN guarantors; PRAGMA user_version = 145;",
        )
        .unwrap();
    drop(open(dir.path()));
    assert_eq!((links(dir.path()), named_parts(dir.path())), expected);
}

#[test]
fn the_rdf_of_a_linked_instance_names_its_hosts_and_parts() {
    use elzevir_app::rdf::{IriBase, RdfFormat, export_rdf};
    use elzevir_domain::catalog::InstanceId;

    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &catalog()[..2]);
    import(&store, &collection());
    let base = IriBase::new("https://biblioteca.example/bf");
    let turtle = |id| {
        export_rdf(&store, InstanceId(id), RdfFormat::Turtle, &base)
            .unwrap()
            .unwrap()
    };
    // The journal (1) has the article (2) by the article's `773`; the collection (3) has
    // its stories (4, 5) by its own `774`, and each story is part of it.
    assert!(turtle(1).contains("bf:hasPart <https://biblioteca.example/bf/instances/2>"));
    assert!(turtle(2).contains("bf:partOf <https://biblioteca.example/bf/instances/1>"));
    let collection = turtle(3);
    for part in [4, 5] {
        let expected = format!("bf:hasPart <https://biblioteca.example/bf/instances/{part}>");
        assert!(collection.contains(&expected), "{collection}");
    }
    assert!(turtle(4).contains("bf:partOf <https://biblioteca.example/bf/instances/3>"));
}

#[test]
fn the_screens_read_each_instance_s_hosts_and_a_host_s_parts_by_title() {
    use elzevir_app::host_view::{HostReader, ShownHost};
    use elzevir_domain::catalog::InstanceId;

    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut records = catalog();
    // Of the numbers it gives, the second is the journal's.
    records[3] = record(
        "903",
        "XX-Ficticia",
        "Artigo três",
        vec![
            host_field("(XX-Outro)123", "v. 9"),
            host_field("(XX-Ficticia)900", "v. 2"),
        ],
    );
    records.extend(collection());
    import(&store, &records);
    let ids: Vec<InstanceId> = (1..=9).map(InstanceId).collect();
    let hosts = store.hosts_of(&ids).unwrap();
    // "Artigo um" (2) is in the journal (1) at "v. 1, p. 1-9".
    let one = &hosts[&InstanceId(2)];
    assert_eq!(one.entries.len(), 1);
    assert!(
        matches!(&one.entries[0].host, ShownHost::Linked(host) if host.title == "Revista inventada")
    );
    assert_eq!(one.entries[0].place.as_deref(), Some("v. 1, p. 1-9"));
    // "Artigo quatro" (5) names a host outside the catalog: its numbers are shown.
    let four = &hosts[&InstanceId(5)];
    assert!(matches!(&four.entries[0].host, ShownHost::Described(host)
        if host.title.is_none() && host.numbers == ["(XX-Outro)123"]));
    // "Artigo cinco" (6) describes the journal by title only.
    assert!(
        matches!(&hosts[&InstanceId(6)].entries[0].host, ShownHost::Described(host)
        if host.title.as_deref() == Some("Revista inventada"))
    );
    // The journal has three parts; the collection (7) has two, and each story shows it
    // as its host through the collection's `774`.
    assert_eq!(hosts[&InstanceId(1)].parts, 3);
    assert_eq!(hosts[&InstanceId(7)].parts, 2);
    let first_story = &hosts[&InstanceId(8)];
    assert!(
        matches!(&first_story.entries[0].host, ShownHost::Linked(host) if host.title == "Coletânea inventada")
    );

    let parts = store.parts_of(InstanceId(1)).unwrap().unwrap();
    assert_eq!((parts.total, parts.hidden), (3, 0));
    let listed: Vec<(&str, Option<&str>)> = parts
        .parts
        .iter()
        .map(|part| (part.part.title.as_str(), part.place.as_deref()))
        .collect();
    assert_eq!(
        listed,
        [
            ("Artigo dois", Some("v. 1, p. 10-19")),
            ("Artigo três", Some("v. 2")),
            ("Artigo um", Some("v. 1, p. 1-9")),
        ]
    );
    // The library may list them by place, where page 9 comes before page 10 (item 20a).
    let database = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
    let listed_in = |order: &str| {
        database
            .execute("UPDATE staff_settings SET part_order = ?1", [order])
            .unwrap();
        let parts = store.parts_of(InstanceId(1)).unwrap().unwrap().parts;
        parts
            .into_iter()
            .map(|part| part.part.title)
            .collect::<Vec<_>>()
    };
    let (one, two, three) = ("Artigo um", "Artigo dois", "Artigo três");
    assert_eq!(listed_in("place"), [one, two, three]);
    assert_eq!(listed_in("place-desc"), [three, two, one]);
    assert_eq!(listed_in("title-desc"), [one, three, two]);
    // Nobody is their author, no year and no copy tells them apart: by title.
    for order in ["title", "author", "call-number", "acquired-desc"] {
        assert_eq!(listed_in(order), [two, three, one], "{order}");
    }
    assert!(store.parts_of(InstanceId(99)).unwrap().is_none());
    // Each linked Instance says whether the OPAC hides it (item 24).
    assert!(parts.parts.iter().all(|part| !part.part.opac_hidden));
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute(
            "UPDATE instances SET opac_hidden = 1 WHERE title = 'Artigo dois'",
            [],
        )
        .unwrap();
    let parts = store.parts_of(InstanceId(1)).unwrap().unwrap();
    let hidden: Vec<&str> = parts
        .parts
        .iter()
        .filter(|part| part.part.opac_hidden)
        .map(|part| part.part.title.as_str())
        .collect();
    assert_eq!(hidden, ["Artigo dois"]);
    // The count of hidden parts covers every part, and the OPAC's total leaves them out
    // (item 26).
    assert_eq!((parts.total, parts.hidden, parts.public_total()), (3, 1, 2));
}

/// A database as it was before the last migration, which links the hosts again, with `links`
/// changed by hand to what an older version left.
fn before_the_links_were_made_again(path: &Path, links: &str) {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .execute_batch(&format!("{links}; PRAGMA user_version = 488;"))
        .unwrap();
}

/// Migration 489: the links made before the title had a say are made again by the rules of
/// today, with nothing else touched (item 8; audit of rules, BIB-3).
#[test]
fn the_links_an_older_version_made_are_made_again_and_the_right_ones_stay() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let entry = |w: &str, title: &str| data(*b"773", *b"0 ", &[(b't', title), (b'w', w)]);
    let journal = "Revista de história";
    let records = [
        record("345", "BR-X", "Culinária paranaense", Vec::new()),
        record("346", "BR-X", journal, Vec::new()),
        record("1", "", "De fora", vec![entry("(BR-OUTRA)345", journal)]),
        record("2", "", "Outro título", vec![entry("345", journal)]),
        record("3", "", "Certo", vec![entry("346", journal)]),
        record("4", "", "Sem ligação", vec![entry("(BR-X)346", journal)]),
    ];
    import(&store, &records);
    drop(store);
    let right = [link("Certo", 0, journal), link("Sem ligação", 0, journal)];
    assert_eq!(links(dir.path()), right);
    let wrong = |part: &str| {
        format!(
            "INSERT INTO instance_hosts (part_id, entry, host_id)
             SELECT p.id, 0, h.id FROM instances p, instances h
             WHERE p.title = '{part}' AND h.title = 'Culinária paranaense'"
        )
    };
    before_the_links_were_made_again(
        dir.path(),
        &format!(
            "{}; {}; DELETE FROM instance_hosts
             WHERE part_id = (SELECT id FROM instances WHERE title = 'Sem ligação')",
            wrong("De fora"),
            wrong("Outro título")
        ),
    );
    assert_eq!(links(dir.path()).len(), 3);
    let versions = || {
        let of = |title| version(dir.path(), title);
        [
            "De fora",
            "Outro título",
            "Sem ligação",
            "Certo",
            journal,
            "Culinária paranaense",
        ]
        .map(of)
    };
    let (before, mark) = (versions(), last_effect(dir.path()));
    let store = open(dir.path());
    let mut out = Vec::new();
    export_marc21(&store, &mut out, &ExportOptions::default()).unwrap();
    assert_eq!(out, file(&records), "no record changes");
    drop(store);
    assert_eq!(links(dir.path()), right);
    let [one, two, three, others @ ..] = before;
    let after = versions();
    assert_eq!(after[..3], [one + 1, two + 1, three + 1]);
    assert_eq!(after[3..], others);
    assert_eq!(
        reindexed_since(dir.path(), mark),
        ["De fora", "Outro título", "Sem ligação"]
    );
    // Run again, it finds nothing to do.
    let mark = last_effect(dir.path());
    before_the_links_were_made_again(dir.path(), "");
    drop(open(dir.path()));
    assert_eq!((links(dir.path()), versions()), (right.to_vec(), after));
    assert!(reindexed_since(dir.path(), mark).is_empty());
}

/// A wrong link that closed a circle kept a right one out: both are put right in one run,
/// whichever comes first.
#[test]
fn a_wrong_link_that_closed_a_circle_gives_way_to_the_right_one() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let entry = |w: &str, title: &str| data(*b"773", *b"0 ", &[(b't', title), (b'w', w)]);
    let part = record("50", "", "Artigo", vec![entry("60", "Revista")]);
    let host = record("60", "", "Revista", vec![entry("50", "Outra coisa")]);
    import(&store, &[part, host]);
    drop(store);
    let right = [link("Artigo", 0, "Revista")];
    assert_eq!(links(dir.path()), right);
    before_the_links_were_made_again(
        dir.path(),
        "UPDATE instance_hosts SET part_id = host_id, host_id = part_id",
    );
    assert_eq!(links(dir.path()), [link("Revista", 0, "Artigo")]);
    drop(open(dir.path()));
    assert_eq!(links(dir.path()), right);
}
