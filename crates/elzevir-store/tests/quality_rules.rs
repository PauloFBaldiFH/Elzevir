// SPDX-License-Identifier: GPL-3.0-or-later
//! What the library expects of a record: the marks each transaction leaves right
//! (docs/specs/catalog/quality-rules.md; evolution roadmap item W3-15). The record with
//! every property filled is read in `record_bin/quality.rs`.
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use std::collections::BTreeSet;

use elzevir_app::catalog::{
    CatalogCommand, CatalogOutput, InstanceChange, InstanceUpdate, ItemData, ItemNotes, ItemStatus,
    NewInstance, NewInstanceOfWork, NewItem, NewRecord, NewSubject, RecordItems, StatementsUpdate,
    WorkChange, WorkUpdate,
};
use elzevir_app::codes::{CodeTable, NamedCode};
use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::instance_move::{EmptiedWork, InstanceMove};
use elzevir_app::item_deletion::ItemDeletion;
use elzevir_app::item_move::ItemMove;
use elzevir_app::koha_left_behind::{LeftBehind, LeftLine};
use elzevir_app::marc_mapping::marc_to_bibframe;
use elzevir_app::quality_rules::{
    QualityPreview, QualityRulesCommand, QualityRulesRefusal, QualityRulesStore,
};
use elzevir_app::record_defaults::{
    RecordDefaults, RecordDefaultsCommand, RecordDefaultsError, RecordDefaultsRefusal,
    RecordDefaultsStore,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{AgentId, InstanceId, ItemId, SubjectId, SubjectKind, WorkId};
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::{Description, EntityKind, EntityRef, Statement, Value};
use elzevir_marc::{Field, Record, Subfield, Tag};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    _dir: tempfile::TempDir,
    database: std::path::PathBuf,
    store: ElzevirStore,
}

fn rule(entity: EntityKind, property: &str) -> QualityRule {
    QualityRule::new(entity, property).unwrap()
}

fn subject() -> QualityRule {
    rule(EntityKind::Work, "subject")
}

fn date() -> QualityRule {
    rule(EntityKind::Instance, "provisionActivity.date")
}

fn shelf_mark() -> QualityRule {
    rule(EntityKind::Item, "shelfMark")
}

