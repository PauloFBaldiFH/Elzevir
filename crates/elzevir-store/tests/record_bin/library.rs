// SPDX-License-Identifier: GPL-3.0-or-later
//! A catalog with one record whose every column is filled, and the commands on it.
//! Fictional records and people only.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, StatementReader, StatementsUpdate,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::import::{ImportOptions, import_marc21};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::record_bin::{Restore, RestoreDeletion, RestoreRefusal, Restored, RestoredItems};
use elzevir_app::staff::{Permission, StaffId};
use elzevir_data::bibframe::{self, PropertyKind, properties_of};
use elzevir_data::vocabulary;
use elzevir_domain::catalog::ItemId;
use elzevir_domain::statement::{EntityKind, EntityRef, Resource, Statement, Value, is_typed};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};
use rusqlite::Connection;

/// What a command answered.
pub(crate) type Answer = Result<CatalogOutput, CommandFailed<WriteRefusal>>;

/// The numbers of the full record.
#[derive(Clone, Copy)]
pub(crate) struct Full {
    pub(crate) hub: i64,
    pub(crate) work: i64,
    pub(crate) instance: i64,
    /// The Item with every column filled.
    pub(crate) item: i64,
    /// The Item with the fewest.
    pub(crate) plain: i64,
    /// Another record's Work.
    pub(crate) other_work: i64,
    /// Another record's Instance.
    pub(crate) other: i64,
}

pub(crate) struct Library {
    dir: tempfile::TempDir,
    pub(crate) path: PathBuf,
    pub(crate) store: ElzevirStore,
    /// May delete Items and records, and catalog.
    pub(crate) staff: StaffId,
    pub(crate) full: Full,
}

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

/// The record that will be whole: it says its own number, hosts, parts and related titles
/// that are not in the catalog, agents and subjects with their links, and two Items.
fn full_record() -> Vec<Field> {
    vec![
        control(*b"001", "9660001"),
        control(*b"003", "XX-Ficticia"),
        data(
            *b"020",
            *b"  ",
            &[(b'a', "9786500000009"), (b'q', "brochura")],
        ),
        data(*b"022", *b"  ", &[(b'a', "2966-000X")]),
        data(
            *b"041",
            *b"1 ",
            &[(b'a', "por"), (b'a', "eng"), (b'h', "fre")],
        ),
        data(*b"082", *b"04", &[(b'a', "869.3"), (b'2', "23")]),
        data(
            *b"100",
            *b"1 ",
            &[(b'a', "Fictício, Autor"), (b'4', "aut"), (b'0', "(XX)a1")],
        ),
        data(*b"245", *b"12", &[(b'a', "O registro inteiro")]),
        data(*b"500", *b"  ", &[(b'a', "Nota do registro")]),
        data(
            *b"650",
            *b" 7",
            &[
                (b'a', "Assunto um"),
                (b'z', "Cidade Fictícia"),
                (b'2', "bnaf"),
                (b'0', "(XX)s1"),
            ],
        ),
        data(
            *b"650",
            *b" 7",
            &[
                (b'a', "Assunto dois"),
                (b'2', "bnaf"),
                (b'0', "(XX)s2"),
                (b'0', "(XX)s3"),
            ],
        ),
        data(
            *b"700",
            *b"1 ",
            &[
                (b'a', "Inventada, Tradutora"),
                (b'e', "tradutora"),
                (b'4', "trl"),
                (b'0', "(XX)a2"),
                (b'0', "(XX)a3"),
            ],
        ),
        data(
            *b"773",
            *b"0 ",
            &[(b't', "Fora daqui"), (b'w', "(XX-Outro)777")],
        ),
        data(
            *b"773",
            *b"0 ",
            &[
                (b't', "Fora também"),
                (b'w', "(XX-Outro)778"),
                (b'w', "(XX-Outro)779"),
            ],
        ),
        data(
            *b"774",
            *b"0 ",
            &[(b't', "Parte de fora"), (b'w', "(XX-Outro)555")],
        ),
        data(
            *b"774",
            *b"0 ",
            &[
                (b't', "Outra parte"),
                (b'w', "(XX-Outro)556"),
                (b'w', "(XX-Outro)557"),
            ],
        ),
        data(
            *b"776",
            *b"08",
            &[(b't', "Em outro suporte"), (b'w', "(XX-Outro)880")],
        ),
        data(
            *b"780",
            *b"00",
            &[(b't', "Título anterior"), (b'w', "(XX-Outro)881")],
        ),
        item_field("FICT-W1"),
        item_field("FICT-W2"),
        control(*b"008", "261221s2026    bl            000 0 por d"),
    ]
}

