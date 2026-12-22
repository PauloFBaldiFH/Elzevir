// SPDX-License-Identifier: GPL-3.0-or-later
//! The links that linking entries make between records of the catalog
//! (docs/specs/catalog/linking-entries.md, items 13 to 17). Every record is fictional.
#![expect(
    clippy::unwrap_used,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::StatementReader;
use elzevir_app::catalog::{CatalogCommand, StatementsUpdate};
use elzevir_app::commands::WriteCommand;
use elzevir_app::cords::{Block, CordEnd, CordReader, Relation};
use elzevir_app::host_view::ShownHost;
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::linking::{LinkReader, MAX_CHAIN, Side};
use elzevir_domain::catalog::{InstanceId, WorkId};
use elzevir_domain::statement::{EntityKind, EntityRef};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

fn field(tag: [u8; 3], indicators: [u8; 2], subfields: &[(u8, &str)]) -> Field {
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

/// A serial with its control number, of the fictional agency, and its linking entries.
fn serial(number: &str, title: &str, others: Vec<Field>) -> Record {
    let control = |tag: [u8; 3], value: &str| Field::Control {
        tag: Tag::new(tag),
        value: value.as_bytes().to_vec(),
    };
    let mut fields = vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        field(*b"245", *b"00", &[(b'a', title)]),
    ];
    fields.extend(others);
    fields.sort_by_key(|field| *field.tag().as_bytes());
    Record {
        leader: *b"00000nas a2200000 a 4500",
        fields,
    }
}

/// An entry that names a record by its control number.
fn names(tag: [u8; 3], second: u8, title: &str, number: &str) -> Field {
    field(
        tag,
        [b'0', second],
        &[(b't', title), (b'w', &format!("(XX-Ficticia){number}"))],
    )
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
    assert!(report.failures.is_empty(), "{:?}", report.failures);
}

/// The bulletin became a review, which became a journal.
fn renamed() -> [Record; 3] {
    [
        serial(
            "1",
            "Boletim do Farol",
            vec![names(*b"785", b'0', "Revista da Costa", "2")],
        ),
        serial(
            "2",
            "Revista da Costa",
            vec![
                names(*b"780", b'0', "Boletim do Farol", "1"),
                names(*b"785", b'0', "Jornal das Marés", "3"),
            ],
        ),
        serial(
            "3",
            "Jornal das Marés",
            vec![names(*b"780", b'0', "Revista da Costa", "2")],
        ),
    ]
}

/// The Instance with `title`.
fn number(path: &Path, title: &str) -> i64 {
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .query_row(
            "SELECT id FROM instances WHERE title = ?1",
            [title],
            |row| row.get(0),
        )
        .unwrap()
}

fn title(other: &ShownHost) -> String {
    match other {
        ShownHost::Linked(linked) => linked.title.clone(),
        ShownHost::Described(described) => {
            format!("({})", described.title.clone().unwrap_or_default())
        }
    }
}

/// The chain of a record: titles in order, one only described in parentheses, the record
/// itself in brackets.
fn chain(store: &ElzevirStore, instance: i64) -> Vec<String> {
    store
        .chain_of(InstanceId(instance))
        .unwrap()
        .iter()
        .map(|step| match step.side {
            None => format!("[{}]", title(&step.other)),
            Some(_) => title(&step.other),
        })
        .collect()
}

/// `relationship title`, a line for each link of a record.
fn links(store: &ElzevirStore, instance: i64) -> Vec<String> {
    let instance = InstanceId(instance);
    store
        .links_of(&[instance])
        .unwrap()
        .remove(&instance)
        .unwrap_or_default()
        .iter()
        .map(|link| format!("{} {}", link.relationship, title(&link.other)))
        .collect()
}

#[test]
fn a_serial_renamed_twice_has_one_chain_whichever_record_came_first() {
    let [first, second, third] = renamed();
    for order in [
        [first.clone(), second.clone(), third.clone()],
        [third, second, first],
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        for record in order {
            import(&store, &[record]);
        }
        let at = |title: &str| number(dir.path(), title);
        for (itself, expected) in [
            (
                "Boletim do Farol",
                ["[Boletim do Farol]", "Revista da Costa", "Jornal das Marés"],
            ),
            (
                "Revista da Costa",
                ["Boletim do Farol", "[Revista da Costa]", "Jornal das Marés"],
            ),
            (
                "Jornal das Marés",
                ["Boletim do Farol", "Revista da Costa", "[Jornal das Marés]"],
            ),
        ] {
            assert_eq!(chain(&store, at(itself)), expected);
        }
        // Both records say the relation, and each shows it once.
        assert_eq!(
            links(&store, at("Revista da Costa")),
            [
                "continuationof Boletim do Farol",
                "continuedby Jornal das Marés"
            ]
        );
        assert_eq!(
            links(&store, at("Boletim do Farol")),
            ["continuedby Revista da Costa"]
        );
    }
}