fn heading(text: &str) -> NewSubject {
    NewSubject {
        kind: SubjectKind::Topic,
        heading: text.to_owned(),
        thesaurus: None,
        uncontrolled: false,
        subdivisions: Vec::new(),
        name_parts: Vec::new(),
        identifiers: Vec::new(),
        authority: None,
    }
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let database = dir.path().join("elzevir.db");
        let store = ElzevirStore::open(&database, &StoreConfig::default(), ElzevirHandler).unwrap();
        let library = Self {
            _dir: dir,
            database,
            store,
        };
        for (table, name) in [
            (CodeTable::Branch, "Central"),
            (CodeTable::ItemType, "Livros"),
        ] {
            library.catalog(CatalogCommand::NameCodes(vec![NamedCode {
                table,
                code: name.to_owned(),
                name: name.to_owned(),
            }]));
        }
        library
    }

    fn submit(&self, command: WriteCommand) -> Result<WriteOutput, CommandFailed<WriteRefusal>> {
        self.store.submit(command).unwrap().wait()
    }

    fn catalog(&self, command: CatalogCommand) -> CatalogOutput {
        let WriteOutput::Catalog(output) = self.submit(WriteCommand::Catalog(command)).unwrap()
        else {
            panic!("no catalog output");
        };
        self.marks_are_right();
        output
    }

    fn save(&self, rules: &[QualityRule]) {
        self.submit(WriteCommand::QualityRules(QualityRulesCommand::Save {
            rules: rules.to_vec(),
            row_version: self.store.quality_rules().unwrap().row_version,
        }))
        .unwrap();
    }

    fn number(&self, sql: &str) -> i64 {
        self.store
            .readers()
            .read(|c| c.query_row(sql, [], |row| row.get(0)))
            .unwrap()
    }

    /// The marks kept say what reading the catalog again for the same rules says.
    fn marks_are_right(&self) {
        let kept = self.store.quality_rules().unwrap();
        let rules: Vec<_> = kept.rules.iter().map(|r| r.rule.clone()).collect();
        let read = self.store.quality_preview(&rules).unwrap();
        assert_eq!(kept.incomplete, read.incomplete);
        let missing: Vec<_> = kept.rules.iter().map(|rule| rule.missing).collect();
        assert_eq!(missing, read.missing, "{rules:?}");
        // What the staff search and the blocks read says the same (items 16 and 20).
        let any = self.store.incomplete(None).unwrap();
        let any = any.map_or_else(Vec::new, |any| any.instances);
        assert_eq!(any.len() as u64, kept.incomplete);
        let of_page = self.store.missing_of(&any).unwrap();
        assert!(any.iter().eq(of_page.keys()));
        for in_force in &kept.rules {
            let one = self
                .store
                .incomplete(Some(&in_force.rule))
                .unwrap()
                .unwrap();
            assert_eq!(one.instances.len() as u64, in_force.missing);
            assert_eq!(one.measured, in_force.measured);
            for instance in &any {
                assert_eq!(
                    of_page.get(instance).unwrap().contains(&in_force.rule),
                    one.instances.contains(instance)
                );
            }
        }
    }

    /// The properties `instance` misses.
    fn missed(&self, instance: InstanceId) -> BTreeSet<String> {
        self.store
            .readers()
            .read(|c| {
                c.prepare(
                    "SELECT r.property FROM quality_misses m
                     JOIN quality_rules r ON r.id = m.rule_id WHERE m.instance_id = ?1",
                )?
                .query_map([instance.0], |row| row.get(0))?
                .collect()
            })
            .unwrap()
    }

    /// A fictional record with a title and nothing else.
    fn record(&self, title: &str) -> (WorkId, InstanceId) {
        let output = self.catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
            work_description: Description::default(),
            hub: None,
            relations: Vec::new(),
            classification: None,
            classification_scheme: None,
            summary: None,
            audience: None,
            languages: Vec::new(),
            contributions: Vec::new(),
            subjects: Vec::new(),
            items: RecordItems::default(),
            source: None,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
        })));
        let CatalogOutput::Record { work, instance, .. } = output else {
            panic!("no record");
        };
        (work, instance)
    }

    fn edition(&self, work: WorkId, title: &str) -> InstanceId {
        self.catalog(CatalogCommand::AddInstance(Box::new(NewInstanceOfWork {
            work,
            instance: NewInstance {
                title: title.to_owned(),
                ..NewInstance::default()
            },
            source: None,
        })));
        InstanceId(self.number("SELECT max(id) FROM instances"))
    }

    fn item(&self, instance: InstanceId, barcode: &str, call_number: Option<&str>) -> ItemId {
        self.catalog(CatalogCommand::AddItem(Box::new(NewItem {
            instance,
            item: ItemData {
                issue_statement: None,
                enumeration: None,
                chronology: None,
                barcode: Some(barcode.to_owned()),
                inventory_number: None,
                home_branch: "Central".to_owned(),
                holding_branch: "Central".to_owned(),
                item_type: "Livros".to_owned(),
                call_number: call_number.map(str::to_owned),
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
        })));
        ItemId(self.number(&format!("SELECT id FROM items WHERE barcode = '{barcode}'")))
    }

    fn version(&self, table: &str, id: i64) -> i64 {
        self.number(&format!("SELECT row_version FROM {table} WHERE id = {id}"))
    }

    fn set_work(&self, work: WorkId, change: WorkChange) {
        self.catalog(CatalogCommand::UpdateWork(Box::new(WorkUpdate {
            work,
            row_version: self.version("works", work.0),
            changes: vec![change],
        })));
    }

    fn set_instance(&self, instance: InstanceId, change: InstanceChange) {
        self.catalog(CatalogCommand::UpdateInstance(Box::new(InstanceUpdate {
            instance,
            row_version: self.version("instances", instance.0),
            changes: vec![change],
        })));
    }
}

