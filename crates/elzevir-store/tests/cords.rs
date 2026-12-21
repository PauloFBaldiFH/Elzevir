// SPDX-License-Identifier: GPL-3.0-or-later
//! The relations of each block of the canvas on the real store
//! (docs/specs/catalog/cord-list.md, items 2 to 7). Every record is fictional.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::path::Path;

use elzevir_app::catalog::ShelfSignal;
use elzevir_app::cords::{Block, Cord, CordEnd, CordList, CordReader, Relation};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::listing::FamilyHead;
use elzevir_domain::catalog::{
    AgentId, HubId, InstanceId, ItemId, SubjectId, WorkId, WorkRelationKind,
};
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

fn record(number: &str, title: &str, others: Vec<Field>) -> Record {
    let mut fields = vec![
        Field::Control {
            tag: Tag::new(*b"001"),
            value: number.as_bytes().to_vec(),
        },
        field(*b"245", *b"10", &[(b'a', title)]),
    ];
    fields.extend(others);
    Record {
        leader: *b"00000nam a2200000 a 4500",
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

/// Imports `records`, then runs `sql` on the database at rest.
fn library(path: &Path, records: &[Record], sql: &str) -> ElzevirStore {
    let store = open(path);
    let mut file = Vec::new();
    for record in records {
        record.write_iso2709(&mut file).unwrap();
    }
    let report = import_marc21(&store, file.as_slice(), &ImportOptions::default()).unwrap();
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    store.shutdown().unwrap();
    rusqlite::Connection::open(path.join("elzevir.db"))
        .unwrap()
        .execute_batch(sql)
        .unwrap();
    open(path)
}

fn read(store: &ElzevirStore, block: Block) -> CordList {
    store.cords(block, 0, 50).unwrap().unwrap()
}

/// `relation name [roles]`, a line per relation.
fn lines(list: &CordList) -> Vec<String> {
    list.cords.iter().map(line).collect()
}

fn line(cord: &Cord) -> String {
    let name = match &cord.to {
        CordEnd::Hub(_, name)
        | CordEnd::Work(_, name)
        | CordEnd::Agent(_, _, name)
        | CordEnd::Subject(_, _, name)
        | CordEnd::Described(name)
        | CordEnd::Instance { title: name, .. } => name.clone(),
        CordEnd::Item { barcode, .. } => barcode.clone().unwrap(),
    };
    let mut line = format!("{:?} {name}", cord.relation);
    for extra in cord.roles.iter().chain(&cord.place) {
        line.push_str(" / ");
        line.push_str(extra);
    }
    line
}

const ITEMS: &str = "
    INSERT INTO branches (id, name) VALUES (1, 'Central');
    INSERT INTO circulation_policies (id, name) VALUES (1, 'Livro');
    INSERT INTO items (id, instance_id, barcode, home_branch, holding_branch, policy_id, lost)
        VALUES (21, 1, '000201', 1, 1, 1, 0), (22, 1, '000202', 1, 1, 1, 1);";

#[test]
fn a_work_lists_every_relation_with_the_role_the_record_gives() {
    let data = tempfile::tempdir().unwrap();
    let store = library(
        data.path(),
        &[
            record(
                "1",
                "Caminho da memoria",
                vec![
                    field(
                        *b"100",
                        *b"1 ",
                        &[(b'a', "Andrade, Lucia Ferraz"), (b'e', "author")],
                    ),
                    field(*b"240", *b"10", &[(b'a', "Memory road")]),
                    field(*b"440", *b" 0", &[(b'a', "Rios do sul")]),
                    field(*b"650", *b" 4", &[(b'a', "Geografia")]),
                    field(*b"651", *b" 4", &[(b'a', "Vale Fundo")]),
                    field(
                        *b"700",
                        *b"1 ",
                        &[(b'a', "Gusmao, Iris"), (b'e', "illustrator")],
                    ),
                    field(*b"700", *b"1 ", &[(b'a', "Prado, Caio")]),
                    field(
                        *b"700",
                        *b"1 ",
                        &[(b'a', "Gusmao, Iris"), (b'e', "translator")],
                    ),
                ],
            ),
            record("2", "Caminho azul", Vec::new()),
            record("3", "Atlas", Vec::new()),
        ],
        "INSERT INTO work_relations (work_id, position, kind, related_work_id)
             VALUES (1, 0, 5, 2), (3, 0, 4, 1);",
    );
    let list = read(&store, Block::Work(WorkId(1)));
    assert_eq!(
        lines(&list),
        [
            "ExpressionOf Memory road",
            "WrittenBy Andrade, Lucia Ferraz / author",
            "Contribution Gusmao, Iris / illustrator / translator",
            "Contribution Prado, Caio",
            "About Geografia",
            "About Vale Fundo",
            "HasInstance Caminho da memoria",
            "Work(ContinuationOf) Caminho azul",
            "WorkInverse(SupplementTo) Atlas",
            "InSeries Rios do sul",
        ]
    );
    assert_eq!(list.total, 10);
    assert!(!list.cords[2].lacks_role());
    assert!(list.cords[3].lacks_role());
    // Another Work is in its own family; an authority is in the family of the list.
    let head = |cord: &Cord| cord.family.as_ref().map(|family| family.head);
    assert_eq!(head(&list.cords[1]), Some(FamilyHead::Hub(HubId(1))));
    assert_eq!(head(&list.cords[7]), Some(FamilyHead::Work(WorkId(2))));
    assert_eq!(head(&list.cords[9]), None);

    // The same relation from its other end, stored once.
    assert_eq!(
        lines(&read(&store, Block::Work(WorkId(2)))),
        [
            "HasInstance Caminho azul",
            "WorkInverse(ContinuationOf) Caminho da memoria"
        ]
    );
    assert_eq!(
        lines(&read(&store, Block::Hub(HubId(1)))),
        ["HasExpression Caminho da memoria"]
    );
    let agent = list.cords[2].to.block().unwrap();
    assert_eq!(
        lines(&read(&store, agent)),
        ["ContributesTo Caminho da memoria / illustrator / translator"]
    );
    let main = read(&store, list.cords[1].to.block().unwrap());
    assert_eq!(main.cords[0].relation, Relation::MainEntryOf);
    assert_eq!(main.family.unwrap().title, "Memory road");
    let subject = list.cords[4].to.block().unwrap();
    assert_eq!(
        lines(&read(&store, subject)),
        ["SubjectOf Caminho da memoria"]
    );
}

#[test]
fn an_instance_lists_its_work_hosts_items_and_parts() {
    let data = tempfile::tempdir().unwrap();
    let store = library(
        data.path(),
        &[
            record("10", "Revista do vale", Vec::new()),
            record(
                "11",
                "Um artigo",
                vec![
                    field(*b"773", *b"0 ", &[(b'w', "10"), (b'g', "v. 2, p. 7")]),
                    field(*b"773", *b"0 ", &[(b't', "Outra revista"), (b'g', "v. 9")]),
                ],
            ),
        ],
        ITEMS,
    );
    let host = read(&store, Block::Instance(InstanceId(1)));
    assert_eq!(
        lines(&host),
        [
            "InstanceOf Revista do vale",
            "HasItem 000201",
            "HasItem 000202",
            "HasPart Um artigo / v. 2, p. 7",
        ]
    );
    let CordEnd::Item { signal, .. } = &host.cords[2].to else {
        panic!("{:?}", host.cords[2]);
    };
    assert_eq!(*signal, ShelfSignal::OutOfCirculation);
    assert_eq!(
        lines(&read(&store, Block::Instance(InstanceId(2)))),
        [
            "InstanceOf Um artigo",
            "ContainedIn Revista do vale / v. 2, p. 7",
            "ContainedIn Outra revista / v. 9",
        ]
    );
    let item = read(&store, Block::Item(ItemId(22)));
    assert_eq!(lines(&item), ["ItemOf Revista do vale"]);
    assert_eq!(
        item.family.unwrap().head,
        FamilyHead::Work(WorkId(1)),
        "an Item is in its Work's family"
    );
}

#[test]
fn a_long_list_is_read_a_page_at_a_time_and_an_unknown_block_is_none() {
    let data = tempfile::tempdir().unwrap();
    let records: Vec<Record> = (0..7)
        .map(|n| {
            record(
                &n.to_string(),
                &format!("Volume {}", 9 - n),
                vec![field(*b"650", *b" 4", &[(b'a', "Rios")])],
            )
        })
        .collect();
    let store = library(data.path(), &records, "");
    let page = |from| {
        let list = store
            .cords(Block::Subject(SubjectId(1)), from, 3)
            .unwrap()
            .unwrap();
        assert_eq!(list.total, 7);
        lines(&list)
    };
    // By title, as the listing sorts them, not by id.
    assert_eq!(
        page(0),
        [
            "SubjectOf Volume 3",
            "SubjectOf Volume 4",
            "SubjectOf Volume 5"
        ]
    );
    assert_eq!(page(6), ["SubjectOf Volume 9"]);
    assert!(page(9).is_empty());
    for block in [
        Block::Hub(HubId(1)),
        Block::Work(WorkId(99)),
        Block::Instance(InstanceId(99)),
        Block::Item(ItemId(99)),
        Block::Agent(AgentId(99)),
        Block::Subject(SubjectId(99)),
    ] {
        assert_eq!(store.cords(block, 0, 3).unwrap(), None, "{block:?}");
    }
    let kind = WorkRelationKind::ContinuationOf;
    assert_ne!(Relation::Work(kind), Relation::WorkInverse(kind));
}
