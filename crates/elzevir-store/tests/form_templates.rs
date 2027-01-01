// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates on SQLite (docs/specs/catalog/record-templates.md, items 13 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, CatalogReader, NewInstance, NewRecord, RecordItems};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::export::stored_record;
use elzevir_app::form_demands::{Left, in_force, missing_in_new};
use elzevir_app::form_templates::{
    FormChoice, FormTemplateCommand, FormTemplateError, FormTemplateId, FormTemplateRefusal,
    FormTemplates, KeptTemplate, MAX_TEMPLATES, TemplateEffect,
};
use elzevir_app::quality_rules::QualityRulesStore;
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::{InstanceId, SubjectKind};
use elzevir_domain::form_template::{
    Demand, FieldName, FormTemplate, RecordKinds, StartingValue, TemplateField, TemplateProblem,
    TemplateSection, TemplateUse, ValueSource,
};
use elzevir_domain::quality::QualityRule;
use elzevir_domain::statement::{Description, EntityKind, Statement, Value};
use elzevir_domain::value_list::ValueList;
use elzevir_store::{ElzevirHandler, ElzevirStore, StoreConfig};

struct Library {
    _dir: tempfile::TempDir,
    store: ElzevirStore,
}

fn field(entity: EntityKind, property: &str) -> TemplateField {
    TemplateField::new(FieldName::new(entity, property).unwrap())
}

fn asked(entity: EntityKind, property: &str, demand: Demand) -> TemplateField {
    TemplateField {
        demand,
        ..field(entity, property)
    }
}

/// A template with the titles and `more`, for `uses`.
fn template(name: &str, uses: &[TemplateUse], more: Vec<TemplateField>) -> FormTemplate {
    let titles = vec![
        field(EntityKind::Work, "title"),
        field(EntityKind::Instance, "title"),
    ];
    let section = |name: &str, folded, fields| TemplateSection {
        name: name.to_owned(),
        folded,
        fields,
    };
    FormTemplate {
        name: name.to_owned(),
        description: String::new(),
        uses: uses.to_vec(),
        sections: vec![
            section("Títulos", false, titles),
            section("O resto", true, more),
        ],
    }
}

fn text() -> TemplateUse {
    TemplateUse::Content("txt".to_owned())
}

fn coded(property: &str, scheme: &str, code: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Concept {
            scheme: scheme.to_owned(),
            code: code.to_owned(),
        },
    }
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = ElzevirStore::open(
            &dir.path().join("elzevir.db"),
            &StoreConfig::default(),
            ElzevirHandler,
        )
        .unwrap();
        Self { _dir: dir, store }
    }

    fn change(
        &self,
        command: FormTemplateCommand,
    ) -> Result<Option<FormTemplateId>, FormTemplateError> {
        self.store.change_form_templates(StaffId(1), command)
    }

    fn add(&self, template: &FormTemplate) -> FormTemplateId {
        self.change(FormTemplateCommand::Add(template.clone()))
            .unwrap()
            .unwrap()
    }

    fn refusal(&self, command: FormTemplateCommand) -> FormTemplateRefusal {
        match self.change(command) {
            Err(FormTemplateError::Refused(refusal)) => refusal,
            other => panic!("expected a refusal, got {other:?}"),
        }
    }

    fn kept(&self) -> Vec<KeptTemplate> {
        self.store.form_templates().unwrap()
    }

    fn names(&self) -> Vec<String> {
        let kept = self.kept().into_iter();
        kept.map(|kept| kept.template.name).collect()
    }

    fn record(&self, title: &str, content: &str, instance: NewInstance) {
        let command = CatalogCommand::AddRecord(Box::new(NewRecord {
            work_title: title.to_owned(),
            work_description: Description {
                classes: vec!["Text".to_owned()],
                statements: vec![coded("content", "contentTypes", content)],
            },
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
                ..instance
            },
        }));
        let written = self
            .store
            .submit(WriteCommand::Catalog(command))
            .unwrap()
            .wait();
        assert!(matches!(written, Ok(WriteOutput::Catalog(_))));
    }

    fn effect(&self, uses: &[TemplateUse], more: Vec<TemplateField>) -> (u64, u64, u64) {
        let TemplateEffect {
            records,
            with_hidden,
            missing,
        } = self
            .store
            .template_effect(&template("Prévia", uses, more))
            .unwrap();
        (records, with_hidden, missing)
    }
}