#[test]
fn a_new_library_expects_nothing() {
    let library = Library::new();
    library.record("O farol de vidro");
    let rules = library.store.quality_rules().unwrap();
    assert!(rules.rules.is_empty());
    assert_eq!(rules.incomplete, 0);
}

#[test]
fn filling_the_field_takes_the_record_off_the_list_and_emptying_it_puts_it_back() {
    let library = Library::new();
    let (work, first) = library.record("O farol de vidro");
    let second = library.edition(work, "O farol de vidro, edição ilustrada");
    let (_, other) = library.record("Cartas do cais");
    library.save(&[subject(), date()]);
    for instance in [first, second, other] {
        assert_eq!(library.missed(instance).len(), 2);
    }

    // The Work's field clears every Instance of the Work, and only those.
    library.set_work(work, WorkChange::Subjects(vec![heading("Faróis")]));
    for instance in [first, second] {
        assert_eq!(
            library.missed(instance),
            BTreeSet::from(["provisionActivity.date".to_owned()])
        );
    }
    assert_eq!(library.missed(other).len(), 2);

    library.set_instance(first, InstanceChange::Date(Some("1998".to_owned())));
    assert!(library.missed(first).is_empty());
    assert_eq!(library.store.quality_rules().unwrap().incomplete, 2);

    library.set_work(work, WorkChange::Subjects(Vec::new()));
    library.set_instance(first, InstanceChange::Date(None));
    assert_eq!(library.missed(first).len(), 2);
}

#[test]
fn a_value_stored_as_a_statement_counts() {
    let library = Library::new();
    let (work, instance) = library.record("O farol de vidro");
    let genre = rule(EntityKind::Work, "genreForm");
    let summary = rule(EntityKind::Work, "summary");
    library.save(&[genre, summary]);
    assert_eq!(library.missed(instance).len(), 2);
    library.set_work(
        work,
        WorkChange::Statements {
            property: "genreForm".to_owned(),
            statements: vec![Statement {
                property: "genreForm".to_owned(),
                value: Value::Iri("https://example.org/romance".to_owned()),
            }],
        },
    );
    assert_eq!(
        library.missed(instance),
        BTreeSet::from(["summary".to_owned()])
    );
    library.set_work(work, WorkChange::Summary(Some("Um farol.".to_owned())));
    assert!(library.missed(instance).is_empty());
}

#[test]
fn an_item_rule_marks_the_record_while_one_copy_misses_the_value() {
    let library = Library::new();
    let (_, instance) = library.record("O farol de vidro");
    let (_, other) = library.record("Cartas do cais");
    library.save(&[shelf_mark(), rule(EntityKind::Instance, "hasItem")]);
    assert_eq!(
        library.missed(instance),
        BTreeSet::from(["hasItem".to_owned()]),
        "no copy, so no copy misses its call number"
    );

    library.item(instance, "F1", Some("869 F219"));
    assert!(library.missed(instance).is_empty());
    let bare = library.item(instance, "F2", None);
    let missing = BTreeSet::from(["shelfMark".to_owned()]);
    assert_eq!(library.missed(instance), missing);

    // The copy takes its miss to the record it moves to.
    library.catalog(CatalogCommand::MoveItem(ItemMove {
        item: bare,
        version: library.version("items", bare.0),
        to: other,
    }));
    assert!(library.missed(instance).is_empty());
    assert_eq!(library.missed(other), missing);

    // Described as a statement of the copy, the value is no call number.
    library.catalog(CatalogCommand::SetStatements(Box::new(StatementsUpdate {
        subject: EntityRef {
            entity: EntityKind::Item,
            id: bare.0,
        },
        row_version: library.version("items", bare.0),
        statements: vec![Statement {
            property: "custodialHistory".to_owned(),
            value: Value::Literal {
                text: "Doação".to_owned(),
                language: None,
            },
        }],
    })));
    assert_eq!(library.missed(other), missing);
    library.catalog(CatalogCommand::DeleteItems(
        ItemDeletion::new(vec![bare]).unwrap(),
    ));
    assert_eq!(
        library.missed(other),
        BTreeSet::from(["hasItem".to_owned()])
    );
}

