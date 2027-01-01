// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library asks of who catalogs: an inventory number for one Item alone, and only
//! the authorities the catalog has (docs/specs/catalog/quality-rules.md, section 7;
//! evolution roadmap item W3-15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::authority_in_work::NameInWork;
use elzevir_app::authority_unlink::{LinkedAuthority, UnlinkedWork};
use elzevir_app::catalog::{
    AuthorityLink, CatalogCommand, CatalogOutput, CatalogReader as _, CatalogRefusal, ClassChoice,
    NewContribution, NewHeading, NewRecord, NewSubject, WorkChange, WorkUpdate,
};
use elzevir_app::circulation_settings::{
    Choice, ChoiceKey, ChoiceValue, CirculationSettingsCommand, CirculationSettingsStore as _,
    Impact,
};
use elzevir_app::commands::{StaffCommand, WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::creating::new_record;
use elzevir_app::expression::NewWorkBeside;
use elzevir_app::item_list::{ItemListChange, ItemResult, ListSet};
use elzevir_app::items::{ItemColumn, ItemFields, ItemRow, ItemsUpdate, RowProblem, RowRefusal};
use elzevir_app::staff::Permission;
use elzevir_domain::catalog::{
    AgentId, AgentKind, AuthorityLinkKind, BranchId, InstanceId, ItemId, PolicyId, SubjectKind,
    WorkId,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const HEADINGS: ChoiceKey = ChoiceKey::ExistingHeadingsOnly;
const NUMBERS: ChoiceKey = ChoiceKey::UniqueInventoryNumber;

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    /// Who catalogs.
    cataloger: i64,
    /// Who also changes the catalog's policy choices.
    head: i64,
}

type Answer = Result<CatalogOutput, CommandFailed<WriteRefusal>>;

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        for command in [
            CatalogCommand::CreateBranch {
                name: "Central".to_owned(),
            },
            CatalogCommand::CreatePolicy {
                name: "Livro".to_owned(),
            },
        ] {
            store
                .submit(WriteCommand::Catalog(command))
                .unwrap()
                .wait()
                .unwrap();
        }
        let account = |login: &str, permissions: &[Permission]| {
            let created = store
                .submit(WriteCommand::Staff(StaffCommand::Create {
                    login: login.to_owned(),
                    password_hash: "synthetic-hash".to_owned(),
                    permissions: permissions.iter().copied().collect(),
                }))
                .unwrap()
                .wait()
                .unwrap();
            let WriteOutput::StaffCreated(id) = created else {
                panic!("expected an account, got {created:?}")
            };
            id.0
        };
        let cataloger = account(
            "catalogo",
            &[Permission::StaffInterface, Permission::Cataloguing],
        );
        let head = account(
            "chefia",
            &[
                Permission::StaffInterface,
                Permission::Cataloguing,
                Permission::CatalogPolicy,
            ],
        );
        Self {
            _dir: dir,
            store,
            cataloger,
            head,
        }
    }

    fn choose(&self, choice: ChoiceKey, on: bool) {
        let row_version = self.store.rows().unwrap().version(choice);
        self.store
            .submit(WriteCommand::CirculationSettings(
                CirculationSettingsCommand::Save {
                    choice: Choice(choice),
                    value: ChoiceValue::Boolean(on),
                    row_version,
                    reason: None,
                },
            ))
            .unwrap()
            .wait()
            .unwrap();
    }

    fn run(&self, actor: i64, command: CatalogCommand) -> Answer {
        self.store
            .submit_as(actor, WriteCommand::Catalog(command))
            .unwrap()
            .wait()
            .map(|output| match output {
                WriteOutput::Catalog(output) => output,
                other => panic!("unexpected output {other:?}"),
            })
    }

    /// Adds a family by `actor`; its Work and Instance.
    fn add(&self, actor: i64, record: NewRecord) -> Result<(WorkId, InstanceId), Vec<NewHeading>> {
        match self.run(actor, CatalogCommand::AddRecord(Box::new(record))) {
            Ok(CatalogOutput::Record { work, instance, .. }) => Ok((work, instance)),
            other => Err(refused_headings(other)),
        }
    }

    fn edit(&self, work: WorkId, changes: Vec<WorkChange>) -> Answer {
        let row_version = self.count(&format!(
            "SELECT row_version FROM works WHERE id = {}",
            work.0
        ));
        self.run(
            self.cataloger,
            CatalogCommand::UpdateWork(Box::new(WorkUpdate {
                work,
                row_version,
                changes,
            })),
        )
    }

    fn save(&self, instance: InstanceId, rows: Vec<ItemRow>) -> Answer {
        let row_version = self.store.instance(instance).unwrap().unwrap().version;
        self.run(
            self.cataloger,
            CatalogCommand::SaveItems(Box::new(ItemsUpdate {
                instance,
                row_version,
                rows,
                automatic: None,
            })),
        )
    }

    fn count(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }
}

