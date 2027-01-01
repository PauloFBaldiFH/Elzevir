// SPDX-License-Identifier: GPL-3.0-or-later

use elzevir_domain::form_template::{TemplateSection, TemplateUse, offered};
use elzevir_domain::statement::{Description, Statement};

use super::*;
use crate::catalog::{InstanceChange, NewInstance, NewNote, RecordItems, WorkChange};
use crate::creating::{with_instance_changes, with_work_changes};
use crate::form_templates::FormTemplateId;

fn bare() -> NewRecord {
    NewRecord {
        work_title: "O farol de vidro".to_owned(),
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
            title: "O farol de vidro".to_owned(),
            ..NewInstance::default()
        },
    }
}

fn of(entity: EntityKind, property: &str) -> TemplateField {
    TemplateField::new(FieldName::new(entity, property).unwrap())
}

fn requiring(fields: &[(EntityKind, &str)]) -> FormTemplate {
    let mut kept = vec![
        of(EntityKind::Work, "title"),
        of(EntityKind::Instance, "title"),
    ];
    kept.extend(fields.iter().map(|(entity, property)| TemplateField {
        demand: Demand::Required,
        ..of(*entity, property)
    }));
    FormTemplate {
        name: "Tese".to_owned(),
        description: String::new(),
        uses: Vec::new(),
        sections: vec![TemplateSection {
            name: "Tudo".to_owned(),
            folded: false,
            fields: kept,
        }],
    }
}

fn names(fields: &[&TemplateField]) -> Vec<&'static str> {
    fields.iter().map(|kept| kept.field.property()).collect()
}

fn said(property: &str, text: &str) -> Statement {
    Statement {
        property: property.to_owned(),
        value: Value::Literal {
            text: text.to_owned(),
            language: None,
        },
    }
}

/// "Complete" shows every field and asks for the same ones (item 8a).
#[test]
fn complete_does_not_go_around_the_demands() {
    let kept = |id, uses: &[&str]| KeptTemplate {
        id: FormTemplateId(id),
        template: FormTemplate {
            uses: uses
                .iter()
                .map(|name| TemplateUse::Class((*name).to_owned()))
                .collect(),
            ..requiring(&[])
        },
        on: true,
        row_version: 1,
    };
    let text = Description {
        classes: vec!["Text".to_owned()],
        statements: Vec::new(),
    };
    let kinds = RecordKinds::of(&text, &Description::default());
    let id = |templates: &[KeptTemplate], choice| {
        in_force(templates, choice, &kinds).map(|kept| kept.id.0)
    };
    let templates = [kept(1, &["Text"]), kept(2, &[])];
    assert_eq!(id(&templates, None), Some(1));
    assert_eq!(id(&templates, Some(FormChoice::Complete)), Some(1));
    let by_hand = Some(FormChoice::Template(FormTemplateId(2)));
    assert_eq!(id(&templates, by_hand), Some(2));
    // Two for it equally: nothing is asked.
    let tied = [kept(1, &["Text"]), kept(2, &["Text"])];
    assert_eq!(id(&tied, None), None);
    assert_eq!(id(&[], None), None);
}

#[test]
fn a_new_record_is_told_every_field_it_lacks_and_an_edit_only_what_it_empties() {
    let template = requiring(&[
        (EntityKind::Work, "summary"),
        (EntityKind::Work, "language"),
        (EntityKind::Instance, "provisionActivity.date"),
        (EntityKind::Item, "note"),
    ]);
    let record = NewRecord {
        languages: vec!["por".to_owned()],
        summary: Some("  ".to_owned()),
        ..bare()
    };
    let left = Left::stored(&record);
    let missing = |entity| names(&missing_in_new(&template, entity, left));
    assert_eq!(missing(EntityKind::Work), ["summary"]);
    assert_eq!(missing(EntityKind::Instance), ["provisionActivity.date"]);
    // The demands on a copy wait for the form of Items (item 8c).
    assert!(missing(EntityKind::Item).is_empty());

    // The summary was empty already: only the languages are refused.
    let after = with_work_changes(
        record.clone(),
        vec![WorkChange::Languages(Vec::new()), WorkChange::Summary(None)],
    );
    let lost = emptied(&template, EntityKind::Work, left, Left::stored(&after));
    assert_eq!(names(&lost), ["language"]);
    let same = with_work_changes(record.clone(), vec![WorkChange::Title("Outro".to_owned())]);
    assert_eq!(same.languages, record.languages);
    assert!(emptied(&template, EntityKind::Work, left, Left::stored(&same)).is_empty());
}

#[test]
fn a_value_counts_in_its_own_place_and_as_a_statement() {
    let has = |record: &NewRecord, entity, property: &str| {
        let field = FieldName::new(entity, property).unwrap();
        Left::stored(record).values(field) > 0
    };
    let empty = bare();
    for entity in [EntityKind::Work, EntityKind::Instance] {
        for field in offered(entity)
            .into_iter()
            .filter(|field| !field.is_fixed())
        {
            assert!(Left::stored(&empty).values(field) == 0, "{field:?}");
        }
    }
    let note = |kind| NewNote {
        visibility: None,
        kind,
        text: "Uma nota".to_owned(),
    };
    let changed = |notes| InstanceChange::Notes(notes);
    let contents = with_instance_changes(bare(), vec![changed(vec![note(NoteKind::Contents)])]);
    assert!(has(&contents, EntityKind::Instance, "tableOfContents"));
    assert!(!has(&contents, EntityKind::Instance, "note"));
    let local = with_instance_changes(bare(), vec![changed(vec![note(NoteKind::Local)])]);
    assert!(has(&local, EntityKind::Instance, "note"));

    let mut stated = bare();
    stated.work_description.statements = vec![said("summary", "Um farol")];
    assert!(has(&stated, EntityKind::Work, "summary"));
    stated.work_description.statements = vec![said("summary", " ")];
    assert!(!has(&stated, EntityKind::Work, "summary"));
    let field = FieldName::new(EntityKind::Instance, "partOf").unwrap();
    let hosted = Left {
        record: &empty,
        host: true,
    };
    assert!(hosted.values(field) > 0);
}
