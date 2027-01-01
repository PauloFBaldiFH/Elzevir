// SPDX-License-Identifier: GPL-3.0-or-later
//! The record templates on SQLite (docs/specs/catalog/record-templates.md, items 13 to 15).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::catalog::{CatalogCommand, NewInstance, NewRecord, RecordItems};
use elzevir_app::commands::{WriteCommand, WriteOutput};
use elzevir_app::form_templates::{
    FormChoice, FormTemplateCommand, FormTemplateError, FormTemplateId, FormTemplateRefusal,
    FormTemplates, KeptTemplate, MAX_TEMPLATES, TemplateEffect,
};
use elzevir_app::staff::StaffId;
use elzevir_domain::catalog::InstanceId;
use elzevir_domain::form_template::{
    Demand, FieldName, FormTemplate, TemplateField, TemplateProblem, TemplateSection, TemplateUse,
};
use elzevir_domain::statement::{Description, EntityKind, Statement, Value};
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
