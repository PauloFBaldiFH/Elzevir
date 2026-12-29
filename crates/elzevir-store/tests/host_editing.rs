// SPDX-License-Identifier: GPL-3.0-or-later
//! The "Contained in" field saved through the Instance edit: kept, described and linked
//! hosts, the control number a host without one gets, the refusals, and the generic
//! relations field that leaves host entries alone, and a new family created with its
//! hosts (docs/specs/catalog/parts-and-host.md, items 4, 15, 16, 21, 22 and 23).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::WorkChange;
use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogReader, CatalogRefusal, InstanceChange, InstanceUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::creating::new_record;
use elzevir_app::export::marc_record;
use elzevir_app::host_editing::{
    HostChoice, HostDescription, HostProblem, HostRefusal, HostTarget, NewPart,
};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_domain::catalog::InstanceId;
use elzevir_marc::{Field, Limits, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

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

/// A fictional record: its control number (none when empty), its title and other fields.
fn record(number: &str, title: &str, others: Vec<Field>) -> Record {
    let mut fields = Vec::new();
    if !number.is_empty() {
        fields.push(control(*b"001", number));
        fields.push(control(*b"003", "XX-Ficticia"));
    }
    fields.push(data(*b"245", *b"10", &[(b'a', title)]));
    fields.extend(others);
    Record {
        leader: *b"00000naa a2200000 i 4500",
        fields,
    }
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
    let mut file = Vec::new();
    for record in records {
        record.write_iso2709(&mut file).unwrap();
    }
    let report = import_marc21(file.as_slice(), store, &ImportOptions::default()).unwrap();
    assert_eq!(usize::try_from(report.imported).unwrap(), records.len());
}

fn id_of(path: &Path, title: &str) -> InstanceId {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM instances WHERE title = ?1",
            [title],
            |row| row.get(0).map(InstanceId),
        )
        .unwrap()
}

/// `(part, entry, host)` for every link, by record number.
fn links(path: &Path) -> Vec<(i64, i64, i64)> {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    let mut query = connection
        .prepare("SELECT part_id, entry, host_id FROM instance_hosts ORDER BY part_id, entry")
        .unwrap();
    query
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

fn set_hosts(
    store: &ElzevirStore,
    instance: InstanceId,
    hosts: Vec<HostChoice>,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let changes = vec![InstanceChange::Hosts(hosts)];
    edit(store, instance, changes)
}

fn edit(
    store: &ElzevirStore,
    instance: InstanceId,
    changes: Vec<InstanceChange>,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let view = store.instance(instance).unwrap().unwrap();
    let command = CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
        instance,
        row_version: view.version,
        changes,
    }));
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

fn choice(host: HostTarget, place: Option<&str>) -> HostChoice {
    HostChoice {
        host,
        place: place.map(str::to_owned),
    }
}

fn refused(
    problems: &[(usize, HostProblem)],
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    Err(CommandFailed::Rejected(WriteRefusal::Catalog(
        CatalogRefusal::Hosts(
            problems
                .iter()
                .map(|(row, problem)| HostRefusal {
                    row: *row,
                    problem: *problem,
                })
                .collect(),
        ),
    )))
}

/// The fields of `tag` of the exported record, as `(indicators, [(code, value)])`.
fn exported(
    store: &ElzevirStore,
    instance: InstanceId,
    tag: [u8; 3],
) -> Vec<(String, Vec<(char, String)>)> {
    let record = marc_record(store, instance, &Limits::default())
        .unwrap()
        .unwrap();
    record
        .fields
        .iter()
        .filter_map(|field| match field {
            Field::Data {
                tag: t,
                indicators,
                subfields,
            } if *t.as_bytes() == tag => Some((
                String::from_utf8(indicators.to_vec()).unwrap(),
                subfields
                    .iter()
                    .map(|s| {
                        (
                            char::from(s.code),
                            String::from_utf8(s.value.clone()).unwrap(),
                        )
                    })
                    .collect(),
            )),
            _ => None,
        })
        .collect()
}

fn control_of(store: &ElzevirStore, instance: InstanceId, tag: [u8; 3]) -> Option<String> {
    let record = marc_record(store, instance, &Limits::default())
        .unwrap()
        .unwrap();
    record.fields.iter().find_map(|field| match field {
        Field::Control { tag: t, value } if *t.as_bytes() == tag => {
            Some(String::from_utf8(value.clone()).unwrap())
        }
        _ => None,
    })
}

