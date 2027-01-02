// SPDX-License-Identifier: GPL-3.0-or-later
//! Model coverage of the BIBFRAME ontology (docs/specs/catalog/complete-bibframe.md,
//! items 3 and 10a to 10g): every property that describes a Hub, Work, Instance or Item
//! either has a typed column or comes back unchanged after being stored as a statement.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::codes::{CodeTable, NamedCode};
use std::collections::BTreeSet;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, CatalogRefusal, ItemData, ItemNotes, ItemStatus, NewInstance,
    NewItem, NewRecord, StatementReader, StatementsUpdate,
};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::description::{concept, printed_book};
use elzevir_data::bibframe::{self, PropertyKind, properties_of};
use elzevir_data::vocabulary;
use elzevir_domain::catalog::{HubId, Vocabulary};
use elzevir_domain::statement::{
    Description, EntityKind, EntityRef, Resource, Statement, StatementRefusal, TYPED, Value,
    is_typed,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

/// Where each typed property is stored.
const COLUMNS: &[(EntityKind, &str, &str)] = &[
    (EntityKind::Hub, "title", "hubs.title"),
    (EntityKind::Hub, "hasExpression", "works.hub_id"),
    (EntityKind::Work, "title", "works.title"),
    (EntityKind::Work, "expressionOf", "works.hub_id"),
    (EntityKind::Work, "hasInstance", "instances.work_id"),
    (EntityKind::Work, "contribution", "contributions.agent_id"),
    (EntityKind::Work, "subject", "work_subjects.subject_id"),
    (EntityKind::Work, "language", "work_languages.language"),
    (EntityKind::Work, "classification", "works.classification"),
    (EntityKind::Work, "summary", "works.summary"),
    (EntityKind::Work, "intendedAudience", "works.audience"),
    (EntityKind::Work, "translationOf", "work_relations.kind"),
    (EntityKind::Work, "derivativeOf", "work_relations.kind"),
    (EntityKind::Work, "partOf", "work_relations.kind"),
    (EntityKind::Work, "supplementTo", "work_relations.kind"),
    (EntityKind::Work, "continues", "work_relations.kind"),
    (EntityKind::Instance, "instanceOf", "instances.work_id"),
    (EntityKind::Instance, "hasItem", "items.instance_id"),
    (EntityKind::Instance, "title", "instances.title"),
    (
        EntityKind::Instance,
        "editionStatement",
        "instances.edition",
    ),
    (
        EntityKind::Instance,
        "provisionActivity",
        "instances.publisher",
    ),
    (EntityKind::Instance, "extent", "instances.extent"),
    (EntityKind::Instance, "seriesStatement", "instances.series"),
    (
        EntityKind::Instance,
        "identifiedBy",
        "instance_identifiers.value",
    ),
    (EntityKind::Instance, "note", "instance_notes.text"),
    (EntityKind::Item, "itemOf", "items.instance_id"),
    (EntityKind::Item, "identifiedBy", "items.barcode"),
    (EntityKind::Item, "shelfMark", "items.call_number"),
    (EntityKind::Item, "heldBy", "items.holding_branch"),
    (EntityKind::Item, "sublocation", "items.sublocation_id"),
    (EntityKind::Item, "status", "items.not_for_loan"),
    (EntityKind::Item, "usageAndAccessPolicy", "items.restricted"),
    (
        EntityKind::Item,
        "immediateAcquisition",
        "items.acquired_on",
    ),
];

struct Catalog {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
    path: std::path::PathBuf,
    subjects: [EntityRef; 4],
}

fn run(
    store: &ElzevirStore,
    command: CatalogCommand,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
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

/// A Hub with a Work, an Instance and an Item.
fn record(
    title: &str,
    hub: Option<HubId>,
    work_description: Description,
    description: Description,
) -> NewRecord {
    NewRecord {
        work_title: title.to_owned(),
        work_description,
        hub: hub.map(elzevir_app::catalog::HubLink::Stored),
        relations: Vec::new(),
        classification: None,
        classification_scheme: None,
        summary: None,
        audience: None,
        languages: Vec::new(),
        contributions: Vec::new(),
        subjects: Vec::new(),
        items: elzevir_app::catalog::RecordItems::default(),
        source: None,
        instance: NewInstance {
            title: title.to_owned(),
            description,
            ..NewInstance::default()
        },
    }
}

fn catalog() -> Catalog {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("elzevir.db");
    let store = ElzevirStore::open(&path, &StoreConfig::default(), ElzevirHandler).unwrap();
    run(
        &store,
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::Branch,
            code: "MAIN".to_owned(),
            name: "Main".to_owned(),
        }]),
    )
    .unwrap();
    run(
        &store,
        CatalogCommand::NameCodes(vec![NamedCode {
            table: CodeTable::ItemType,
            code: "BK".to_owned(),
            name: "Book".to_owned(),
        }]),
    )
    .unwrap();
    let CatalogOutput::Hub(hub) = run(
        &store,
        CatalogCommand::CreateHub {
            title: "Dom Casmurro".to_owned(),
        },
    )
    .unwrap() else {
        panic!("no hub");
    };
    let record = record(
        "Dom Casmurro",
        Some(hub),
        printed_book().0,
        Description {
            classes: vec!["Electronic".to_owned()],
            statements: vec![concept("carrier", "carriers", "cr")],
        },
    );
    let CatalogOutput::Record { work, instance, .. } =
        run(&store, CatalogCommand::AddRecord(Box::new(record))).unwrap()
    else {
        panic!("no record");
    };
    let item = NewItem {
        instance,
        item: ItemData {
            issue_statement: None,
            enumeration: None,
            chronology: None,
            barcode: Some("0001".to_owned()),
            inventory_number: None,
            home_branch: "MAIN".to_owned(),
            holding_branch: "MAIN".to_owned(),
            item_type: "BK".to_owned(),
            call_number: None,
            location: None,
            collection: None,
            price: None,
            replacement_price: None,
            copy_number: None,
            status: ItemStatus::default(),
            acquired_on: None,
            notes: ItemNotes::default(),
            origin: elzevir_app::catalog::ItemOrigin::default(),
        },
    };
    let CatalogOutput::Item(item) = run(&store, CatalogCommand::AddItem(Box::new(item))).unwrap()
    else {
        panic!("no item");
    };
    let subjects = [
        EntityRef {
            entity: EntityKind::Hub,
            id: hub.0,
        },
        EntityRef {
            entity: EntityKind::Work,
            id: work.0,
        },
        EntityRef {
            entity: EntityKind::Instance,
            id: instance.0,
        },
        EntityRef {
            entity: EntityKind::Item,
            id: item.0,
        },
    ];
    Catalog {
        _dir: dir,
        store,
        path,
        subjects,
    }
}