#[test]
fn an_instance_moved_answers_for_the_work_it_goes_to() {
    let library = Library::new();
    let (described, _) = library.record("O farol de vidro");
    library.set_work(described, WorkChange::Subjects(vec![heading("Faróis")]));
    let (bare, instance) = library.record("O farol de vidro (duplicado)");
    library.save(&[subject()]);
    assert_eq!(library.missed(instance).len(), 1);
    library.catalog(CatalogCommand::MoveInstance(InstanceMove {
        instance,
        version: library.version("instances", instance.0),
        to: described,
        emptied: EmptiedWork::Keep,
    }));
    assert!(library.missed(instance).is_empty());
    assert_eq!(
        library.number(&format!(
            "SELECT count(*) FROM instances WHERE work_id = {}",
            bare.0
        )),
        0
    );
}

#[test]
fn a_rule_taken_out_takes_its_marks_and_the_others_keep_theirs() {
    let library = Library::new();
    let (_, instance) = library.record("O farol de vidro");
    library.save(&[subject(), date()]);
    let kept = library.number("SELECT id FROM quality_rules WHERE property = 'subject'");
    library.save(&[subject(), subject()]);
    assert_eq!(
        library.missed(instance),
        BTreeSet::from(["subject".to_owned()])
    );
    assert_eq!(
        library.number("SELECT id FROM quality_rules"),
        kept,
        "the same rule, not read again"
    );
    library.save(&[]);
    assert_eq!(library.number("SELECT count(*) FROM quality_misses"), 0);
}

#[test]
fn a_save_over_rules_changed_meanwhile_is_refused_and_writes_nothing() {
    let library = Library::new();
    let read = library.store.quality_rules().unwrap().row_version;
    library.save(&[subject()]);
    let refused = library.submit(WriteCommand::QualityRules(QualityRulesCommand::Save {
        rules: vec![date()],
        row_version: read,
    }));
    assert!(matches!(
        refused,
        Err(CommandFailed::Rejected(WriteRefusal::QualityRules(
            QualityRulesRefusal::Stale
        )))
    ));
    let rules = library.store.quality_rules().unwrap().rules;
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].rule, subject());
}

#[test]
fn the_preview_counts_without_writing() {
    let library = Library::new();
    let (work, _) = library.record("O farol de vidro");
    library.record("Cartas do cais");
    library.set_work(work, WorkChange::Subjects(vec![heading("Faróis")]));
    assert_eq!(
        library.store.quality_preview(&[subject(), date()]).unwrap(),
        QualityPreview {
            records: 2,
            incomplete: 2,
            missing: vec![1, 2],
        }
    );
    assert_eq!(
        library.store.quality_preview(&[subject()]).unwrap(),
        QualityPreview {
            records: 2,
            incomplete: 1,
            missing: vec![1],
        }
    );
    assert_eq!(
        library.store.quality_preview(&[]).unwrap(),
        QualityPreview {
            records: 2,
            incomplete: 0,
            missing: Vec::new(),
        }
    );
    assert_eq!(library.number("SELECT count(*) FROM quality_misses"), 0);
}