fn pairs(subfields: &[(char, &str)]) -> Vec<(char, String)> {
    subfields
        .iter()
        .map(|(code, value)| (*code, (*value).to_owned()))
        .collect()
}

#[test]
fn a_host_without_a_control_number_gets_its_record_number_and_the_part_links_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record(
                "",
                "Revista sem número",
                vec![
                    data(*b"022", *b"  ", &[(b'a', "1234-5679")]),
                    data(
                        *b"264",
                        *b" 1",
                        &[(b'a', "Cidade :"), (b'b', "Editora,"), (b'c', "2024.")],
                    ),
                ],
            ),
            record("p1", "Artigo inventado", Vec::new()),
        ],
    );
    let host = id_of(dir.path(), "Revista sem número");
    let part = id_of(dir.path(), "Artigo inventado");
    let host_version = store.instance(host).unwrap().unwrap().version;
    set_hosts(
        &store,
        part,
        vec![choice(HostTarget::Record(host), Some("v. 1, p. 3-9"))],
    )
    .unwrap();
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
    // The host's record number became its control number, and its version rose.
    assert_eq!(control_of(&store, host, *b"001"), Some(host.0.to_string()));
    assert_eq!(control_of(&store, host, *b"003"), None);
    assert!(store.instance(host).unwrap().unwrap().version > host_version);
    // The part's 773 is Koha's, from the host's record.
    assert_eq!(
        exported(&store, part, *b"773"),
        [(
            "0 ".to_owned(),
            pairs(&[
                ('t', "Revista sem número"),
                ('d', "Cidade : Editora, 2024"),
                ('x', "1234-5679"),
                ('w', &host.0.to_string()),
                ('g', "v. 1, p. 3-9"),
            ])
        )]
    );
    // Linking it again keeps its number.
    set_hosts(&store, part, vec![choice(HostTarget::Record(host), None)]).unwrap();
    assert_eq!(control_of(&store, host, *b"001"), Some(host.0.to_string()));
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
}

#[test]
fn a_kept_entry_changes_only_its_place_and_a_described_one_is_written_anew() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("h1", "Revista inventada", Vec::new()),
            record(
                "p1",
                "Artigo inventado",
                vec![data(
                    *b"773",
                    *b"18",
                    &[
                        (b'i', "Em:"),
                        (b'w', "(XX-Ficticia)h1"),
                        (b'g', "v. 1"),
                        (b'7', "nnas"),
                    ],
                )],
            ),
        ],
    );
    let host = id_of(dir.path(), "Revista inventada");
    let part = id_of(dir.path(), "Artigo inventado");
    set_hosts(
        &store,
        part,
        vec![
            choice(HostTarget::Kept(0), Some("v. 2")),
            choice(
                HostTarget::Described(HostDescription {
                    title: Some("Coletânea de fora".to_owned()),
                    isbn: Some("9788500000001".to_owned()),
                    ..HostDescription::default()
                }),
                Some("p. 40"),
            ),
        ],
    )
    .unwrap();
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
    assert_eq!(
        exported(&store, part, *b"773"),
        [
            (
                "18".to_owned(),
                pairs(&[
                    ('i', "Em:"),
                    ('w', "(XX-Ficticia)h1"),
                    ('g', "v. 2"),
                    ('7', "nnas"),
                ])
            ),
            (
                "0 ".to_owned(),
                pairs(&[
                    ('t', "Coletânea de fora"),
                    ('z', "9788500000001"),
                    ('g', "p. 40"),
                ])
            ),
        ]
    );
    // An empty list removes every entry, and the link with it.
    set_hosts(&store, part, Vec::new()).unwrap();
    assert!(links(dir.path()).is_empty());
    assert!(exported(&store, part, *b"773").is_empty());
}

