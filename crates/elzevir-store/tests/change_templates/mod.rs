// SPDX-License-Identifier: GPL-3.0-or-later
//! Templates of changes of many records (docs/specs/catalog/record-batches.md, items 42 to
//! 46), with fictitious records.

use elzevir_app::catalog::{CatalogOutput, CatalogRefusal};
use elzevir_app::editing::{CatalogEditor, Edit, EditFailed};
use elzevir_app::record_batches::{
    Action, ChangeRefusal, ChangeTemplate, MAX_TEMPLATE_NAME, PreviewFailed, PropertyValue,
    RecordBatchReader, RecordChange, SeenTemplate, TemplateEdit, TemplateId, TemplateRefusal,
    preview,
};
use elzevir_domain::catalog::WorkId;
use elzevir_domain::statement::{EntityKind, EntityRef};

use super::{CLERK, Library, add_subject, at, publisher};

impl Library {
    fn template(&self, edit: TemplateEdit) -> Result<TemplateId, TemplateRefusal> {
        match self.store.apply(CLERK, Edit::Template(Box::new(edit))) {
            Ok(CatalogOutput::TemplateChanged(id)) => Ok(id),
            Err(EditFailed::Refused(CatalogRefusal::Template(refusal))) => Err(refusal),
            other => panic!("{other:?}"),
        }
    }

    fn keep(&self, name: &str, change: RecordChange) -> Result<TemplateId, TemplateRefusal> {
        self.template(TemplateEdit::Create {
            name: name.to_owned(),
            change,
            at: at(0),
        })
    }

    fn templates(&self) -> Vec<ChangeTemplate> {
        self.store.change_templates().unwrap()
    }

    /// The template `id` as a screen reads it now.
    fn read(&self, id: TemplateId) -> SeenTemplate {
        let found = self.templates().into_iter().find(|kept| kept.id == id);
        SeenTemplate {
            id,
            row_version: found.unwrap().row_version,
        }
    }
}

#[test]
fn a_change_is_kept_whole_and_does_the_same_when_used() {
    let library = Library::with(10);
    let atica = library
        .keep("  Editora Ática ", publisher("Atica", "Ática"))
        .unwrap();
    library.keep("águas", add_subject("Águas")).unwrap();
    let kept = library.templates();
    // By name, with case and accents aside.
    let names: Vec<&str> = kept.iter().map(|kept| kept.name.as_str()).collect();
    assert_eq!(names, ["águas", "Editora Ática"]);
    assert_eq!(kept[1].id, atica);
    assert_eq!(kept[1].author, "bia");
    assert_eq!(kept[1].saved, at(0));
    let done = library.change(&library.seen("instances"), kept[1].change.clone());
    assert_eq!((done.changed, done.right), (8, 2));
}

#[test]
fn a_name_is_of_one_template_and_says_whose() {
    let library = Library::with(1);
    let first = library.keep("Águas", add_subject("Águas")).unwrap();
    let other = library.keep("Rios", add_subject("Rios")).unwrap();
    assert_eq!(
        library.keep("ÁGUAS", add_subject("Mar")),
        Err(TemplateRefusal::NameTaken(first))
    );
    let rename = |name: &str| TemplateEdit::Rename {
        template: library.read(other),
        name: name.to_owned(),
    };
    assert_eq!(
        library.template(rename("águas")),
        Err(TemplateRefusal::NameTaken(first))
    );
    // Its own name in another case is no conflict.
    assert_eq!(library.template(rename("RIOS")), Ok(other));
    let long = "a".repeat(MAX_TEMPLATE_NAME + 1);
    for name in ["", "  ", "a\nb", &long] {
        assert_eq!(
            library.keep(name, add_subject("Mar")),
            Err(TemplateRefusal::BadName)
        );
    }
    assert_eq!(
        library.keep("Nada", publisher("Ática", "Ática")),
        Err(TemplateRefusal::Change(ChangeRefusal::NoChange))
    );
    assert_eq!(library.templates().len(), 2);
}

#[test]
fn a_template_someone_wrote_since_is_not_written_over() {
    let library = Library::with(1);
    let id = library.keep("Águas", add_subject("Águas")).unwrap();
    let seen = library.read(id);
    let replaced = TemplateEdit::Replace {
        template: seen,
        change: add_subject("Rios"),
        at: at(5),
    };
    assert_eq!(library.template(replaced), Ok(id));
    let now = library.templates().remove(0);
    assert_eq!((now.name.as_str(), now.saved), ("Águas", at(5)));
    assert_eq!(now.change, add_subject("Rios").checked().unwrap());
    let delete = |template| TemplateEdit::Delete { template };
    assert_eq!(
        library.template(delete(seen)),
        Err(TemplateRefusal::Moved(id))
    );
    assert_eq!(library.template(delete(library.read(id))), Ok(id));
    assert_eq!(
        library.template(delete(seen)),
        Err(TemplateRefusal::Unknown(id))
    );
    assert_eq!(library.templates(), []);
    assert_eq!(
        library.count("SELECT count(*) FROM audit_log WHERE kind = 'catalog.change_template'"),
        3
    );
}

#[test]
fn a_change_that_names_a_work_gone_since_has_no_preview() {
    let library = Library::with(3);
    let relation = elzevir_app::record_batches::offered(EntityKind::Work)
        .into_iter()
        .find(|property| property.field() == Some(elzevir_app::record_batches::ValueKind::Work))
        .unwrap();
    let related = |work| RecordChange::Property {
        property: relation,
        action: Box::new(Action::Add(PropertyValue::Work(WorkId(work)))),
    };
    library.keep("Da mesma obra", related(3)).unwrap();
    let kept = library.templates().remove(0).change;
    assert!(preview(&library.store, &kept, &[1, 2]).is_ok());
    library
        .connection()
        .execute_batch("PRAGMA foreign_keys = OFF; DELETE FROM works WHERE id = 3;")
        .unwrap();
    let gone = EntityRef {
        entity: EntityKind::Work,
        id: 3,
    };
    assert!(matches!(
        preview(&library.store, &kept, &[1, 2]),
        Err(PreviewFailed::NamedGone(named)) if named == gone
    ));
    // Taking the value out names nothing that would be written.
    let taken = RecordChange::Property {
        property: relation,
        action: Box::new(Action::Remove(PropertyValue::Work(WorkId(3)))),
    };
    assert!(preview(&library.store, &taken, &[1, 2]).is_ok());
}