#[test]
fn a_large_catalog_is_read_in_slices_and_a_record_changed_meanwhile_is_right() {
    let library = Library::new();
    let (work, _) = library.record("O farol de vidro");
    let raw = rusqlite::Connection::open(&library.database).unwrap();
    raw.busy_timeout(std::time::Duration::from_secs(10))
        .unwrap();
    raw.execute(
        "WITH RECURSIVE n (id) AS (SELECT 1000 UNION ALL SELECT id + 1 FROM n WHERE id < 21499)
         INSERT INTO instances (id, work_id, title) SELECT id, ?1, 'Volume ' || id FROM n",
        [work.0],
    )
    .unwrap();
    library.save(&[date()]);
    let first = library.store.quality_rules().unwrap();
    assert_eq!(first.incomplete, 10_000);
    assert!(!first.rules[0].measured);

    // Read at once, before the slice gets to it.
    let last = InstanceId(21_499);
    let edit = |change| {
        library
            .submit(WriteCommand::Catalog(CatalogCommand::UpdateInstance(
                Box::new(InstanceUpdate {
                    instance: last,
                    row_version: library.version("instances", last.0),
                    changes: vec![change],
                }),
            )))
            .unwrap();
    };
    edit(InstanceChange::Extent(Some("12 p.".to_owned())));
    assert_eq!(library.missed(last).len(), 1);
    edit(InstanceChange::Date(Some("1998".to_owned())));
    assert!(library.missed(last).is_empty());

    let mut slices = 0;
    while library.store.measure_quality_rules().unwrap() {
        slices += 1;
    }
    assert_eq!(slices, 2);
    let whole = library.store.quality_rules().unwrap();
    assert_eq!(whole.incomplete, 20_500);
    assert!(whole.rules[0].measured);
    library.marks_are_right();
}

#[test]
fn a_property_that_is_not_expected_narrows_nothing() {
    let library = Library::new();
    let (_, instance) = library.record("O farol de vidro");
    // No rule at all, then a rule about something else.
    assert_eq!(library.store.incomplete(None).unwrap(), None);
    assert_eq!(library.store.incomplete(Some(&subject())).unwrap(), None);
    assert!(library.store.missing_of(&[instance]).unwrap().is_empty());
    library.save(&[date(), subject()]);
    assert_eq!(library.store.incomplete(Some(&shelf_mark())).unwrap(), None);
    let found = library.store.incomplete(Some(&subject())).unwrap().unwrap();
    assert_eq!(found.instances, [instance]);
    assert!(found.measured);
    // In the order of the rules, whatever the order they were saved in.
    let missing = library.store.missing_of(&[instance]).unwrap();
    assert_eq!(missing.get(&instance).unwrap(), &[subject(), date()]);
}

/// The values a new record starts with (docs/specs/catalog/record-creation.md, items 37 to
/// 46): the title of `marc` left out.
fn starting(marc: &Record) -> NewRecord {
    let mut record = marc_to_bibframe(marc, None).unwrap();
    record.work_title.clear();
    record.instance.title.clear();
    record.items = RecordItems::default();
    record
}

impl Library {
    fn keep(
        &self,
        content: &str,
        record: &NewRecord,
        replaces: Option<i64>,
    ) -> Result<(), RecordDefaultsError> {
        self.store.change_record_defaults(
            StaffId(1),
            RecordDefaultsCommand::Save {
                content: content.to_owned(),
                record: Box::new(record.clone()),
                replaces,
            },
        )
    }

    fn defaults(&self) -> Vec<RecordDefaults> {
        self.store.record_defaults().unwrap()
    }
}