#[test]
fn rows_that_cannot_be_hosts_are_refused_and_nothing_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("a1", "Coleção de cima", Vec::new()),
            record(
                "b1",
                "Livro do meio",
                vec![data(*b"773", *b"0 ", &[(b'w', "(XX-Ficticia)a1")])],
            ),
        ],
    );
    let top = id_of(dir.path(), "Coleção de cima");
    let middle = id_of(dir.path(), "Livro do meio");
    let before = links(dir.path());
    let version = store.instance(top).unwrap().unwrap().version;
    assert_eq!(
        set_hosts(
            &store,
            top,
            vec![
                choice(HostTarget::Record(top), None),
                choice(HostTarget::Record(middle), None),
                choice(HostTarget::Record(InstanceId(9999)), None),
                choice(HostTarget::Kept(0), None),
            ],
        ),
        refused(&[
            (0, HostProblem::Itself),
            (1, HostProblem::Circle),
            (2, HostProblem::Unknown),
            (3, HostProblem::Unknown),
        ])
    );
    // The middle book's own host twice: by its kept entry and by the record.
    assert_eq!(
        set_hosts(
            &store,
            middle,
            vec![
                choice(HostTarget::Kept(0), None),
                choice(HostTarget::Record(top), None),
                choice(HostTarget::Kept(0), None),
            ],
        ),
        refused(&[(1, HostProblem::Twice), (2, HostProblem::Twice)])
    );
    assert_eq!(links(dir.path()), before);
    assert_eq!(store.instance(top).unwrap().unwrap().version, version);
}

#[test]
fn a_number_another_record_has_is_refused_and_the_host_keeps_none() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("", "Revista sem número", Vec::new()),
            record("p1", "Artigo inventado", Vec::new()),
        ],
    );
    let host = id_of(dir.path(), "Revista sem número");
    let part = id_of(dir.path(), "Artigo inventado");
    // A record came with the host's record number as its own and no agency, so nothing
    // tells the two apart.
    let mut other = record(&host.0.to_string(), "Livro sem agência", Vec::new());
    other
        .fields
        .retain(|field| *field.tag().as_bytes() != *b"003");
    import(&store, &[other]);
    assert_eq!(
        set_hosts(&store, part, vec![choice(HostTarget::Record(host), None)]),
        refused(&[(0, HostProblem::Ambiguous)])
    );
    assert_eq!(control_of(&store, host, *b"001"), None);
    assert!(exported(&store, part, *b"773").is_empty());
}

/// Audit of rules, BIB-3: the agency tells the number of another catalog from the one here.
#[test]
fn the_number_of_another_catalog_does_not_stand_in_the_way() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("", "Revista sem número", Vec::new()),
            record("p1", "Artigo inventado", Vec::new()),
        ],
    );
    let host = id_of(dir.path(), "Revista sem número");
    let part = id_of(dir.path(), "Artigo inventado");
    let number = host.0.to_string();
    import(
        &store,
        &[record(&number, "Livro de outro catálogo", Vec::new())],
    );
    set_hosts(&store, part, vec![choice(HostTarget::Record(host), None)]).unwrap();
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
    assert_eq!(control_of(&store, host, *b"001"), Some(number));
}

#[test]
fn the_generic_relations_field_leaves_host_entries_alone() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("h1", "Revista inventada", Vec::new()),
            record(
                "p1",
                "Artigo inventado",
                vec![data(
                    *b"773",
                    *b"0 ",
                    &[(b'w', "(XX-Ficticia)h1"), (b'g', "v. 1")],
                )],
            ),
        ],
    );
    let host = id_of(dir.path(), "Revista inventada");
    let part = id_of(dir.path(), "Artigo inventado");
    let before = exported(&store, part, *b"773");
    edit(
        &store,
        part,
        vec![InstanceChange::Statements {
            property: "relation".to_owned(),
            statements: Vec::new(),
        }],
    )
    .unwrap();
    assert_eq!(exported(&store, part, *b"773"), before);
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
}

fn add_part(
    store: &ElzevirStore,
    title: &str,
    hosts: Vec<HostChoice>,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let record = new_record(vec![WorkChange::Title(title.to_owned())], Vec::new()).unwrap();
    let command = CatalogCommand::AddPart(Box::new(NewPart { record, hosts }));
    store
        .submit(WriteCommand::Catalog(command))
        .unwrap()
        .wait()
        .map(|output| {
            let WriteOutput::Catalog(output) = output else {
                panic!("unexpected output {output:?}");
            };
            output
        })
}

fn count(path: &Path, sql: &str) -> i64 {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row(sql, [], |row| row.get(0))
        .unwrap()
}