#[test]
fn a_template_is_read_back_as_it_was_written() {
    let library = Library::new();
    assert!(library.kept().is_empty());
    let mut thesis = template(
        "Tese",
        &[TemplateUse::Class("Dissertation".to_owned()), text()],
        vec![
            asked(EntityKind::Work, "contribution", Demand::Required),
            asked(EntityKind::Item, "note", Demand::Folded),
            field(EntityKind::Instance, "provisionActivity.date"),
        ],
    );
    thesis.uses.retain(TemplateUse::is_known);
    thesis.description = "Trabalhos de conclusão".to_owned();
    let author = thesis.sections.last_mut().unwrap().fields.first_mut();
    let author = author.unwrap();
    author.single = true;
    author.label = Some("Autoria".to_owned());
    author.help = Some("Quem defendeu.".to_owned());
    author.starting = Some(StartingValue::Text("year".to_owned()));
    let date = thesis.sections.last_mut().unwrap().fields.last_mut();
    date.unwrap().starting = Some(StartingValue::Year);
    let id = library.add(&thesis);
    let kept = library.kept().pop().unwrap();
    assert_eq!(
        kept,
        KeptTemplate {
            id,
            template: thesis.clone(),
            on: false,
            row_version: 1,
        }
    );

    // Saved over the version read, and only over it.
    thesis.sections.truncate(1);
    thesis.uses.clear();
    let save = |row_version| FormTemplateCommand::Save {
        id,
        template: thesis.clone(),
        row_version,
    };
    library.change(save(1)).unwrap();
    assert_eq!(library.refusal(save(1)), FormTemplateRefusal::Stale);
    let kept = library.kept().pop().unwrap();
    assert_eq!((kept.template, kept.row_version), (thesis, 2));
}