fn item_field(barcode: &str) -> Field {
    data(
        *b"952",
        *b"  ",
        &[
            (b'a', "FICB"),
            (b'b', "FICB"),
            (b'p', barcode),
            (b'y', "FICL"),
        ],
    )
}

fn iso2709(mut fields: Vec<Field>) -> Vec<u8> {
    fields.sort_by_key(|field| match field {
        Field::Control { tag, .. } | Field::Data { tag, .. } => *tag,
    });
    let mut out = Vec::new();
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
    .write_iso2709(&mut out)
    .unwrap();
    out
}

/// A record with a title and one Item.
pub(crate) fn plain_record(number: &str, title: &str, barcode: &str) -> Vec<u8> {
    iso2709(vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        data(*b"245", *b"10", &[(b'a', title)]),
        item_field(barcode),
    ])
}

/// A serial with one Item that had another title before.
pub(crate) fn renamed_record(number: &str, title: &str, barcode: &str) -> Vec<u8> {
    iso2709(vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        data(*b"245", *b"10", &[(b'a', title)]),
        data(*b"780", *b"00", &[(b't', "Boletim do Farol")]),
        item_field(barcode),
    ])
}

/// A serial that names the one it continues, `before`, by control number.
pub(crate) fn following_record(number: &str, title: &str, before: &str, named: &str) -> Vec<u8> {
    iso2709(vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        data(*b"245", *b"10", &[(b'a', title)]),
        data(*b"780", *b"00", &[(b't', before), (b'w', named)]),
    ])
}

/// A record that names its host by control number.
pub(crate) fn part_record(number: &str, title: &str, host: &str) -> Vec<u8> {
    iso2709(vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        data(*b"245", *b"10", &[(b'a', title)]),
        data(*b"773", *b"0 ", &[(b'w', host)]),
    ])
}

/// A record with these ISBNs, as typed, part of `host` when there is one.
pub(crate) fn isbn_record(
    number: &str,
    title: &str,
    isbns: &[&str],
    host: Option<&str>,
) -> Vec<u8> {
    let mut fields = vec![
        control(*b"001", number),
        control(*b"003", "XX-Ficticia"),
        data(*b"245", *b"10", &[(b'a', title)]),
        data(
            *b"264",
            *b" 1",
            &[(b'b', "Editora Fictícia"), (b'c', "1999")],
        ),
    ];
    fields.extend(
        isbns
            .iter()
            .map(|isbn| data(*b"020", *b"  ", &[(b'a', isbn)])),
    );
    fields.extend(host.map(|host| data(*b"773", *b"0 ", &[(b'w', host)])));
    iso2709(fields)
}

/// A value the ontology allows for `property`, as the coverage test of the model picks.
fn sample(property: &bibframe::Property) -> Value {
    if property.kind == PropertyKind::Datatype {
        return Value::Literal {
            text: format!("{} value", property.name),
            language: Some("por".to_owned()),
        };
    }
    if let Some(scheme) = vocabulary::schemes_of(property.name).next() {
        return Value::Concept {
            scheme: scheme.name.to_owned(),
            code: scheme.offered().next().unwrap().code.to_owned(),
        };
    }
    let Some(class) = property
        .ranges
        .iter()
        .chain(property.suggested_values)
        .find(|name| bibframe::class(name).is_some())
    else {
        return Value::Iri(format!("https://example.org/{}", property.name));
    };
    Value::Resource(Resource {
        class: (*class).to_owned(),
        label: Some("rótulo".to_owned()),
        statements: Vec::new(),
    })
}

/// A reference to an entity, by its kind and number.
pub(crate) const fn at(entity: EntityKind, id: i64) -> EntityRef {
    EntityRef { entity, id }
}

fn open(path: &Path) -> ElzevirStore {
    ElzevirStore::open(path, &StoreConfig::default(), ElzevirHandler).unwrap()
}