#[test]
fn a_new_part_is_created_with_its_hosts_in_one_command() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &[record("", "Coletânea inventada", Vec::new())]);
    let host = id_of(dir.path(), "Coletânea inventada");
    let output = add_part(
        &store,
        "Capítulo inventado",
        vec![
            choice(HostTarget::Record(host), Some("p. 11-30")),
            choice(
                HostTarget::Described(HostDescription {
                    title: Some("Revista que o catálogo não tem".to_owned()),
                    ..HostDescription::default()
                }),
                Some("v. 3"),
            ),
        ],
    )
    .unwrap();
    let CatalogOutput::Record { instance: part, .. } = output else {
        panic!("unexpected output {output:?}");
    };
    assert_eq!(part, id_of(dir.path(), "Capítulo inventado"));
    // The chosen host got its record number as its control number, and the part links it.
    assert_eq!(control_of(&store, host, *b"001"), Some(host.0.to_string()));
    assert_eq!(links(dir.path()), [(part.0, 0, host.0)]);
    assert_eq!(
        exported(&store, part, *b"773"),
        [
            (
                "0 ".to_owned(),
                pairs(&[
                    ('t', "Coletânea inventada"),
                    ('w', &host.0.to_string()),
                    ('g', "p. 11-30"),
                ])
            ),
            (
                "0 ".to_owned(),
                pairs(&[('t', "Revista que o catálogo não tem"), ('g', "v. 3")])
            ),
        ]
    );
    assert_eq!(
        count(
            dir.path(),
            "SELECT count(*) FROM audit_log WHERE kind = 'catalog.add_part'"
        ),
        1
    );
}

#[test]
fn a_refused_host_leaves_no_new_part_behind() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &[record("h1", "Coletânea inventada", Vec::new())]);
    let host = id_of(dir.path(), "Coletânea inventada");
    let instances = count(dir.path(), "SELECT count(*) FROM instances");
    assert_eq!(
        add_part(
            &store,
            "Capítulo recusado",
            vec![
                choice(HostTarget::Record(host), None),
                choice(HostTarget::Record(InstanceId(9_999)), None),
                choice(HostTarget::Record(host), None),
            ],
        ),
        refused(&[(1, HostProblem::Unknown), (2, HostProblem::Twice)])
    );
    assert_eq!(
        count(dir.path(), "SELECT count(*) FROM instances"),
        instances
    );
    assert!(links(dir.path()).is_empty());
}

/// The Instances queued for the index after outbox entry `mark`, each once, in order.
fn reindexed_since(path: &Path, mark: i64) -> Vec<i64> {
    let connection = rusqlite::Connection::open(path.join("elzevir.db")).unwrap();
    let mut query = connection
        .prepare(
            "SELECT DISTINCT json_extract(payload, '$.instance') FROM effect_outbox
             WHERE id > ?1 AND kind = 'catalog.reindex_instance' ORDER BY 1",
        )
        .unwrap();
    query
        .query_map([mark], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

#[test]
fn a_part_s_index_document_follows_its_host_s_title() {
    // docs/specs/catalog/parts-and-host.md, item 25.
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            record("h1", "Revista inventada", Vec::new()),
            record(
                "p1",
                "Artigo inventado",
                vec![data(*b"773", *b"0 ", &[(b'w', "(XX-Ficticia)h1")])],
            ),
            record(
                "p2",
                "Artigo de fora",
                vec![data(*b"773", *b"0 ", &[(b't', "Anais inventados")])],
            ),
        ],
    );
    let host = id_of(dir.path(), "Revista inventada");
    let part = id_of(dir.path(), "Artigo inventado");
    let outside = id_of(dir.path(), "Artigo de fora");
    // The part reads its linked host's title and number; a described host its title.
    let hosts = store.instance(part).unwrap().unwrap().hosts;
    assert_eq!(hosts.titles, ["Revista inventada"]);
    assert_eq!(hosts.records, [host]);
    let hosts = store.instance(outside).unwrap().unwrap().hosts;
    assert_eq!(hosts.titles, ["Anais inventados"]);
    assert!(hosts.records.is_empty());
    assert!(
        store
            .instance(host)
            .unwrap()
            .unwrap()
            .hosts
            .titles
            .is_empty()
    );
    // A new place leaves the parts' documents alone; a new title queues them.
    let mark = count(dir.path(), "SELECT max(id) FROM effect_outbox");
    let place = vec![InstanceChange::Place(Some("Cidade inventada".to_owned()))];
    edit(&store, host, place).unwrap();
    assert_eq!(reindexed_since(dir.path(), mark), [host.0]);
    let mark = count(dir.path(), "SELECT max(id) FROM effect_outbox");
    let title = vec![InstanceChange::Title("Revista renomeada".to_owned())];
    edit(&store, host, title).unwrap();
    assert_eq!(reindexed_since(dir.path(), mark), [host.0, part.0]);
    assert_eq!(
        store.instance(part).unwrap().unwrap().hosts.titles,
        ["Revista renomeada"]
    );
}