#[test]
fn a_set_of_default_values_is_replaced_only_by_who_saw_it() {
    let library = Library::new();
    assert!(library.defaults().is_empty());
    let first = starting(&marc("260$a", "Recife"));
    let second = starting(&marc("260$a", "Olinda"));
    library.keep("txt", &first, None).unwrap();
    library.keep("prm", &second, None).unwrap();
    // By content type, each one whole.
    let kept: Vec<_> = library
        .defaults()
        .into_iter()
        .map(|set| (set.content, set.record, set.row_version))
        .collect();
    assert_eq!(
        kept,
        [
            ("prm".to_owned(), second.clone(), 1),
            ("txt".to_owned(), first.clone(), 1),
        ]
    );

    // Not told of the set, or told of one that changed since: nothing is written.
    let kept = |row_version| {
        Err(RecordDefaultsError::Refused(RecordDefaultsRefusal::Kept {
            row_version,
        }))
    };
    assert_eq!(library.keep("txt", &second, None), kept(1));
    library.keep("txt", &second, Some(1)).unwrap();
    assert_eq!(library.keep("txt", &first, Some(1)), kept(2));
    let text = library.defaults().pop().unwrap();
    assert_eq!((text.record, text.row_version), (second, 2));

    let remove = |row_version| {
        library.store.change_record_defaults(
            StaffId(1),
            RecordDefaultsCommand::Remove {
                content: "txt".to_owned(),
                row_version,
            },
        )
    };
    let stale = Err(RecordDefaultsError::Refused(RecordDefaultsRefusal::Stale));
    assert_eq!(remove(1), stale);
    remove(2).unwrap();
    assert_eq!(remove(2), stale);
    assert_eq!(library.defaults().len(), 1);
}

#[test]
fn a_default_heading_follows_its_authority() {
    let library = Library::new();
    let mut record = starting(&marc("700$a", "Prado, Helena"));
    record.subjects = vec![heading("Faróis")];
    library.catalog(CatalogCommand::AddRecord(Box::new(NewRecord {
        work_title: "Cartas do cais".to_owned(),
        ..record.clone()
    })));
    let agent = library.number("SELECT id FROM agents");
    let topic = library.number("SELECT id FROM subjects WHERE heading = 'Faróis'");
    record.contributions.first_mut().unwrap().authority = Some(AgentId(agent));
    record.subjects.first_mut().unwrap().authority = Some(SubjectId(topic));
    library.keep("txt", &record, None).unwrap();

    let direct = rusqlite::Connection::open(&library.database).unwrap();
    direct
        .execute("UPDATE agents SET heading = 'Prado, Helena S.'", [])
        .unwrap();
    let headings = |library: &Library| {
        let record = library.defaults().pop().unwrap().record;
        let contribution = record.contributions.first().unwrap();
        let subject = record.subjects.first().unwrap();
        (
            (contribution.heading.clone(), contribution.authority),
            (subject.heading.clone(), subject.authority),
        )
    };
    let linked = ("Faróis".to_owned(), Some(SubjectId(topic)));
    assert_eq!(
        headings(&library),
        (
            ("Prado, Helena S.".to_owned(), Some(AgentId(agent))),
            linked.clone()
        )
    );

    // An authority that is gone leaves its words.
    direct
        .execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM contributions; DELETE FROM agents;")
        .unwrap();
    assert_eq!(
        headings(&library),
        (("Prado, Helena".to_owned(), None), linked)
    );
}

/// A MARC21 record with a title, one Item and one more field.
fn marc(field: &str, value: &str) -> Record {
    let (tag, code) = field.split_once('$').unwrap();
    let code = code.as_bytes().first().copied().unwrap();
    let data = |tag: &str, indicators: [u8; 2], subfields: &[(u8, &str)]| Field::Data {
        tag: Tag::new(tag.as_bytes().try_into().unwrap()),
        indicators,
        subfields: subfields
            .iter()
            .map(|(code, value)| Subfield {
                code: *code,
                value: value.as_bytes().to_vec(),
            })
            .collect(),
    };
    let title = (b'a', "O farol de vidro");
    let mut item = vec![(b'a', "Central"), (b'b', "Central"), (b'y', "Livros")];
    let mut fields = Vec::new();
    match tag {
        "245" => fields.push(data("245", *b"10", &[title, (code, value)])),
        "952" => {
            item.push((code, value));
            fields.push(data("245", *b"10", &[title]));
        }
        "264" => fields.extend([
            data("245", *b"10", &[title]),
            data("264", *b" 1", &[(code, value)]),
        ]),
        // The first indicator says the kind of number: `3` is an EAN.
        "024" => fields.extend([
            data("245", *b"10", &[title]),
            data("024", *b"3 ", &[(code, value)]),
        ]),
        // The second indicator of a subject names its thesaurus: `4` says none.
        _ if tag.starts_with('6') => fields.extend([
            data("245", *b"10", &[title]),
            data(tag, *b" 4", &[(code, value)]),
        ]),
        _ => fields.extend([
            data("245", *b"10", &[title]),
            data(tag, *b"  ", &[(code, value)]),
        ]),
    }
    fields.push(data("952", *b"  ", &item));
    Record {
        leader: *b"00000nam a2200000 a 4500",
        fields,
    }
}