impl Library {
    /// The catalog, with the full record and another one, "Registro vizinho".
    pub(crate) fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("elzevir.db");
        let store = open(&path);
        for (table, code) in [(CodeTable::Branch, "FICB"), (CodeTable::ItemType, "FICL")] {
            store
                .submit(WriteCommand::Catalog(CatalogCommand::NameCodes(vec![
                    NamedCode {
                        table,
                        name: code.to_owned(),
                        code: code.to_owned(),
                    },
                ])))
                .unwrap()
                .wait()
                .unwrap();
        }
        let mut library = Self {
            dir,
            staff: StaffId(0),
            path,
            store,
            full: Full {
                hub: 0,
                work: 0,
                instance: 0,
                item: 0,
                plain: 0,
                other_work: 0,
                other: 0,
            },
        };
        library.import(&iso2709(full_record()));
        library.import(&plain_record("9660002", "Registro vizinho", "FICT-V1"));
        library.staff = library.account(
            "catalogo",
            &[
                Permission::DeleteItems,
                Permission::DeleteRecords,
                Permission::Cataloguing,
            ],
        );
        library.number();
        library.fill();
        library.describe_all();
        library
    }

    /// The same library after `undo` took its schema back and the store migrated it again.
    pub(crate) fn migrated_from(self, undo: &str) -> Self {
        let Self {
            dir,
            path,
            store,
            staff,
            full,
        } = self;
        store.shutdown().unwrap();
        Connection::open(&path)
            .unwrap()
            .execute_batch(undo)
            .unwrap();
        Self {
            store: open(&path),
            dir,
            path,
            staff,
            full,
        }
    }

    pub(crate) fn import(&self, record: &[u8]) {
        let report = import_marc21(record, &self.store, &ImportOptions::default()).unwrap();
        assert!(report.failures.is_empty() && report.item_failures.is_empty());
        assert_eq!(report.imported, 1);
    }

    /// An account that may use the staff interface and has `permissions`.
    pub(crate) fn account(&self, login: &str, permissions: &[Permission]) -> StaffId {
        let created = self
            .store
            .submit(WriteCommand::Staff(StaffCommand::Create {
                login: login.to_owned(),
                password_hash: String::new(),
                permissions: permissions
                    .iter()
                    .copied()
                    .chain([Permission::StaffInterface])
                    .collect::<BTreeSet<_>>(),
            }))
            .unwrap()
            .wait()
            .unwrap();
        let WriteOutput::StaffCreated(staff) = created else {
            panic!("expected an account, got {created:?}")
        };
        staff
    }

    pub(crate) fn connection(&self) -> Connection {
        let connection = Connection::open(&self.path).unwrap();
        connection
            .busy_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        connection
    }

    pub(crate) fn number_of(&self, sql: &str) -> i64 {
        self.connection()
            .query_row(sql, [], |row| row.get(0))
            .unwrap_or_else(|error| panic!("{sql}: {error}"))
    }

    fn number(&mut self) {
        let instance =
            self.number_of("SELECT id FROM instances WHERE title = 'O registro inteiro'");
        let other = self.number_of("SELECT id FROM instances WHERE title = 'Registro vizinho'");
        self.full = Full {
            hub: 70,
            work: self.number_of(&format!(
                "SELECT work_id FROM instances WHERE id = {instance}"
            )),
            instance,
            item: self.number_of("SELECT id FROM items WHERE barcode = 'FICT-W1'"),
            plain: self.number_of("SELECT id FROM items WHERE barcode = 'FICT-W2'"),
            other_work: self
                .number_of(&format!("SELECT work_id FROM instances WHERE id = {other}")),
            other,
        };
    }

    /// `sql` with the numbers of the full record in place of their names.
    pub(crate) fn numbered(&self, sql: &str) -> String {
        let Full {
            hub,
            work,
            instance,
            item,
            plain,
            other_work,
            other,
        } = self.full;
        [
            ("{hub}", hub),
            ("{work}", work),
            ("{instance}", instance),
            ("{item}", item),
            ("{plain}", plain),
            ("{other_work}", other_work),
            ("{other}", other),
            ("{staff}", self.staff.0),
        ]
        .into_iter()
        .fold(sql.to_owned(), |sql, (name, id)| {
            sql.replace(name, &id.to_string())
        })
    }

    pub(crate) fn write(&self, sql: &str) {
        self.connection()
            .execute_batch(&format!(
                "PRAGMA foreign_keys = ON; BEGIN; {} COMMIT;",
                self.numbered(sql)
            ))
            .unwrap();
    }

    /// Fills every column that the import left empty.
    fn fill(&self) {
        self.write(include_str!("full_record.sql"));
    }

    /// Describes the four entities with every property of the ontology that is not typed.
    fn describe_all(&self) {
        let Full {
            hub,
            work,
            instance,
            item,
            other,
            other_work,
            ..
        } = self.full;
        for subject in [
            at(EntityKind::Hub, hub),
            at(EntityKind::Work, work),
            at(EntityKind::Instance, instance),
            at(EntityKind::Item, item),
        ] {
            let kind = subject.entity.bibframe();
            let mut statements = self.store.statements(subject).unwrap();
            statements.extend(
                properties_of(kind)
                    .filter(|property| !is_typed(kind, property.name))
                    .map(|property| Statement {
                        property: property.name.to_owned(),
                        value: sample(property),
                    }),
            );
            if subject.entity == EntityKind::Work {
                // Another entity, one of its own family, one inside a resource, and an
                // address.
                for value in [
                    Value::Entity(at(EntityKind::Work, other_work)),
                    Value::Entity(at(EntityKind::Hub, hub)),
                    Value::Iri("https://example.org/obra".to_owned()),
                    Value::Resource(Resource {
                        class: "Work".to_owned(),
                        label: None,
                        statements: vec![Statement {
                            property: "relatedTo".to_owned(),
                            value: Value::Entity(at(EntityKind::Instance, other)),
                        }],
                    }),
                ] {
                    statements.push(Statement {
                        property: "relatedTo".to_owned(),
                        value,
                    });
                }
            }
            if subject.entity == EntityKind::Instance {
                statements.push(Statement {
                    property: "relatedTo".to_owned(),
                    value: Value::Entity(subject),
                });
            }
            self.describe(subject, statements);
        }
    }

    pub(crate) fn describe(&self, subject: EntityRef, statements: Vec<Statement>) {
        let table = match subject.entity {
            EntityKind::Hub => "hubs",
            EntityKind::Work => "works",
            EntityKind::Instance => "instances",
            EntityKind::Item => "items",
        };
        let row_version = self.number_of(&format!(
            "SELECT row_version FROM {table} WHERE id = {}",
            subject.id
        ));
        self.run(CatalogCommand::SetStatements(Box::new(StatementsUpdate {
            subject,
            row_version,
            statements,
        })))
        .unwrap();
    }

    pub(crate) fn run(&self, command: CatalogCommand) -> Answer {
        self.run_as(self.staff, command)
    }

    pub(crate) fn run_as(&self, staff: StaffId, command: CatalogCommand) -> Answer {
        self.store
            .submit_as(staff.0, WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .map(|output| {
                let WriteOutput::Catalog(output) = output else {
                    panic!("unexpected output {output:?}");
                };
                output
            })
    }

    /// Deletes `items` with the records they leave empty.
    pub(crate) fn delete(&self, items: &[i64]) {
        let list = ItemDeletion::new(items.iter().copied().map(ItemId).collect()).unwrap();
        let output = self
            .run(CatalogCommand::DeleteItems(list.deleting_empty()))
            .unwrap();
        let CatalogOutput::ItemsDeleted(deleted) = output else {
            panic!("expected the deletion, got {output:?}")
        };
        assert_eq!(deleted.records_deleted(), deleted.records.len());
        for item in items {
            assert_eq!(
                self.number_of(&format!("SELECT count(*) FROM items WHERE id = {item}")),
                0
            );
        }
    }

    /// Deletes the full record: its Items, its Instance and its Work.
    pub(crate) fn delete_full(&self) {
        self.delete(&[self.full.item, self.full.plain]);
    }

    pub(crate) fn try_restore(&self, entity: EntityRef, items: RestoredItems) -> Answer {
        self.run(CatalogCommand::Restore(Restore { entity, items }))
    }

    pub(crate) fn restore(&self, entity: EntityRef) -> Restored {
        self.restore_with(entity, RestoredItems::SameDeletion)
    }

    pub(crate) fn restore_with(&self, entity: EntityRef, items: RestoredItems) -> Restored {
        let output = self.try_restore(entity, items).unwrap();
        let CatalogOutput::Restored(restored) = output else {
            panic!("expected the restoration, got {output:?}")
        };
        restored
    }

    pub(crate) fn try_restore_deletion(&self, deletion: i64, records: bool) -> Answer {
        self.run(CatalogCommand::RestoreDeletion(RestoreDeletion {
            deletion,
            records,
        }))
    }

    /// Brings back everything `deletion` took.
    pub(crate) fn restore_deletion(&self, deletion: i64, records: bool) -> Restored {
        let output = self.try_restore_deletion(deletion, records).unwrap();
        let CatalogOutput::Restored(restored) = output else {
            panic!("expected the restoration, got {output:?}")
        };
        restored
    }

    /// The deletion that put `entity` in the bin.
    pub(crate) fn deletion_of(&self, entity: EntityRef) -> i64 {
        let table = match entity.entity {
            EntityKind::Hub => "deleted_hubs",
            EntityKind::Work => "deleted_works",
            EntityKind::Instance => "deleted_instances",
            EntityKind::Item => "deleted_items",
        };
        self.number_of(&format!(
            "SELECT audit_seq FROM {table} WHERE id = {}",
            entity.id
        ))
    }

    /// Why `entity` is not restored.
    pub(crate) fn refusal(&self, entity: EntityRef) -> RestoreRefusal {
        refusal(self.try_restore(entity, RestoredItems::SameDeletion))
    }
}

/// Why a restoration was refused.
pub(crate) fn refusal(answer: Answer) -> RestoreRefusal {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::Restore(refusal)))) => {
            refusal
        }
        other => panic!("expected a refusal, got {other:?}"),
    }
}