fn refused_headings(answer: Answer) -> Vec<NewHeading> {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::HeadingsNotInCatalog(headings),
        ))) => headings,
        other => panic!("expected refused headings, got {other:?}"),
    }
}

fn person(heading: &str) -> NewContribution {
    NewContribution {
        kind: AgentKind::Person,
        heading: heading.to_owned(),
        role: None,
        role_term: None,
        primary: false,
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn topic(heading: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: heading.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

fn record(contributions: Vec<NewContribution>, subjects: Vec<NewSubject>) -> NewRecord {
    new_record(
        vec![
            WorkChange::Title("Fictícia".to_owned()),
            WorkChange::Classes(vec![ClassChoice {
                class: "Text".to_owned(),
            }]),
            WorkChange::Contributions(contributions),
            WorkChange::Subjects(subjects),
        ],
        Vec::new(),
    )
    .unwrap()
}

fn new_heading(subject: bool, row: usize, heading: &str) -> NewHeading {
    NewHeading {
        subject,
        row,
        heading: heading.to_owned(),
    }
}

#[test]
fn a_record_names_only_authorities_the_catalog_has() {
    let library = Library::new();
    let known = || record(vec![person("Lima, Ada")], vec![topic("Mar")]);
    library.add(library.cataloger, known()).unwrap();
    library.choose(HEADINGS, true);

    let refused = library.add(
        library.cataloger,
        record(
            vec![person("Lima, Ada"), person("Souza, Rui")],
            vec![topic("Mar"), topic("Barcos")],
        ),
    );
    assert_eq!(
        refused,
        Err(vec![
            new_heading(false, 1, "Souza, Rui"),
            new_heading(true, 1, "Barcos"),
        ]),
        "every one, each with its row"
    );
    // The kind is part of what an authority is.
    let organization = NewContribution {
        kind: AgentKind::Organization,
        ..person("Lima, Ada")
    };
    assert!(
        library
            .add(library.cataloger, record(vec![organization], vec![]))
            .is_err()
    );
    assert_eq!(
        library.count("SELECT count(*) FROM works"),
        1,
        "nothing written"
    );
    assert_eq!(library.count("SELECT count(*) FROM agents"), 1);

    library.add(library.cataloger, known()).unwrap();
    let free = NewSubject {
        uncontrolled: true,
        ..topic("cais do porto")
    };
    library
        .add(library.cataloger, record(vec![], vec![free]))
        .unwrap();
    // Who decides the catalog's policies creates them, and then everyone chooses them.
    library
        .add(library.head, record(vec![person("Souza, Rui")], vec![]))
        .unwrap();
    library
        .add(
            library.cataloger,
            record(vec![person("Souza, Rui")], vec![]),
        )
        .unwrap();
    library.choose(HEADINGS, false);
    library
        .add(
            library.cataloger,
            record(vec![person("Alves, Bia")], vec![]),
        )
        .unwrap();
}

#[test]
fn a_heading_approved_from_a_source_and_an_imported_record_enter() {
    let library = Library::new();
    library.choose(HEADINGS, true);
    let approved = NewContribution {
        identifiers: vec![AuthorityLink {
            kind: AuthorityLinkKind::AuthorityRecord,
            value: "(DLC)n  2001000001".to_owned(),
        }],
        ..person("Lima, Ada")
    };
    library
        .add(library.cataloger, record(vec![approved], vec![]))
        .unwrap();
    let mut imported = record(vec![person("Souza, Rui")], vec![topic("Barcos")]);
    imported.instance.origin = Some("Fictitious catalog".to_owned());
    library.add(library.cataloger, imported).unwrap();
    // The library's own code, such as the command line, is no account.
    library
        .store
        .submit(WriteCommand::Catalog(CatalogCommand::AddRecord(Box::new(
            record(vec![person("Alves, Bia")], vec![]),
        ))))
        .unwrap()
        .wait()
        .unwrap();
    assert_eq!(library.count("SELECT count(*) FROM agents"), 3);
}

#[test]
fn an_edit_keeps_what_the_work_has_and_refuses_what_is_new() {
    let library = Library::new();
    // The Work names an authority with a link, which a typed heading never joins.
    let linked = NewContribution {
        identifiers: vec![AuthorityLink {
            kind: AuthorityLinkKind::RealWorldObject,
            value: "http://viaf.org/viaf/9".to_owned(),
        }],
        ..person("Lima, Ada")
    };
    let (work, _) = library
        .add(library.cataloger, record(vec![linked], vec![topic("Mar")]))
        .unwrap();
    library.choose(HEADINGS, true);

    let both = vec![person("Lima, Ada"), person("Souza, Rui")];
    assert_eq!(
        refused_headings(library.edit(work, vec![WorkChange::Contributions(both)])),
        [new_heading(false, 1, "Souza, Rui")]
    );
    library
        .edit(
            work,
            vec![
                WorkChange::Contributions(vec![person("Lima, Ada")]),
                WorkChange::Subjects(vec![topic("Mar")]),
                WorkChange::Summary(Some("Outro resumo.".to_owned())),
            ],
        )
        .unwrap();
    assert_eq!(library.count("SELECT count(*) FROM agents"), 1);
    // The same name in another Work would be a second authority: it is chosen, not typed.
    assert!(
        library
            .add(library.cataloger, record(vec![person("Lima, Ada")], vec![]))
            .is_err()
    );
    let chosen = NewContribution {
        authority: Some(AgentId(library.count("SELECT id FROM agents"))),
        ..person("Lima, Ada")
    };
    library
        .add(library.cataloger, record(vec![chosen], vec![]))
        .unwrap();

    // Another edition takes what its Work names; a new name in one Work is a new authority.
    let beside = |heading: &str| {
        CatalogCommand::AddExpression(Box::new(NewWorkBeside {
            of: work,
            record: record(vec![person(heading)], vec![]),
        }))
    };
    assert_eq!(
        refused_headings(library.run(library.cataloger, beside("Souza, Rui"))),
        [new_heading(false, 0, "Souza, Rui")]
    );
    library.run(library.cataloger, beside("Lima, Ada")).unwrap();
    let version = library.count(&format!(
        "SELECT row_version FROM works WHERE id = {}",
        work.0
    ));
    let renamed = CatalogCommand::NameInWork(Box::new(NameInWork {
        authority: LinkedAuthority::Agent(AgentId(library.count("SELECT min(id) FROM agents"))),
        work: UnlinkedWork { work, version },
        heading: "Lima, Ada, 1970-".to_owned(),
    }));
    assert_eq!(
        refused_headings(library.run(library.cataloger, renamed.clone())),
        [new_heading(false, 0, "Lima, Ada, 1970-")]
    );
    library.run(library.head, renamed).unwrap();
}

fn row(id: Option<ItemId>, number: Option<&str>) -> ItemRow {
    ItemRow {
        id,
        fields: ItemFields {
            barcode: None,
            inventory_number: number.map(str::to_owned),
            home_branch: BranchId(1),
            holding_branch: BranchId(1),
            policy: PolicyId(1),
            location: None,
            collection: None,
            call_number: None,
            copy_number: None,
            price: None,
        },
        replacement_price: elzevir_app::items::ReplacementPrice::Kept,
    }
}

fn cells(answer: Answer) -> Vec<(usize, RowProblem)> {
    match answer {
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::ItemRows(rows)))) => rows
            .into_iter()
            .map(
                |RowRefusal {
                     row,
                     column,
                     problem,
                 }| {
                    assert_eq!(column, ItemColumn::InventoryNumber);
                    (row, problem)
                },
            )
            .collect(),
        other => panic!("expected refused cells, got {other:?}"),
    }
}

