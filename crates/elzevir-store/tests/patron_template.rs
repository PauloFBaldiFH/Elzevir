// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's template of the patron form in the store
//! (docs/specs/circulation/patron-form.md, items 15 to 24).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_fields::{FieldChange, FieldKind, PatronFieldSpec};
use elzevir_app::patron_template::PatronTemplateChange;
use elzevir_app::patrons::{PatronCommand, PatronDesk, PatronOutput, PatronRefusal};
use elzevir_domain::patron::{PatronCategoryId, PatronFieldId};
use elzevir_domain::patron_form::FormField;
use elzevir_domain::patron_template::{
    PatronStart, PatronTemplate, PatronTemplateProblem, TemplateEntry, TemplatePart, TemplateRow,
};
use elzevir_store::{CommandFailed, ElzevirHandler, ElzevirStore, StoreConfig};

const PHONE: TemplateEntry = TemplateEntry::Own(FormField::Phone);

struct Library {
    dir: tempfile::TempDir,
    store: Option<ElzevirStore>,
}

fn open(dir: &tempfile::TempDir) -> ElzevirStore {
    let file = dir.path().join("elzevir.db");
    ElzevirStore::open(&file, &StoreConfig::default(), ElzevirHandler).unwrap()
}

impl Library {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Some(open(&dir));
        Self { dir, store }
    }

    fn store(&self) -> &ElzevirStore {
        self.store.as_ref().unwrap()
    }

    fn submit(&self, command: PatronCommand) -> Result<PatronOutput, PatronRefusal> {
        let sent = self.store().submit(WriteCommand::Patrons(command)).unwrap();
        match sent.wait() {
            Ok(WriteOutput::Patrons(output)) => Ok(output),
            Err(CommandFailed::Rejected(WriteRefusal::Patrons(refusal))) => Err(refusal),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn change(&self, change: PatronTemplateChange) -> Result<PatronOutput, PatronRefusal> {
        self.submit(PatronCommand::ChangeTemplate(Box::new(change)))
    }

    fn save(&self, template: &PatronTemplate, row_version: i64) -> Result<(), PatronRefusal> {
        let change = PatronTemplateChange::Save {
            template: template.clone(),
            row_version,
        };
        self.change(change).map(|_| ())
    }

    /// The template in force and its version.
    fn kept(&self) -> (PatronTemplate, i64) {
        let kept = self.store().form_template().unwrap();
        (kept.template, kept.row_version)
    }

    fn field(&self, name: &str) -> PatronFieldId {
        let spec = PatronFieldSpec {
            name: name.to_owned(),
            kind: FieldKind::Date,
            repeatable: false,
            unique: false,
            required: false,
            categories: Vec::new(),
            opac_shown: false,
            searchable: false,
            printed_on_cards: false,
        };
        let created = PatronCommand::ChangeField(Box::new(FieldChange::Create(spec)));
        match self.submit(created) {
            Ok(PatronOutput::FieldChanged(Some(id))) => id,
            other => panic!("unexpected {other:?}"),
        }
    }

    /// Runs `sql` with the store closed, and opens it again.
    fn rewound(&mut self, sql: &str) {
        self.store.take().unwrap().shutdown().unwrap();
        let file = self.dir.path().join("elzevir.db");
        let connection = rusqlite::Connection::open(file).unwrap();
        connection.execute_batch(sql).unwrap();
        drop(connection);
        self.store = Some(open(&self.dir));
    }
}

/// Two sections, with the library's texts on the phone and a date that starts today.
fn template(date: PatronFieldId) -> PatronTemplate {
    let part = |name: &str, rows: Vec<TemplateRow>| TemplatePart {
        name: name.to_owned(),
        rows,
    };
    let phone = TemplateRow {
        label: Some(" WhatsApp ".to_owned()),
        help: Some("With the area code".to_owned()),
        starting: Some(PatronStart::Text("(77)\n=1".to_owned())),
        ..TemplateRow::new(PHONE)
    };
    let date = TemplateRow {
        starting: Some(PatronStart::Today),
        ..TemplateRow::new(TemplateEntry::Extra(date))
    };
    PatronTemplate {
        sections: vec![
            part("Contact", vec![date, phone]),
            part("", vec![TemplateRow::new(TemplateEntry::Surname)]),
        ],
    }
}

#[test]
fn a_template_is_kept_whole_and_goes_back_to_the_original() {
    let library = Library::new();
    let signed = library.field("Signed on");
    let original = PatronTemplate::original(&[signed]);
    assert_eq!(library.kept(), (original.clone(), 0));

    library.save(&template(signed), 0).unwrap();
    let (kept, version) = library.kept();
    assert_eq!(version, 1);
    let names: Vec<_> = kept
        .sections
        .iter()
        .map(|part| part.name.as_str())
        .collect();
    assert_eq!(names, ["Contact", ""]);
    let phone = kept.row(PHONE).unwrap();
    assert_eq!(phone.label.as_deref(), Some("WhatsApp"));
    assert_eq!(phone.starting, Some(PatronStart::Text("(77)\n=1".into())));
    let signed = kept.row(TemplateEntry::Extra(signed)).unwrap();
    assert_eq!(signed.starting, Some(PatronStart::Today));
    // What the post left out is on the form all the same.
    assert_eq!(kept.rows().count(), original.rows().count());

    // Who read it before, or after the change that a reset took away, is told.
    for stale in [0, 2] {
        assert_eq!(library.save(&kept, stale), Err(PatronRefusal::FormStale));
    }
    library
        .change(PatronTemplateChange::Reset { row_version: 1 })
        .unwrap();
    assert_eq!(library.kept(), (original.clone(), 2));
    assert_eq!(library.save(&kept, 1), Err(PatronRefusal::FormStale));
    library.save(&kept, 2).unwrap();
    assert_eq!(library.kept(), (kept, 3));
}

#[test]
fn a_new_field_enters_at_the_end_and_a_deleted_one_leaves() {
    let library = Library::new();
    let signed = library.field("Signed on");
    library.save(&template(signed), 0).unwrap();
    let left = library.field("Left on");
    let (kept, _) = library.kept();
    let last = kept.rows().last().unwrap().entry;
    assert_eq!(last, TemplateEntry::Extra(left));

    let deleted = PatronCommand::ChangeField(Box::new(FieldChange::Delete(signed)));
    library.submit(deleted).unwrap();
    let (kept, version) = library.kept();
    assert_eq!(kept.row(TemplateEntry::Extra(signed)), None);
    assert_eq!(kept.sections.first().unwrap().rows.len(), 1);
    // The version is the one of the page: the field is no change to the template.
    assert_eq!(version, 1);
    library.save(&kept, 1).unwrap();
}

#[test]
fn a_template_that_cannot_be_kept_changes_nothing() {
    let library = Library::new();
    let signed = library.field("Signed on");
    let mut wrong = template(signed);
    let first = wrong.sections.first_mut().unwrap();
    first.rows.first_mut().unwrap().starting = Some(PatronStart::Text("soon".to_owned()));
    let problem = PatronTemplateProblem::Starting(TemplateEntry::Extra(signed));
    assert_eq!(
        library.save(&wrong, 0),
        Err(PatronRefusal::Template(problem))
    );
    let none = PatronTemplate::default();
    let problem = PatronTemplateProblem::Sections;
    assert_eq!(
        library.save(&none, 0),
        Err(PatronRefusal::Template(problem))
    );
    assert_eq!(library.kept().1, 0);
}

/// The one category a field had before goes with it to the table of several.
#[test]
fn the_category_of_each_field_survives_the_migration() {
    let mut library = Library::new();
    library.rewound(
        "DROP TABLE patron_template_fields; DROP TABLE patron_template_sections;
         DROP TABLE patron_templates; DROP TABLE patron_field_categories;
         ALTER TABLE patron_fields ADD COLUMN category_id INTEGER
             REFERENCES patron_categories (id);
         INSERT INTO patron_categories (id, name, enrolment_months) VALUES (7, 'Student', 12);
         INSERT INTO patron_fields (id, name, kind, repeatable, is_unique, required, opac_shown,
             searchable, category_id)
         VALUES (1, 'Course', 1, 0, 0, 0, 0, 0, 7), (2, 'Shift', 1, 0, 0, 0, 0, 0, NULL);
         PRAGMA user_version = 518;",
    );
    let fields = library.store().fields().unwrap();
    let categories: Vec<_> = fields.iter().map(|line| &line.spec.categories).collect();
    assert_eq!(categories, [&vec![PatronCategoryId(7)], &Vec::new()]);
    let ids = [PatronFieldId(1), PatronFieldId(2)];
    assert_eq!(library.kept(), (PatronTemplate::original(&ids), 0));
}