/// The local ID of a term of a vocabulary.
fn term(catalog: &Catalog, vocabulary: Vocabulary, code: &str) -> i64 {
    rusqlite::Connection::open(&catalog.path)
        .unwrap()
        .query_row(
            "SELECT id FROM terms WHERE vocabulary = ?1 AND code = ?2",
            rusqlite::params![vocabulary.code(), code],
            |row| row.get(0),
        )
        .unwrap()
}

fn version(catalog: &Catalog, subject: EntityRef) -> i64 {
    let table = match subject.entity {
        EntityKind::Hub => "hubs",
        EntityKind::Work => "works",
        EntityKind::Instance => "instances",
        EntityKind::Item => "items",
    };
    let connection = rusqlite::Connection::open(&catalog.path).unwrap();
    connection
        .query_row(
            &format!("SELECT row_version FROM {table} WHERE id = ?1"),
            [subject.id],
            |row| row.get(0),
        )
        .unwrap()
}

fn set(
    catalog: &Catalog,
    subject: EntityRef,
    statements: Vec<Statement>,
) -> Result<CatalogOutput, CommandFailed<WriteRefusal>> {
    let row_version = version(catalog, subject);
    let update = StatementsUpdate {
        subject,
        row_version,
        statements,
    };
    run(
        &catalog.store,
        CatalogCommand::SetStatements(Box::new(update)),
    )
}