/// Only one of the records has the field: the other reads it the other way round, and
/// nothing is written in it.
#[test]
fn a_relation_that_one_record_says_is_read_from_the_other() {
    for (tag, second, said, inverse) in [
        (*b"780", b'0', "continuationof", "continuedby"),
        (*b"780", b'1', "continuedinpart", "continuedinpartby"),
        (*b"780", b'4', "mergerof", "mergedtoform"),
        (*b"780", b'5', "absorptionof", "absorbedby"),
        (*b"780", b'7', "separatedfrom", "splitinto"),
        (*b"785", b'0', "continuedby", "continuationof"),
        (*b"785", b'6', "splitinto", "separatedfrom"),
        (*b"765", b' ', "translationof", "translatedas"),
        (*b"770", b' ', "supplement", "supplementto"),
        (*b"787", b' ', "relatedwork", "relatedwork"),
        (*b"776", b' ', "otherphysicalformat", "otherphysicalformat"),
        (*b"777", b' ', "issuedwith", "issuedwith"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let store = open(dir.path());
        import(
            &store,
            &[
                serial("1", "Boletim", vec![names(tag, second, "Revista", "2")]),
                serial("2", "Revista", Vec::new()),
            ],
        );
        assert_eq!(links(&store, 1), [format!("{said} Revista")]);
        assert_eq!(links(&store, 2), [format!("{inverse} Boletim")]);
        let written = store
            .statements(EntityRef {
                entity: EntityKind::Work,
                id: 2,
            })
            .unwrap();
        assert!(written.iter().all(|s| s.property != "relation"));
    }
}

#[test]
fn an_entry_is_linked_by_a_number_and_never_by_a_title() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let issn = |value: &str| field(*b"022", *b"  ", &[(b'a', value)]);
    let entry = |subfields: &[(u8, &str)]| field(*b"780", *b"00", subfields);
    import(
        &store,
        &[
            serial("1", "Boletim", vec![issn("1234-5679")]),
            serial("2", "Gazeta", vec![issn("2049-3630")]),
            serial("3", "Folha", vec![issn("2049-3630")]),
            serial(
                "4",
                "Pelo ISSN",
                vec![entry(&[(b't', "Boletim"), (b'x', "1234 5679")])],
            ),
            serial("5", "Pelo título", vec![entry(&[(b't', "Boletim")])]),
            // Two records have this ISSN, so it names neither.
            serial(
                "6",
                "Dois com o número",
                vec![entry(&[(b't', "Gazeta"), (b'x', "2049-3630")])],
            ),
            // The control number is not here, and the ISSN is.
            serial(
                "7",
                "Pelo segundo número",
                vec![entry(&[
                    (b't', "Boletim"),
                    (b'x', "1234-5679"),
                    (b'w', "(XX-Outra)99"),
                ])],
            ),
            serial(
                "8",
                "Ela mesma",
                vec![names(*b"780", b'0', "Ela mesma", "8")],
            ),
            serial("9", "Só o número", vec![entry(&[(b'x', "0000-0019")])]),
        ],
    );
    let said: Vec<Vec<String>> = (4..=8).map(|id| links(&store, id)).collect();
    assert_eq!(
        said,
        [
            ["continuationof Boletim"],
            ["continuationof (Boletim)"],
            ["continuationof (Gazeta)"],
            ["continuationof Boletim"],
            ["continuationof (Ela mesma)"],
        ]
    );
    assert_eq!(
        links(&store, 1),
        ["continuedby Pelo ISSN", "continuedby Pelo segundo número"]
    );
    // A resource known by its number alone is named by it.
    let only = store.links_of(&[InstanceId(9)]).unwrap();
    let [link] = only[&InstanceId(9)].as_slice() else {
        panic!("one link")
    };
    let ShownHost::Described(described) = &link.other else {
        panic!("not in the catalog")
    };
    assert_eq!(described.numbers, ["0000-0019"]);
}

