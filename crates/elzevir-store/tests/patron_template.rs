// SPDX-License-Identifier: GPL-3.0-or-later
//! The library's template of the patron form in the store
//! (docs/specs/circulation/patron-form.md, items 15 to 30).
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "integration test: helper functions fail the test on error"
)]

use elzevir_app::commands::{WriteCommand, WriteOutput, WriteRefusal};
use elzevir_app::patron_fields::{FieldChange, FieldKind, PatronFieldSpec};
use elzevir_app::patron_template::PatronTemplateChange;
use elzevir_app::patrons::{
    CategoryChange, PatronCommand, PatronDesk, PatronField, PatronFields, PatronOutput,
    PatronRefusal, ReadingHistory,
};
use elzevir_domain::catalog::BranchId;
use elzevir_domain::patron::{Enrolment, PatronCategoryId, PatronFieldId};
use elzevir_domain::patron_form::{FieldDemand, FormField};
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
            category: None,
            template: template.clone(),
            row_version,
        };
        self.change(change).map(|_| ())
    }

    /// The template in force and its version.
    fn kept(&self) -> (PatronTemplate, i64) {
        let kept = self.store().form_template(None).unwrap();
        (kept.template, kept.row_version)
    }

    fn field(&self, name: &str) -> PatronFieldId {
        let spec = PatronFieldSpec {
            purpose: None,
            name: name.to_owned(),
            kind: FieldKind::DATE,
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
        .change(PatronTemplateChange::Reset {
            category: None,
            row_version: 1,
        })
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
         PRAGMA user_version = 520;",
    );
    let fields = library.store().fields().unwrap();
    let categories: Vec<_> = fields.iter().map(|line| &line.spec.categories).collect();
    assert_eq!(categories, [&vec![PatronCategoryId(7)], &Vec::new()]);
    let ids = [PatronFieldId(1), PatronFieldId(2)];
    assert_eq!(library.kept(), (PatronTemplate::original(&ids), 0));
}

fn category(library: &Library, name: &str) -> PatronCategoryId {
    let created = PatronCommand::ChangeCategory(CategoryChange::Create {
        name: name.to_owned(),
        enrolment: Enrolment::Months(12),
    });
    match library.submit(created) {
        Ok(PatronOutput::CategoryChanged(Some(id))) => id,
        other => panic!("unexpected {other:?}"),
    }
}

fn person(cardnumber: &str, category: PatronCategoryId) -> PatronFields {
    PatronFields {
        cardnumber: cardnumber.to_owned(),
        surname: "Lima".to_owned(),
        first_name: None,
        preferred_name: None,
        second_email: None,
        external_id: None,
        cpf: None,
        date_of_birth: None,
        email: None,
        phone: None,
        mobile_number: None,
        address: None,
        branch: BranchId(1),
        category,
        enrolled: jiff::civil::date(2027, 1, 1),
        expires: None,
        staff_note: None,
        reading_history: ReadingHistory::NotKept,
        extra: Vec::new(),
    }
}

/// Items 25, 26 and 30: a category follows the Standard until it has its own, the writer
/// asks what its own says, and it goes with the category.
#[test]
fn a_category_has_its_own_template() {
    let mut library = Library::new();
    library.rewound("INSERT INTO branches (id, name) VALUES (1, 'Centro');");
    let (school, adult) = (category(&library, "School"), category(&library, "Adult"));
    let signed = library.field("Signed on");
    library.save(&template(signed), 0).unwrap();
    let of = |library: &Library, id| library.store().form_template(Some(id)).unwrap();
    let before = of(&library, school);
    assert_eq!((before.own, before.row_version), (false, 0));
    assert_eq!(before.template, library.kept().0);

    let mut own = before.template;
    for row in own.sections.iter_mut().flat_map(|part| &mut part.rows) {
        row.demand = match row.entry {
            PHONE => Some(FieldDemand::Required),
            TemplateEntry::Own(FormField::Cpf) => Some(FieldDemand::LeftOut),
            _ => None,
        };
    }
    let save = |category, row_version| PatronTemplateChange::Save {
        category,
        template: own.clone(),
        row_version,
    };
    // Only a category says how much is asked here, and only one that exists.
    let problem = PatronTemplateProblem::Demand(PHONE);
    assert!(
        matches!(
            library.change(save(None, 1)),
            Err(PatronRefusal::Template(PatronTemplateProblem::Demand(_)))
        ),
        "{problem}"
    );
    let nobody = Some(PatronCategoryId(99));
    assert_eq!(
        library.change(save(nobody, 0)),
        Err(PatronRefusal::UnknownCategory)
    );
    library.change(save(Some(school), 0)).unwrap();
    let kept = of(&library, school);
    assert_eq!(
        (kept.own, kept.row_version, &kept.template),
        (true, 1, &own)
    );
    assert!(!of(&library, adult).own);
    let with_own = |library: &Library| library.store().categories_with_template().unwrap();
    assert_eq!(with_own(&library), [school]);

    let add =
        |card: &str, category| library.submit(PatronCommand::Add(Box::new(person(card, category))));
    assert_eq!(
        add("1", school),
        Err(PatronRefusal::RequiredField(PatronField::Phone))
    );
    add("2", adult).unwrap();

    // Back to the Standard, and the version goes on.
    let reset = |row_version| PatronTemplateChange::Reset {
        category: Some(school),
        row_version,
    };
    assert_eq!(library.change(reset(0)), Err(PatronRefusal::FormStale));
    library.change(reset(1)).unwrap();
    let kept = of(&library, school);
    assert_eq!((kept.own, kept.row_version), (false, 2));
    assert!(with_own(&library).is_empty());
    add("3", school).unwrap();

    let gone = category(&library, "Gone");
    library.change(save(Some(gone), 0)).unwrap();
    let deleted = PatronCommand::ChangeCategory(CategoryChange::Delete(gone));
    library.submit(deleted).unwrap();
    assert!(with_own(&library).is_empty());
}