/// A value the ontology allows for `property`.
fn sample(property: &bibframe::Property) -> Value {
    if property.kind == PropertyKind::Datatype {
        return Value::Literal {
            text: format!("{} value", property.name),
            language: Some("por".to_owned()),
        };
    }
    if let Some(scheme) = vocabulary::schemes_of(property.name).next() {
        let concept = scheme.offered().next().unwrap();
        return Value::Concept {
            scheme: scheme.name.to_owned(),
            code: concept.code.to_owned(),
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

#[test]
fn every_typed_property_has_its_column() {
    let typed: BTreeSet<_> = TYPED
        .iter()
        .map(|(entity, name)| (format!("{entity:?}"), *name))
        .collect();
    let columns: BTreeSet<_> = COLUMNS
        .iter()
        .map(|(entity, name, _)| (format!("{:?}", entity.bibframe()), *name))
        .collect();
    assert_eq!(typed, columns);
    let catalog = catalog();
    let connection = rusqlite::Connection::open(&catalog.path).unwrap();
    for (_, name, place) in COLUMNS {
        let (table, column) = place.split_once('.').unwrap();
        let found: i64 = connection
            .query_row(
                "SELECT count(*) FROM pragma_table_info(?1) WHERE name = ?2",
                [table, column],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(found, 1, "{name}: no column {place}");
    }
}

#[test]
fn every_other_property_comes_back_as_a_statement() {
    let catalog = catalog();
    let mut total = 0;
    for subject in catalog.subjects {
        let entity = subject.entity.bibframe();
        let statements: Vec<Statement> = properties_of(entity)
            .filter(|property| !is_typed(entity, property.name))
            .map(|property| Statement {
                property: property.name.to_owned(),
                value: sample(property),
            })
            .collect();
        total += statements.len();
        set(&catalog, subject, statements.clone()).unwrap();
        assert_eq!(
            catalog.store.statements(subject).unwrap(),
            statements,
            "{entity:?}"
        );
    }
    let typed = TYPED.len();
    let applicable: usize = EntityKind::ALL
        .iter()
        .map(|kind| properties_of(kind.bibframe()).count())
        .sum();
    assert_eq!(
        total + typed,
        applicable,
        "every applicable property is covered once"
    );
}

#[test]
fn nested_resources_entities_and_iris_come_back_in_order() {
    let catalog = catalog();
    let [hub, work, instance, _] = catalog.subjects;
    let publication = Value::Resource(Resource {
        class: "Publication".to_owned(),
        label: None,
        statements: vec![
            Statement {
                property: "place".to_owned(),
                value: Value::Concept {
                    scheme: "countries".to_owned(),
                    code: "bl".to_owned(),
                },
            },
            Statement {
                property: "date".to_owned(),
                value: Value::Literal {
                    text: "1899".to_owned(),
                    language: None,
                },
            },
        ],
    });
    let statements = vec![
        Statement {
            property: "relatedTo".to_owned(),
            value: Value::Entity(hub),
        },
        Statement {
            property: "genreForm".to_owned(),
            value: Value::Iri("http://id.loc.gov/authorities/genreForms/gf2014026339".to_owned()),
        },
        Statement {
            property: "originPlace".to_owned(),
            value: Value::Concept {
                scheme: "countries".to_owned(),
                code: "bl".to_owned(),
            },
        },
        Statement {
            property: "hasPart".to_owned(),
            value: publication,
        },
    ];
    set(&catalog, work, statements.clone()).unwrap();
    assert_eq!(catalog.store.statements(work).unwrap(), statements);
    // Replacing removes what is not repeated, nested rows included.
    set(&catalog, work, statements[..1].to_vec()).unwrap();
    assert_eq!(
        catalog.store.statements(work).unwrap(),
        statements[..1].to_vec()
    );
    let connection = rusqlite::Connection::open(&catalog.path).unwrap();
    let rows: i64 = connection
        .query_row(
            "SELECT count(*) FROM statements WHERE subject_kind IS NOT 3",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(rows, 1);
    assert_eq!(catalog.store.statements(instance).unwrap().len(), 1);
}

#[test]
fn the_version_moves_and_stale_or_bad_edits_are_refused() {
    let catalog = catalog();
    let [_, work, instance, item] = catalog.subjects;
    let content = vec![Statement {
        property: "content".to_owned(),
        value: Value::Concept {
            scheme: "contentTypes".to_owned(),
            code: "txt".to_owned(),
        },
    }];
    let before = version(&catalog, instance);
    let CatalogOutput::StatementsSet { row_version, .. } =
        set(&catalog, work, content.clone()).unwrap()
    else {
        panic!("no answer");
    };
    assert_eq!(row_version, version(&catalog, work));
    assert!(
        version(&catalog, instance) > before,
        "the record shows the Work"
    );
    let stale = StatementsUpdate {
        subject: work,
        row_version: row_version - 1,
        statements: content.clone(),
    };
    assert!(matches!(
        run(
            &catalog.store,
            CatalogCommand::SetStatements(Box::new(stale))
        ),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::Stale { .. }
        )))
    ));
    let before = version(&catalog, instance);
    set(
        &catalog,
        item,
        vec![Statement {
            property: "enumerationAndChronology".to_owned(),
            value: Value::Resource(Resource {
                class: "EnumerationAndChronology".to_owned(),
                label: Some("v. 1".to_owned()),
                statements: Vec::new(),
            }),
        }],
    )
    .unwrap();
    assert!(
        version(&catalog, instance) > before,
        "an Item edit changes its record"
    );
    assert_eq!(
        set(&catalog, instance, content.clone()),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::BadStatement(StatementRefusal::NotApplicable {
                property: "content".to_owned(),
                entity: EntityKind::Instance
            })
        )))
    );
    let missing = EntityRef {
        entity: EntityKind::Work,
        id: 999,
    };
    let pointing = vec![Statement {
        property: "relatedTo".to_owned(),
        value: Value::Entity(missing),
    }];
    assert_eq!(
        set(&catalog, work, pointing),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::UnknownEntity(missing)
        )))
    );
    let update = StatementsUpdate {
        subject: missing,
        row_version: 1,
        statements: Vec::new(),
    };
    assert_eq!(
        run(
            &catalog.store,
            CatalogCommand::SetStatements(Box::new(update))
        ),
        Err(CommandFailed::Rejected(WriteRefusal::Catalog(
            CatalogRefusal::UnknownEntity(missing)
        )))
    );
}