#[test]
fn a_circle_a_merger_and_a_split_show_each_title_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            // 1 and 2 merged to form 3, which split into 4 and one that is not here.
            serial("1", "Boletim", vec![names(*b"785", b'7', "Jornal", "3")]),
            serial("2", "Revista", vec![names(*b"785", b'7', "Jornal", "3")]),
            serial(
                "3",
                "Jornal",
                vec![
                    names(*b"780", b'4', "Boletim", "1"),
                    names(*b"780", b'4', "Revista", "2"),
                    names(*b"785", b'6', "Folha", "4"),
                    field(*b"785", *b"06", &[(b't', "Gazeta")]),
                ],
            ),
            serial("4", "Folha", vec![names(*b"780", b'7', "Jornal", "3")]),
            // 5 and 6 continue each other.
            serial("5", "Mar", vec![names(*b"785", b'0', "Rio", "6")]),
            serial("6", "Rio", vec![names(*b"785", b'0', "Mar", "5")]),
        ],
    );
    let mut merged = chain(&store, 3);
    merged[..2].sort();
    assert_eq!(
        merged,
        ["Boletim", "Revista", "[Jornal]", "Folha", "(Gazeta)"]
    );
    assert_eq!(
        chain(&store, 1),
        ["[Boletim]", "Jornal", "Folha", "(Gazeta)"]
    );
    assert_eq!(chain(&store, 5).len(), 2);
    assert_eq!(chain(&store, 6).len(), 2);
}

#[test]
fn a_chain_stops_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let records: Vec<Record> = (1..=MAX_CHAIN + 5)
        .map(|at| {
            let next = (at + 1).to_string();
            serial(
                &at.to_string(),
                &format!("Título {at}"),
                vec![names(*b"785", b'0', "Seguinte", &next)],
            )
        })
        .collect();
    import(&store, &records);
    let steps = store.chain_of(InstanceId(1)).unwrap();
    assert_eq!(steps.len(), MAX_CHAIN + 1);
    assert!(steps[1..].iter().all(|step| step.side == Some(Side::Later)));
}

/// A record that leaves takes its own relations; one that names it keeps its text, and
/// finds it again when it comes back or another takes its number.
#[test]
fn a_record_that_leaves_becomes_text_and_is_found_again_when_it_returns() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let [first, second, third] = renamed();
    import(&store, &[first, second.clone(), third]);
    let versions = || -> Vec<i64> {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut query = connection
            .prepare(
                "SELECT row_version FROM instances WHERE title <> 'Revista da Costa' ORDER BY id",
            )
            .unwrap();
        let rows = query.query_map([], |row| row.get(0)).unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let before = versions();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "PRAGMA foreign_keys = ON;
             DELETE FROM instances WHERE id = 2; DELETE FROM works WHERE id = 2;",
        )
        .unwrap();
    assert_eq!(
        chain(&store, 1),
        ["[Boletim do Farol]", "(Revista da Costa)"]
    );
    assert_eq!(
        chain(&store, 3),
        ["(Revista da Costa)", "[Jornal das Marés]"]
    );

    import(&store, &[second]);
    assert_eq!(
        chain(&store, 1),
        ["[Boletim do Farol]", "Revista da Costa", "Jornal das Marés"]
    );
    assert_eq!(versions(), before);
}

#[test]
fn the_index_follows_an_edit_and_is_the_same_when_built_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(&store, &renamed());
    let work = EntityRef {
        entity: EntityKind::Work,
        id: 2,
    };
    // The cataloger removes "continues"; the bulletin still says it.
    let mut statements = store.statements(work).unwrap();
    let first = statements
        .iter()
        .position(|statement| statement.property == "relation")
        .unwrap();
    statements.remove(first);
    store
        .submit(WriteCommand::Catalog(CatalogCommand::SetStatements(
            Box::new(StatementsUpdate {
                subject: work,
                row_version: store.version(work).unwrap().unwrap(),
                statements,
            }),
        )))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(
        links(&store, 2),
        [
            "continuedby Jornal das Marés",
            "continuationof Boletim do Farol"
        ]
    );
    assert_eq!(links(&store, 1), ["continuedby Revista da Costa"]);
    let index = || -> Vec<(i64, i64, String)> {
        let connection = rusqlite::Connection::open(dir.path().join("elzevir.db")).unwrap();
        let mut query = connection
            .prepare("SELECT owner_id, entry, key FROM work_link_keys ORDER BY 1, 2, 3")
            .unwrap();
        let rows = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))
            .unwrap();
        rows.collect::<Result<_, _>>().unwrap()
    };
    let written = index();
    assert_eq!(written.len(), 3);
    store.shutdown().unwrap();
    rusqlite::Connection::open(dir.path().join("elzevir.db"))
        .unwrap()
        .execute_batch(
            "DROP TABLE work_link_keys; DROP TABLE instance_link_keys;
             PRAGMA user_version = 244;",
        )
        .unwrap();
    let store = open(dir.path());
    assert_eq!(index(), written);
    assert_eq!(chain(&store, 3).len(), 3);
}