#[test]
fn an_inventory_number_belongs_to_one_item() {
    let library = Library::new();
    let (_, instance) = library
        .add(library.cataloger, record(vec![], vec![]))
        .unwrap();
    let (_, other) = library
        .add(library.cataloger, record(vec![], vec![]))
        .unwrap();
    // Off: numbers repeat, and the preview says how many Items share one.
    let answer = library
        .save(
            instance,
            vec![
                row(None, Some("10")),
                row(None, Some("10")),
                row(None, Some("11")),
            ],
        )
        .unwrap();
    let CatalogOutput::ItemsSaved { items, .. } = answer else {
        panic!("expected saved Items, got {answer:?}")
    };
    let [first, second, third] = items[..] else {
        panic!("expected three Items")
    };
    let impact = library
        .store
        .impact(
            NUMBERS,
            ChoiceValue::Boolean(true),
            &"2027-03-10T09:00[America/Bahia]".parse().unwrap(),
        )
        .unwrap();
    assert!(matches!(
        impact,
        Some(Impact::SharedInventoryNumbers { items: 2 })
    ));
    library.choose(NUMBERS, true);

    // One that shared its number before is still edited.
    library
        .save(
            instance,
            vec![row(Some(first), Some("10")), row(Some(second), Some("10"))],
        )
        .unwrap();
    assert_eq!(
        cells(library.save(other, vec![row(None, Some("12")), row(None, Some("11"))])),
        [(1, RowProblem::InventoryNumberTaken)]
    );
    assert_eq!(
        cells(library.save(other, vec![row(None, Some("12")), row(None, Some("12"))])),
        [
            (0, RowProblem::InventoryNumberShared),
            (1, RowProblem::InventoryNumberShared),
        ]
    );
    // Two Items trade numbers in one save, and any number of them have none.
    library
        .save(
            instance,
            vec![
                row(Some(second), Some("11")),
                row(Some(third), Some("13")),
                row(None, None),
                row(None, None),
            ],
        )
        .unwrap();
    assert_eq!(
        cells(library.save(instance, vec![row(Some(third), Some("10"))])),
        [(0, RowProblem::InventoryNumberTaken)]
    );
}