#[test]
fn a_record_keeps_its_classes_and_its_coded_values() {
    let catalog = catalog();
    let [_, work, instance, _] = catalog.subjects;
    assert_eq!(catalog.store.description(work).unwrap(), printed_book().0);
    let stored = catalog.store.description(instance).unwrap();
    assert_eq!(stored.classes, ["Electronic"]);
    assert_eq!(stored.statements, [concept("carrier", "carriers", "cr")]);
    // Replacing the statements leaves the classes.
    set(&catalog, instance, Vec::new()).unwrap();
    assert_eq!(
        catalog.store.description(instance).unwrap().classes,
        ["Electronic"]
    );
}

#[test]
fn a_class_of_another_entity_is_refused() {
    let catalog = catalog();
    let print = Description {
        classes: vec!["Print".to_owned()],
        statements: Vec::new(),
    };
    let record = record("Errado", None, print, Description::default());
    let refused = run(&catalog.store, CatalogCommand::AddRecord(Box::new(record))).unwrap_err();
    assert!(
        matches!(
            refused,
            CommandFailed::Rejected(WriteRefusal::Catalog(CatalogRefusal::BadStatement(
                StatementRefusal::NotASubclass { .. }
            )))
        ),
        "{refused:?}"
    );
}

#[test]
fn the_report_counts_each_hub_with_or_without_expressions() {
    use elzevir_app::reports::{ReportReader, studio::Cell};

    let catalog = catalog();
    let [hub, ..] = catalog.subjects;
    let expression = record(
        "Another expression",
        Some(HubId(hub.id)),
        printed_book().0,
        Description::default(),
    );
    run(
        &catalog.store,
        CatalogCommand::AddRecord(Box::new(expression)),
    )
    .unwrap();
    let CatalogOutput::Hub(empty) = run(
        &catalog.store,
        CatalogCommand::CreateHub {
            title: "Independent Hub".into(),
        },
    )
    .unwrap() else {
        panic!("expected a Hub")
    };
    let result = catalog
        .store
        .inventory_preview("SELECT hub_id, has_works FROM hubs_v1 ORDER BY hub_id", 0)
        .unwrap();
    let cell = |n| Some(Cell::Integer(n));
    assert_eq!(
        result.rows,
        [vec![cell(hub.id), cell(1)], vec![cell(empty.0), cell(0)]]
    );
}