#[test]
fn the_list_of_cords_goes_to_the_linked_work_and_names_the_others() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    import(
        &store,
        &[
            serial(
                "1",
                "Boletim",
                vec![
                    names(*b"785", b'0', "Revista", "2"),
                    field(*b"770", *b"0 ", &[(b't', "Suplemento")]),
                ],
            ),
            serial("2", "Revista", Vec::new()),
        ],
    );
    let cords = |block: Block| {
        let list = store.cords(block, 0, 50).unwrap().unwrap();
        list.cords
            .into_iter()
            .filter(|cord| matches!(cord.relation, Relation::Linked(_)))
            .collect::<Vec<_>>()
    };
    let own = cords(Block::Work(WorkId(1)));
    assert_eq!(own.len(), 2);
    assert_eq!(own[0].relation, Relation::Linked("supplement"));
    assert_eq!(own[0].to, CordEnd::Described("Suplemento".to_owned()));
    assert!(own[0].family.is_none());
    assert_eq!(own[1].relation, Relation::Linked("continuedby"));
    assert_eq!(own[1].to, CordEnd::Work(WorkId(2), "Revista".to_owned()));
    assert!(own[1].family.is_some());
    let other = cords(Block::Work(WorkId(2)));
    assert_eq!(other.len(), 1);
    assert_eq!(other[0].relation, Relation::Linked("continuationof"));
}

/// Thousands of records may name one: the list counts them all, and reads in full only the
/// ones of the page.
#[test]
fn a_record_that_many_name_has_every_one_in_its_list_by_pages() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut records = vec![serial("1", "Boletim", Vec::new())];
    records.extend((2..=121).map(|at| {
        let entry = names(*b"787", b' ', "Boletim", "1");
        serial(&at.to_string(), &format!("Estudo {at}"), vec![entry])
    }));
    import(&store, &records);
    let block = Block::Work(WorkId(1));
    let first = store.cords(block, 0, 50).unwrap().unwrap();
    // Its own Instance, and the 120.
    assert_eq!((first.total, first.cords.len()), (121, 50));
    let last = store.cords(block, 100, 50).unwrap().unwrap();
    assert_eq!(last.cords.len(), 21);
    assert_eq!(
        last.cords[20].to,
        CordEnd::Work(WorkId(121), "Estudo 121".to_owned())
    );
}

/// The time and the disk the index takes to build in a library of 300,000 serials that all
/// name another, and the time to read a chain and a list there.
#[test]
#[ignore = "measurement: run with --release -- --ignored --nocapture"]
fn measure_the_index_of_a_large_catalog() {
    const RECORDS: usize = 300_000;
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let mut file = Vec::new();
    for at in 1..=RECORDS {
        // Every tenth starts a chain; one record is named by 5,000 others.
        let mut entries = Vec::new();
        if at % 10 != 0 {
            entries.push(names(*b"785", b'0', "Seguinte", &(at + 1).to_string()));
        }
        if (2..=5_001).contains(&at) {
            entries.push(names(*b"787", b' ', "Revista 1", "1"));
        }
        serial(&at.to_string(), &format!("Revista {at}"), entries)
            .write_iso2709(&mut file)
            .unwrap();
    }
    import_marc21(file.as_slice(), &store, &ImportOptions::default()).unwrap();
    drop(file);
    store.shutdown().unwrap();
    let path = dir.path().join("elzevir.db");
    let megabytes = |name: &str| {
        std::fs::metadata(dir.path().join(name)).map_or(0, |found| found.len()) / 1_000_000
    };
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(
            "DROP TABLE work_link_keys; DROP TABLE instance_link_keys;
             PRAGMA user_version = 244; VACUUM;",
        )
        .unwrap();
    let before = megabytes("elzevir.db");
    let start = std::time::Instant::now();
    let store = open(dir.path());
    println!(
        "index of {RECORDS} records: {:?}; database {before} MB, then {} MB and a log of {} MB",
        start.elapsed(),
        megabytes("elzevir.db"),
        megabytes("elzevir.db-wal"),
    );
    let start = std::time::Instant::now();
    assert_eq!(store.chain_of(InstanceId(200_005)).unwrap().len(), 10);
    println!("a chain of 10: {:?}", start.elapsed());
    let start = std::time::Instant::now();
    let list = store.cords(Block::Work(WorkId(1)), 0, 50).unwrap().unwrap();
    println!("a list of {}: {:?}", list.total, start.elapsed());
}