/// The rules suggested from what a Koha framework requires ask for what the field fills: a
/// record that came with the field misses nothing of its rule.
#[test]
fn a_field_koha_required_fills_the_rule_suggested_for_it() {
    let library = Library::new();
    let mut unfilled = Vec::new();
    for (field, value) in [
        ("020$a", "9788535914849"),
        ("022$a", "1234-5679"),
        ("024$a", "1234567890"),
        ("041$a", "por"),
        ("043$a", "s-bl---"),
        ("050$a", "PQ9698"),
        ("080$a", "869.0(81)"),
        ("082$a", "869.3"),
        ("084$a", "B869"),
        ("100$a", "Prado, Helena"),
        ("110$a", "Sociedade do Farol"),
        ("111$a", "Encontro do Farol"),
        ("245$c", "Helena Prado"),
        ("250$a", "2. ed."),
        ("260$a", "Recife"),
        ("260$b", "Cais"),
        ("260$c", "1998"),
        ("264$a", "Recife"),
        ("264$b", "Cais"),
        ("264$c", "1998"),
        ("300$a", "212 p."),
        ("300$c", "21 cm"),
        ("310$a", "Mensal"),
        ("336$b", "txt"),
        ("337$b", "n"),
        ("338$b", "nc"),
        ("380$a", "Romance"),
        ("440$a", "Farol"),
        ("490$a", "Farol"),
        ("500$a", "Capa dura."),
        ("505$a", "O cais. O vidro."),
        ("520$a", "Um farol."),
        ("521$a", "Adultos."),
        ("561$a", "Doado por uma escola."),
        ("600$a", "Prado, Helena"),
        ("610$a", "Sociedade do Farol"),
        ("611$a", "Encontro do Farol"),
        ("630$a", "Cartas do cais"),
        ("648$a", "1998"),
        ("650$a", "Faróis"),
        ("651$a", "Recife"),
        ("653$a", "mar"),
        ("655$a", "Romance"),
        ("690$a", "Mar"),
        ("700$a", "Prado, Helena"),
        ("710$a", "Sociedade do Farol"),
        ("711$a", "Encontro do Farol"),
        ("830$a", "Farol"),
        ("856$u", "https://example.org/farol"),
        ("952$p", "0001"),
        ("952$8", "Infantil"),
        ("952$c", "Estante 1"),
        ("952$d", "2024-05-02"),
        ("952$h", "n. 3"),
        ("952$i", "77"),
        ("952$o", "869.3 P896f"),
    ] {
        let required = LeftBehind {
            lines: vec![LeftLine::Framework {
                code: String::new(),
                name: String::new(),
                required: vec![field.to_owned()],
            }],
        }
        .required_fields();
        let rules: Vec<_> = required.rules.into_iter().collect();
        assert_eq!(rules.len(), 1, "{field}");
        library.save(&rules);
        let CatalogOutput::Record { instance, .. } = library.catalog(CatalogCommand::AddRecord(
            Box::new(marc_to_bibframe(&marc(field, value), None).unwrap()),
        )) else {
            panic!("{field}: no record");
        };
        if !library.missed(instance).is_empty() {
            unfilled.push(field);
        }
    }
    assert_eq!(unfilled, [""; 0]);
}