#[test]
fn the_report_counts_one_agent_in_two_contribution_roles() {
    use elzevir_app::catalog::NewContribution;
    use elzevir_app::reports::{ReportReader, studio::Cell};
    use elzevir_domain::catalog::AgentKind;

    for name in ["contribution", "agent", "role"] {
        assert!(bibframe::property(name).is_some(), "{name}");
    }
    assert!(bibframe::class("PrimaryContribution").is_some());
    let catalog = catalog();
    let mut description = record(
        "Contributors",
        None,
        printed_book().0,
        Description::default(),
    );
    description.contributions = [("aut", true), ("ill", false)]
        .into_iter()
        .map(|(code, primary)| NewContribution {
            kind: AgentKind::Person,
            heading: "Sample contributor".into(),
            role: Some(code.into()),
            role_term: None,
            primary,
            identifiers: Vec::new(),
            name_parts: Vec::new(),
            authority: None,
        })
        .collect();
    let CatalogOutput::Record { work, .. } = run(
        &catalog.store,
        CatalogCommand::AddRecord(Box::new(description)),
    )
    .unwrap() else {
        panic!("expected a Work");
    };
    assert!(bibframe::class("Agent").is_some());
    let agents = catalog
        .store
        .inventory_preview(
            "SELECT count(*) FROM agents_v1 WHERE agent_kind=:value AND has_contributions=1",
            i64::from(AgentKind::Person.code()),
        )
        .unwrap();
    assert_eq!(agents.rows, [vec![Some(Cell::Integer(1))]]);
    let ids = catalog
        .store
        .inventory_preview(
            "SELECT DISTINCT agent_id FROM contributions_v1 WHERE work_id=:value",
            work.0,
        )
        .unwrap();
    let [Some(Cell::Integer(agent))] = ids.rows[0].as_slice() else {
        panic!("expected an Agent ID");
    };
    for predicate in ["has_any_agent", "has_any_primary_agent"] {
        let sql = format!(
            "SELECT work_id FROM works_v1 WHERE {predicate}(work_id, :value) ORDER BY work_id"
        );
        let works = catalog.store.inventory_preview(&sql, *agent).unwrap();
        assert_eq!(works.rows, [vec![Some(Cell::Integer(work.0))]]);
    }
    let role_ids = ["aut", "ill"].map(|code| term(&catalog, Vocabulary::Relator, code).to_string());
    let sql = format!(
        "SELECT work_id FROM works_v1 WHERE has_any_role(work_id, {}) ORDER BY work_id",
        role_ids.join(", ")
    );
    assert_eq!(
        catalog.store.inventory_preview(&sql, 0).unwrap().rows,
        [vec![Some(Cell::Integer(work.0))]]
    );
    let result = catalog.store.inventory_preview(
        "SELECT count(DISTINCT agent_id),count(*),count(DISTINCT role_id),sum(is_primary) FROM contributions_v1 WHERE work_id=:value",
        work.0).unwrap();
    assert_eq!(
        result.rows,
        [vec![1, 2, 2, 1]
            .into_iter()
            .map(|n| Some(Cell::Integer(n)))
            .collect::<Vec<_>>()]
    );
}

#[test]
fn work_language_entries_exclude_the_language_of_the_original() {
    use elzevir_app::reports::{ReportReader, studio::Cell};
    let catalog = catalog();
    let mut book = record(
        "Translation",
        None,
        printed_book().0,
        Description::default(),
    );
    book.languages = vec!["por".into(), "eng".into(), "por".into()];
    book.work_description.statements.push(Statement {
        property: "language".into(),
        value: Value::Resource(Resource {
            class: "Language".into(),
            label: None,
            statements: [("part", "original"), ("code", "fre")]
                .map(|(property, text)| Statement {
                    property: property.into(),
                    value: Value::Literal {
                        text: text.into(),
                        language: None,
                    },
                })
                .to_vec(),
        }),
    });
    let CatalogOutput::Record { work, .. } =
        run(&catalog.store, CatalogCommand::AddRecord(Box::new(book))).unwrap()
    else {
        panic!("expected a Work");
    };
    let preview = catalog.store.inventory_preview(
        "SELECT work_id,language_code FROM work_languages_v1 ORDER BY work_id,language_position",0
    ).unwrap();
    assert_eq!(
        preview.rows,
        ["por", "eng", "por"]
            .map(|code| vec![Some(Cell::Integer(work.0)), Some(Cell::Text(code.into()))])
    );
    let mut other = record(
        "French content",
        None,
        printed_book().0,
        Description::default(),
    );
    other.languages = vec!["fre".into()];
    let CatalogOutput::Record { work: french, .. } =
        run(&catalog.store, CatalogCommand::AddRecord(Box::new(other))).unwrap()
    else {
        panic!("expected a second Work");
    };
    let ids = catalog.store.inventory_preview(
        "SELECT DISTINCT work_id, language_id FROM work_languages_v1 ORDER BY work_id, language_id",0
    ).unwrap();
    assert_eq!(ids.rows.len(), 3);
    let portuguese = term(&catalog, Vocabulary::Language, "por");
    let selected = catalog
        .store
        .inventory_preview(
            "SELECT work_id FROM works_v1 WHERE has_any_language(work_id, :value)",
            portuguese,
        )
        .unwrap();
    assert_eq!(selected.rows, [vec![Some(Cell::Integer(work.0))]]);
    for row in ids.rows {
        let [Some(Cell::Integer(parent)), Some(Cell::Integer(language))] = row.as_slice() else {
            panic!("expected a Work and language ID");
        };
        assert!([work.0, french.0].contains(parent));
        let matches = catalog.store.inventory_preview(
            "SELECT work_id FROM works_v1 WHERE has_any_language(work_id, :value) ORDER BY work_id", *language
        ).unwrap();
        assert_eq!(matches.rows, [vec![Some(Cell::Integer(*parent))]]);
    }
}