#[test]
fn templates_are_ordered_turned_on_and_deleted() {
    let library = Library::new();
    let ids: Vec<_> = ["Livro", "Tese", "Disco"]
        .iter()
        .map(|name| library.add(&template(name, &[], Vec::new())))
        .collect();
    let [book, thesis, disc] = ids[..] else {
        panic!("three templates")
    };
    let shift = |id, up| {
        let name = String::new();
        library
            .change(FormTemplateCommand::Move { id, name, up })
            .unwrap();
        library.names()
    };
    assert_eq!(shift(disc, true), ["Livro", "Disco", "Tese"]);
    assert_eq!(shift(book, false), ["Disco", "Livro", "Tese"]);
    // The first and the last stay.
    assert_eq!(shift(disc, true), ["Disco", "Livro", "Tese"]);
    assert_eq!(shift(thesis, false), ["Disco", "Livro", "Tese"]);

    let switch = |on, row_version| FormTemplateCommand::Switch {
        id: thesis,
        name: "Tese".to_owned(),
        on,
        row_version,
    };
    library.change(switch(true, 1)).unwrap();
    assert_eq!(
        library.refusal(switch(false, 1)),
        FormTemplateRefusal::Stale
    );
    let on: Vec<_> = library.kept().iter().map(|kept| kept.on).collect();
    assert_eq!(on, [false, false, true]);

    let delete = |row_version| FormTemplateCommand::Delete {
        id: thesis,
        name: "Tese".to_owned(),
        row_version,
    };
    assert_eq!(library.refusal(delete(1)), FormTemplateRefusal::Stale);
    library.change(delete(2)).unwrap();
    assert_eq!(library.refusal(delete(2)), FormTemplateRefusal::Stale);
    assert_eq!(library.names(), ["Disco", "Livro"]);
    // Nothing of it stays behind.
    let left: i64 = library
        .store
        .readers()
        .read(|c| {
            c.query_row(
                "SELECT count(*) FROM form_template_fields WHERE template_id = ?1",
                [thesis.0],
                |row| row.get(0),
            )
        })
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn what_cannot_be_kept_writes_nothing() {
    let library = Library::new();
    let author = field(EntityKind::Work, "contribution");
    let id = library.add(&template("Edição", &[], vec![author.clone()]));
    let before = library.kept();
    assert_eq!(
        library.refusal(FormTemplateCommand::Add(template(
            "EDIÇÃO",
            &[],
            Vec::new()
        ))),
        FormTemplateRefusal::NameTaken("EDIÇÃO".to_owned())
    );
    let twice = template("Edição", &[], vec![author.clone(), author.clone()]);
    assert_eq!(
        library.refusal(FormTemplateCommand::Save {
            id,
            template: twice,
            row_version: 1,
        }),
        FormTemplateRefusal::Written(TemplateProblem::FieldTwice(author.field))
    );
    assert_eq!(library.kept(), before);
    for number in 1..MAX_TEMPLATES {
        library.add(&template(&number.to_string(), &[], Vec::new()));
    }
    let more = FormTemplateCommand::Add(template("Mais um", &[], Vec::new()));
    assert_eq!(library.refusal(more), FormTemplateRefusal::Full);
}

#[test]
fn the_preview_counts_what_is_hidden_and_what_is_missing() {
    let library = Library::new();
    library.record("O farol de vidro", "txt", NewInstance::default());
    library.record(
        "Cartas do cais",
        "txt",
        NewInstance {
            date: Some("1998".to_owned()),
            description: Description {
                classes: Vec::new(),
                statements: vec![coded("issuance", "issuance", "mono")],
            },
            ..NewInstance::default()
        },
    );
    library.record("Canções do porto", "prm", NewInstance::default());

    let content = || field(EntityKind::Work, "content");
    let issuance = || field(EntityKind::Instance, "issuance");
    let date = |demand| asked(EntityKind::Instance, "provisionActivity.date", demand);
    // Two texts; the content type of both is not shown.
    assert_eq!(library.effect(&[text()], Vec::new()), (2, 2, 0));
    // With it shown, one still has a date and a mode of issuance.
    assert_eq!(library.effect(&[text()], vec![content()]), (2, 1, 0));
    // A field under "More fields" is shown.
    let shown = vec![content(), issuance(), date(Demand::Folded)];
    assert_eq!(library.effect(&[text()], shown), (2, 0, 0));
    let required = vec![content(), issuance(), date(Demand::Required)];
    assert_eq!(library.effect(&[text()], required), (2, 0, 1));
    // By class, by mode of issuance, by any of several, and by hand.
    let class = TemplateUse::Class("Text".to_owned());
    let single = TemplateUse::Issuance("mono".to_owned());
    let music = TemplateUse::Content("prm".to_owned());
    assert_eq!(library.effect(&[class], Vec::new()).0, 3);
    assert_eq!(
        library.effect(std::slice::from_ref(&single), Vec::new()).0,
        1
    );
    assert_eq!(library.effect(&[single, music], Vec::new()).0, 2);
    assert_eq!(library.effect(&[], Vec::new()), (0, 0, 0));
}

/// What was chosen for the form of a record is kept beside it, and goes with either.
#[test]
fn the_choice_of_a_record_is_remembered_until_it_or_the_template_goes() {
    let library = Library::new();
    for title in ["O farol de vidro", "Cartas do cais"] {
        library.record(title, "txt", NewInstance::default());
    }
    let (first, second) = (InstanceId(1), InstanceId(2));
    let id = library.add(&template("Tese", &[], Vec::new()));
    let choose =
        |instance, choice| library.change(FormTemplateCommand::Choose { instance, choice });
    let chosen = |instance| library.store.form_choice(instance).unwrap();
    let thesis = Some(FormChoice::Template(id));
    let versions = || -> (i64, i64) {
        let sql = "SELECT (SELECT sum(row_version) FROM instances),
                          (SELECT sum(row_version) FROM works)";
        let read = library
            .store
            .readers()
            .read(|c| c.query_row(sql, [], |row| Ok((row.get(0)?, row.get(1)?))));
        read.unwrap()
    };
    let before = versions();

    assert_eq!(chosen(first), None);
    assert_eq!(choose(first, thesis).unwrap(), Some(id));
    assert_eq!(chosen(first), thesis);
    // The last one holds, and each record has its own.
    assert_eq!(choose(first, Some(FormChoice::Complete)).unwrap(), None);
    assert_eq!(chosen(first), Some(FormChoice::Complete));
    assert_eq!(chosen(second), None);
    assert_eq!(choose(first, None).unwrap(), None);
    assert_eq!(chosen(first), None);
    // The record is as it was.
    assert_eq!(versions(), before);

    // A record or a template that is gone is refused, and nothing is kept.
    let refused =
        |instance, choice| library.refusal(FormTemplateCommand::Choose { instance, choice });
    assert_eq!(
        refused(InstanceId(9), thesis),
        FormTemplateRefusal::NoRecord
    );
    let unknown = Some(FormChoice::Template(FormTemplateId(9)));
    assert_eq!(refused(first, unknown), FormTemplateRefusal::Stale);
    assert_eq!(chosen(first), None);

    // The template goes: its records go by their kind again, and "Complete" stays.
    choose(first, thesis).unwrap();
    choose(second, Some(FormChoice::Complete)).unwrap();
    let name = "Tese".to_owned();
    let row_version = 1;
    let delete = FormTemplateCommand::Delete {
        id,
        name,
        row_version,
    };
    library.change(delete).unwrap();
    assert_eq!(chosen(first), None);
    assert_eq!(chosen(second), Some(FormChoice::Complete));
}

/// What the marks say of each record, by its title.
fn missed(library: &Library) -> Vec<(String, Vec<String>)> {
    let found = library.store.incomplete(None).unwrap();
    let ids = found.map_or_else(Vec::new, |found| found.instances);
    let missing = library.store.missing_of(&ids).unwrap();
    missing
        .into_iter()
        .map(|(id, rules)| {
            let view = library.store.instance(id).unwrap().unwrap();
            let rules = rules.iter().map(|rule| rule.property().to_owned());
            (view.title, rules.collect())
        })
        .collect()
}

fn marks(pairs: &[(&str, &[&str])]) -> Vec<(String, Vec<String>)> {
    let owned = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let all = pairs.iter();
    all.map(|(title, names)| ((*title).to_owned(), owned(names)))
        .collect()
}

/// Item 9a: each record is marked by its own template, and only while it is on.
#[test]
fn a_record_is_marked_by_the_template_that_is_for_it() {
    let library = Library::new();
    let dated = NewInstance {
        date: Some("1998".to_owned()),
        ..NewInstance::default()
    };
    library.record("O farol de vidro", "txt", NewInstance::default());
    library.record("Cartas do cais", "txt", dated);
    library.record("Canções do porto", "prm", NewInstance::default());
    let required = |demand| asked(EntityKind::Instance, "provisionActivity.date", demand);
    let thesis = library.add(&template(
        "Tese",
        &[text()],
        vec![
            required(Demand::Required),
            asked(EntityKind::Work, "summary", Demand::Recommended),
            asked(EntityKind::Work, "language", Demand::Optional),
            asked(EntityKind::Item, "note", Demand::Required),
        ],
    ));
    let disc = library.add(&template("Disco", &[], vec![required(Demand::Required)]));
    let switch = |id, on, row_version| FormTemplateCommand::Switch {
        id,
        name: String::new(),
        on,
        row_version,
    };
    assert_eq!(missed(&library), []);
    library.change(switch(thesis, true, 1)).unwrap();
    let both: &[&str] = &["summary", "provisionActivity.date"];
    let texts = [("O farol de vidro", both), ("Cartas do cais", &["summary"])];
    assert_eq!(missed(&library), marks(&texts));

    // The rules of the library are apart, and stay when the template goes.
    let rules = library.store.quality_rules().unwrap();
    assert!(
        rules
            .rules
            .iter()
            .all(|rule| !rule.for_all && rule.measured)
    );
    let summary = QualityRule::new(EntityKind::Work, "summary").unwrap();
    let save = |rules: Vec<QualityRule>| {
        let version = library.store.quality_rules().unwrap().row_version;
        let saved = library.store.save_quality_rules(StaffId(1), rules, version);
        saved.unwrap();
    };
    save(vec![summary.clone()]);
    let song: (&str, &[&str]) = ("Canções do porto", &["summary"]);
    assert_eq!(missed(&library), marks(&[texts[0], texts[1], song]));
    save(Vec::new());
    assert_eq!(missed(&library), marks(&texts));

    // By hand, the song goes by the template of the discs.
    library.change(switch(disc, true, 1)).unwrap();
    let choose = |choice| FormTemplateCommand::Choose {
        instance: InstanceId(3),
        choice,
    };
    library
        .change(choose(Some(FormChoice::Template(disc))))
        .unwrap();
    let dated: (&str, &[&str]) = ("Canções do porto", &["provisionActivity.date"]);
    assert_eq!(missed(&library), marks(&[texts[0], texts[1], dated]));
    library.change(choose(Some(FormChoice::Complete))).unwrap();
    assert_eq!(missed(&library), marks(&texts));

    // A record written now is marked by the same transaction.
    library.record("Atas da barra", "txt", NewInstance::default());
    let more = [texts[0], texts[1], ("Atas da barra", both)];
    assert_eq!(missed(&library), marks(&more));

    library.change(switch(thesis, false, 2)).unwrap();
    assert_eq!(missed(&library), []);
    // The other one still asks for the date, and goes too.
    assert_eq!(library.store.quality_rules().unwrap().rules.len(), 1);
    library.change(switch(disc, false, 2)).unwrap();
    assert_eq!(library.store.quality_rules().unwrap().rules, []);
}

/// The server and the marks choose the same template for a record (items 1 and 8a).
#[test]
fn the_marks_and_the_form_agree_on_the_template() {
    let library = Library::new();
    let single = TemplateUse::Issuance("mono".to_owned());
    let class = TemplateUse::Class("Text".to_owned());
    for content in ["txt", "prm"] {
        for statements in [Vec::new(), vec![coded("issuance", "issuance", "mono")]] {
            let description = Description {
                classes: Vec::new(),
                statements,
            };
            let instance = NewInstance {
                description,
                ..NewInstance::default()
            };
            library.record(&format!("{content} {instance:?}"), content, instance);
        }
    }
    let uses = [
        vec![text()],
        vec![single, text()],
        vec![class.clone()],
        vec![class],
    ];
    let properties = ["summary", "language", "subject", "contribution"];
    for (number, (uses, property)) in uses.iter().zip(properties).enumerate() {
        let asks = asked(EntityKind::Work, property, Demand::Required);
        let id = library.add(&template(&number.to_string(), uses, vec![asks]));
        library
            .change(FormTemplateCommand::Switch {
                id,
                name: String::new(),
                on: true,
                row_version: 1,
            })
            .unwrap();
        let kept = library.kept();
        for id in 1..=4 {
            let record = stored_record(&library.store, InstanceId(id))
                .unwrap()
                .unwrap();
            let record = record.record;
            let kinds = RecordKinds::of(&record.work_description, &record.instance.description);
            let by_form: Vec<_> = in_force(&kept, None, &kinds)
                .map(|kept| {
                    let left = Left::stored(&record);
                    let missing = missing_in_new(&kept.template, EntityKind::Work, left);
                    missing.iter().map(|one| one.field.property()).collect()
                })
                .unwrap_or_default();
            let ids = [InstanceId(id)];
            let mut marked = library.store.missing_of(&ids).unwrap();
            let marked = marked.remove(&InstanceId(id)).unwrap_or_default();
            let marked: Vec<_> = marked.iter().map(QualityRule::property).collect();
            assert_eq!(marked, by_form, "{number} {id}");
        }
    }
}

fn list(name: &str, values: &[&str]) -> ValueList {
    ValueList {
        name: name.to_owned(),
        values: values.iter().map(|value| (*value).to_owned()).collect(),
    }
}

#[test]
fn a_list_is_kept_changed_and_deleted_only_when_no_template_uses_it() {
    let library = Library::new();
    let publishers = list("Editoras", &["Cais", "Aurora"]);
    let add = |list: &ValueList| library.change(FormTemplateCommand::AddList(list.clone()));
    add(&publishers).unwrap();
    add(&list("Ágata", &["A"])).unwrap();
    let lists = library.store.value_lists().unwrap();
    let names: Vec<_> = lists.iter().map(|kept| kept.list.name.as_str()).collect();
    assert_eq!(names, ["Ágata", "Editoras"]);
    let kept = lists.last().unwrap().clone();
    assert_eq!((&kept.list, kept.row_version), (&publishers, 1));
    assert_eq!(
        library.refusal(FormTemplateCommand::AddList(list("EDITORAS", &["B"]))),
        FormTemplateRefusal::ListNameTaken("EDITORAS".to_owned())
    );

    // The source of each field is read back as it was written.
    let from = |entity, property, source, single| TemplateField {
        source: Some(source),
        single,
        ..field(entity, property)
    };
    let people = ValueSource::Authorities(vec![SubjectKind::Person, SubjectKind::Family]);
    let written = template(
        "Tese",
        &[text()],
        vec![
            from(EntityKind::Work, "contribution", people, true),
            from(EntityKind::Work, "content", ValueSource::Official, false),
            from(
                EntityKind::Instance,
                "provisionActivity.agent",
                ValueSource::List(kept.id),
                false,
            ),
        ],
    );
    let id = library.add(&written);
    let stored = library.store.form_templates().unwrap();
    assert_eq!(stored.first().unwrap().template, written);
    assert!(stored.first().unwrap().uses_list(kept.id));

    let delete = |row_version| FormTemplateCommand::DeleteList {
        id: kept.id,
        name: "Editoras".to_owned(),
        row_version,
    };
    assert_eq!(
        library.refusal(delete(1)),
        FormTemplateRefusal::ListInUse(vec!["Tese".to_owned()])
    );
    let save = |row_version| FormTemplateCommand::SaveList {
        id: kept.id,
        list: list("Editoras", &["Aurora", "Farol"]),
        row_version,
    };
    library.change(save(1)).unwrap();
    assert_eq!(library.refusal(save(1)), FormTemplateRefusal::StaleList);
    library
        .change(FormTemplateCommand::Delete {
            id,
            name: "Tese".to_owned(),
            row_version: 1,
        })
        .unwrap();
    library.change(delete(2)).unwrap();
    assert_eq!(library.store.value_lists().unwrap().len(), 1);
    // A template whose page offered the list before it was deleted.
    assert_eq!(
        library.refusal(FormTemplateCommand::Add(written)),
        FormTemplateRefusal::StaleList
    );
}