#[test]
fn a_change_of_a_list_gives_the_number_to_its_first_item() {
    let library = Library::new();
    let (_, instance) = library
        .add(library.cataloger, record(vec![], vec![]))
        .unwrap();
    library
        .save(instance, vec![row(None, Some("20")), row(None, Some("21"))])
        .unwrap();
    library.choose(NUMBERS, true);
    let change = |number: Option<&str>| {
        let set = vec![ListSet::InventoryNumber(number.map(str::to_owned))];
        let now = "2027-03-10T09:00[America/Bahia]".parse().unwrap();
        let change = ItemListChange::new(vec![ItemId(1), ItemId(2)], set, now).unwrap();
        let output = library
            .run(
                library.cataloger,
                CatalogCommand::ChangeItemList(Box::new(change)),
            )
            .unwrap();
        let CatalogOutput::ItemListChanged(outcomes) = output else {
            panic!("expected a changed list, got {output:?}")
        };
        outcomes
            .into_iter()
            .map(|outcome| outcome.result)
            .collect::<Vec<_>>()
    };
    let results = change(Some("30"));
    assert!(matches!(results.first(), Some(ItemResult::Changed { .. })));
    assert_eq!(
        results.get(1),
        Some(&ItemResult::Refused {
            problems: vec![(
                ItemColumn::InventoryNumber,
                RowProblem::InventoryNumberTaken
            )],
        })
    );
    assert!(
        change(None)
            .iter()
            .all(|result| matches!(result, ItemResult::Changed { .. }))
    );
}