#[test]
fn two_native_subject_assignments_match_the_same_report_work_once() {
    use elzevir_app::catalog::NewSubject;
    use elzevir_app::reports::{ReportReader, studio::Cell};
    use elzevir_domain::catalog::SubjectKind;

    assert!(bibframe::property("subject").is_some());
    let catalog = catalog();
    let mut description = record(
        "Subject membership",
        None,
        printed_book().0,
        Description::default(),
    );
    description.subjects = ["Libraries", "Catalogs"]
        .map(|heading| NewSubject {
            kind: SubjectKind::Topic,
            heading: heading.into(),
            thesaurus: None,
            uncontrolled: false,
            authority: None,
            subdivisions: Vec::new(),
            name_parts: Vec::new(),
            identifiers: Vec::new(),
        })
        .to_vec();
    let CatalogOutput::Record { work, instance, .. } = run(
        &catalog.store,
        CatalogCommand::AddRecord(Box::new(description)),
    )
    .unwrap() else {
        panic!("expected a Work");
    };
    let db = rusqlite::Connection::open(&catalog.path).unwrap();
    let ids: Vec<i64> = db
        .prepare("SELECT subject_id FROM work_subjects WHERE work_id=?1 ORDER BY position")
        .unwrap()
        .query_map([work.0], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let assignments = catalog
        .store
        .inventory_preview(
            "SELECT count(*),count(DISTINCT work_id),count(DISTINCT subject_id)
        FROM work_subjects_v1 WHERE work_id=:value",
            work.0,
        )
        .unwrap();
    assert_eq!(
        assignments.rows,
        [vec![
            Some(Cell::Integer(2)),
            Some(Cell::Integer(1)),
            Some(Cell::Integer(2))
        ]]
    );
    let [first, second] = ids.as_slice() else {
        panic!("expected two subjects")
    };
    let subjects = catalog.store.inventory_preview(
        "SELECT subject_id FROM subjects_v1 WHERE subject_kind=:value AND has_assignments=1 ORDER BY subject_id",
        i64::from(SubjectKind::Topic.code()),
    ).unwrap();
    let mut expected = ids.clone();
    expected.sort_unstable();
    assert_eq!(
        subjects.rows,
        expected
            .into_iter()
            .map(|id| vec![Some(Cell::Integer(id))])
            .collect::<Vec<_>>()
    );
    let result = catalog
        .store
        .inventory_preview(
            &format!(
                "SELECT work_id FROM works_v1 WHERE has_any_subject(work_id, :value, {second})"
            ),
            *first,
        )
        .unwrap();
    assert_eq!(result.rows, [vec![Some(Cell::Integer(work.0))]]);
    let instances = catalog
        .store
        .inventory_preview(
            &format!(
                "SELECT instance_id, has_items FROM instances_v1
            WHERE has_any_subject(work_id, :value, {second}) ORDER BY instance_id"
            ),
            *first,
        )
        .unwrap();
    assert_eq!(
        instances.rows,
        [vec![
            Some(Cell::Integer(instance.0)),
            Some(Cell::Integer(0))
        ]]
    );
}
